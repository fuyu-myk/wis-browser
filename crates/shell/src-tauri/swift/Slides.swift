// The slide renderer behind `--wis-render-slides` (`src/canvas/deck/slides.rs`).
// Quick Look turns a PowerPoint file into HTML in its own process; an offscreen
// web view, with scripts, remote loads and navigation off, draws each slide
// and reports where its lines of text sit. Each slide goes to Rust through
// the sink as two JPEGs and the lines as JSON.

import AppKit
import Foundation
import WebKit

/// (context, index, count, width, height, full, full length, preview,
/// preview length, lines as JSON) -> whether to go on. `count` is every
/// slide the file shows, though only the first `max` are drawn.
public typealias WisSlideSink = @convention(c) (
    UnsafeMutableRawPointer?, Int, Int, UInt32, UInt32,
    UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafePointer<CChar>?
) -> Bool

private let fullSide: CGFloat = 2048
private let smallSide: CGFloat = 400

/// Stand-in fonts for when the original is not available.
private let standIns: [(String, [String])] = [
    ("Arial Narrow", ["Calibri", "Calibri Light", "Corbel", "Candara"]),
    ("Helvetica Neue", ["Aptos", "Aptos Display", "Aptos Narrow", "Segoe UI", "Segoe UI Light", "Century Gothic", "Franklin Gothic Book", "Franklin Gothic Medium", "Gill Sans MT", "Graphik", "Tahoma"]),
    ("Georgia", ["Cambria", "Constantia", "Garamond", "Book Antiqua"]),
    ("Menlo", ["Consolas", "Cascadia Code", "Cascadia Mono", "Lucida Console"]),
]

private let policy = "default-src 'none'; img-src file: data:; style-src 'unsafe-inline' file:; font-src file: data:; base-uri 'none'; form-action 'none'; object-src 'none'; frame-src 'none'"

private let localOnly = """
[{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
 {"trigger":{"url-filter":"^file:"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}}]
"""

private let maxAttachments = 400
private let maxAttachmentBytes = 256 * 1024 * 1024

/// Shrinks the text of boxes it overflows. A box whose overflow
/// shrinking cannot help keeps its size. Then each slide's box
/// and lines of text, as fractions.
private let measure = """
const all = (sel, root = document) => Array.from((root === document ? Document : Element).prototype.querySelectorAll.call(root, sel))
const range = () => Document.prototype.createRange.call(document)
const started = performance.now()
for (const box of all('div.slide div[style*="position:absolute"]')) {
  if (performance.now() - started > 3000) break
  const over = () => box.scrollHeight - box.clientHeight
  const start = over()
  if (start <= 4) continue
  const runs = all('p, span', box)
  const sizes = runs.map((r) => parseFloat(getComputedStyle(r).fontSize))
  const set = (k) => runs.forEach((r, i) => { r.style.fontSize = sizes[i] * k + 'px' })
  let k = 1
  while (over() > 4 && k > 0.55) { k -= 0.05; set(k) }
  if (over() >= start) set(1)
}
await Promise.all(all('img').map((img) => img.decode().catch(() => {})))
const pieces = (node, b) => {
  const out = []
  const piece = range()
  let at = 0
  for (const word of node.data.split(/(\\s+)/)) {
    const end = at + word.length
    if (word.trim()) {
      piece.setStart(node, at)
      piece.setEnd(node, end)
      const q = piece.getBoundingClientRect()
      const last = out[out.length - 1]
      if (last && Math.abs(last.top - q.top) < q.height / 2) {
        last.right = Math.max(last.right, q.right)
        last.bottom = Math.max(last.bottom, q.bottom)
        last.text += ' ' + word
      } else {
        out.push({ left: q.left, top: q.top, right: q.right, bottom: q.bottom, text: word })
      }
    }
    at = end
  }
  return out.slice(0, 240).map((p) => [(p.left - b.left) / b.width, (p.top - b.top) / b.height, (p.right - p.left) / b.width, (p.bottom - p.top) / b.height, p.text])
}
return JSON.stringify(all('div.slide').map((slide, index) => {
  const b = slide.getBoundingClientRect()
  const lines = []
  const walk = Document.prototype.createTreeWalker.call(document, slide, NodeFilter.SHOW_TEXT)
  for (let n = walk.nextNode(); n && lines.length < 240; n = walk.nextNode()) {
    if (n.data.trim()) for (const piece of pieces(n, b)) lines.push(piece)
  }
  return { index, w: b.width, h: b.height, lines }
}))
"""

/// Scrolls slide `at` to the top and gives its box in the view.
private let show = """
const slide = Document.prototype.querySelectorAll.call(document, 'div.slide')[at]
window.scrollTo(0, slide.offsetTop)
const b = slide.getBoundingClientRect()
return [b.left, b.top, b.width, b.height]
"""

final class Done: @unchecked Sendable {
    var code: Int32?
}

struct Sink: @unchecked Sendable {
    let call: WisSlideSink
    let context: UnsafeMutableRawPointer?
}

@_cdecl("wis_slides_render")
public func wisSlidesRender(
    _ file: UnsafePointer<CChar>, _ work: UnsafePointer<CChar>, _ max: Int,
    _ sink: WisSlideSink, _ context: UnsafeMutableRawPointer?
) -> Int32 {
    let file = URL(fileURLWithPath: String(cString: file))
    let work = URL(fileURLWithPath: String(cString: work), isDirectory: true)
    let out = Sink(call: sink, context: context)
    let done = Done()
    MainActor.assumeIsolated {
        NSApplication.shared.setActivationPolicy(.prohibited)
        Task { @MainActor in done.code = await render(file, work, max, out) }
    }
    while done.code == nil {
        autoreleasepool { _ = RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.05)) }
    }
    return done.code ?? 2
}

/// 0 when every slide went to the sink (or it stopped them), 1 when Quick
/// Look made nothing of the file, 2 when the web view failed.
@MainActor
private func render(_ file: URL, _ work: URL, _ max: Int, _ sink: Sink) async -> Int32 {
    guard let page = quickLook(file, work) else { return 1 }
    guard let view = await Renderer.made(work), await view.load(page),
          let slides = await view.measured(), !slides.isEmpty else { return 2 }
    for (at, slide) in slides.prefix(max).enumerated() {
        guard let pictures = await view.picture(slide) else { return 2 }
        let lines = (try? JSONSerialization.data(withJSONObject: slide.lines)) ?? Data("[]".utf8)
        let more = pictures.full.withUnsafeBytes { full in
            pictures.small.withUnsafeBytes { small in
                (String(decoding: lines, as: UTF8.self)).withCString { text in
                    sink.call(
                        sink.context, at, slides.count, pictures.width, pictures.height,
                        full.bindMemory(to: UInt8.self).baseAddress, full.count,
                        small.bindMemory(to: UInt8.self).baseAddress, small.count, text)
                }
            }
        }
        if !more { break }
    }
    view.close()
    return 0
}

/// The HTML with remote loads forbidden and Office fonts stood in for.
private func hardened(_ html: String) -> String {
    let faces = standIns.flatMap { stand, names in
        names.map { "@font-face { font-family: \"\($0)\"; src: local(\"\(stand)\"); }" }
    }.joined(separator: "\n")
    let head = "<head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"\(policy)\"><style>\(faces)</style></head>"
    let start = html.drop(while: \.isWhitespace)
    if start.lowercased().hasPrefix("<!doctype"), let end = start.firstIndex(of: ">") {
        return String(start[...end]) + head + String(start[start.index(after: end)...])
    }
    return head + html
}

private let extensions = ["application/pdf": "pdf", "image/jpeg": "jpg", "image/png": "png", "image/gif": "gif", "image/tiff": "tiff", "image/bmp": "bmp"]

/// Quick Look's preview through its own class, with each attachment written
/// beside the page under a name its type shows.
private func quickLook(_ file: URL, _ work: URL) -> URL? {
    guard dlopen("/System/Library/Frameworks/QuickLook.framework/QuickLook", RTLD_NOW) != nil,
          let kind = NSClassFromString("QLPreview") as? NSObject.Type else { return nil }
    let initialise = NSSelectorFromString("initWithURL:options:")
    let getData = NSSelectorFromString("synchronousGetData")
    let getProperties = NSSelectorFromString("getProperties")
    guard kind.instancesRespond(to: initialise), kind.instancesRespond(to: getData),
          kind.instancesRespond(to: getProperties),
          let made = kind.perform(NSSelectorFromString("alloc")) else { return nil }
    // `alloc` hands over one reference, which `init` takes and returns as the
    // preview's own; both pass through unmanaged so neither is counted twice.
    typealias Initialise = @convention(c) (Unmanaged<AnyObject>, Selector, NSURL, NSDictionary?) -> Unmanaged<AnyObject>?
    let call = unsafeBitCast(class_getMethodImplementation(kind, initialise), to: Initialise.self)
    guard let preview = call(made, initialise, file as NSURL, nil)?.takeRetainedValue() as? NSObject,
          let data = preview.perform(getData)?.takeUnretainedValue() as? Data,
          let properties = preview.perform(getProperties)?.takeUnretainedValue() as? NSDictionary,
          (properties["MimeType"] as? String) == "text/html" else { return nil }
    let dir = work.appendingPathComponent("page", isDirectory: true)
    guard (try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)) != nil else { return nil }
    var html = String(decoding: data, as: UTF8.self)
    let attachments = properties["Attachments"] as? NSDictionary ?? [:]
    var written = 0
    for (index, entry) in attachments.enumerated() where index < maxAttachments {
        guard let key = entry.key as? String, key.count >= 8, let attachment = entry.value as? NSDictionary,
              let bytes = attachment["AttachmentData"] as? Data,
              written + bytes.count <= maxAttachmentBytes else { continue }
        let name = "a\(index).\(extensions[attachment["MimeType"] as? String ?? ""] ?? "bin")"
        guard (try? bytes.write(to: dir.appendingPathComponent(name))) != nil else { continue }
        written += bytes.count
        for (from, to) in [("cid:\(key)", name), ("\"\(key)\"", "\"\(name)\""), ("'\(key)'", "'\(name)'"), ("(\(key))", "(\(name))")] {
            html = html.replacingOccurrences(of: from, with: to)
        }
    }
    let page = dir.appendingPathComponent("page.html")
    return (try? hardened(html).write(to: page, atomically: true, encoding: .utf8)) == nil ? nil : page
}

struct Measured {
    /// Its place among the page's slides, which `show` scrolls to.
    let index: Int
    let width: CGFloat
    let height: CGFloat
    let lines: [[Any]]
}

struct Pictures {
    let full: Data
    let small: Data
    let width: UInt32
    let height: UInt32
}

/// Lets the page itself load once and nothing else.
@MainActor
final class Guard: NSObject, WKNavigationDelegate {
    var page: URL?

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let page, action.request.url == page else { return .cancel }
        self.page = nil
        return .allow
    }
}

@MainActor
final class Renderer {
    private let window: NSWindow
    private let web: WKWebView
    private let guarded = Guard()

    /// A renderer whose web view loads nothing but files, its rules kept in
    /// the working folder.
    static func made(_ work: URL) async -> Renderer? {
        let store = WKContentRuleListStore(url: work.appendingPathComponent("rules", isDirectory: true))
        guard let rules = try? await store?.compileContentRuleList(forIdentifier: "local", encodedContentRuleList: localOnly) else {
            return nil
        }
        return Renderer(rules)
    }

    private init(_ rules: WKContentRuleList) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        config.suppressesIncrementalRendering = true
        config.userContentController.add(rules)
        let frame = NSRect(x: 0, y: 0, width: 1000, height: 800)
        window = NSWindow(contentRect: frame.offsetBy(dx: -30000, dy: -30000), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        web = WKWebView(frame: frame, configuration: config)
        web.navigationDelegate = guarded
        window.contentView = web
        window.orderFrontRegardless()
    }

    func load(_ page: URL) async -> Bool {
        guarded.page = page
        web.loadFileURL(page, allowingReadAccessTo: page.deletingLastPathComponent())
        for _ in 0..<600 {
            try? await Task.sleep(nanoseconds: 50_000_000)
            if !web.isLoading { return true }
        }
        return false
    }

    func measured() async -> [Measured]? {
        guard let text = try? await web.callAsyncJavaScript(measure, contentWorld: .defaultClient) as? String,
              let slides = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [[String: Any]] else { return nil }
        let measured = slides.compactMap { slide -> Measured? in
            guard let index = slide["index"] as? Int, let w = slide["w"] as? Double, let h = slide["h"] as? Double,
                  w >= 1, h >= 1 else { return nil }
            return Measured(index: index, width: w, height: h, lines: slide["lines"] as? [[Any]] ?? [])
        }
        let wide = measured.map(\.width).max() ?? 1000
        let tall = measured.map(\.height).max() ?? 800
        let size = NSSize(width: wide + 40, height: tall + 40)
        window.setContentSize(size)
        web.frame = NSRect(origin: .zero, size: size)
        return measured
    }

    func picture(_ slide: Measured) async -> Pictures? {
        guard let box = try? await web.callAsyncJavaScript(show, arguments: ["at": slide.index], contentWorld: .defaultClient) as? [Double],
              box.count == 4 else { return nil }
        try? await Task.sleep(nanoseconds: 60_000_000)
        let scale = fullSide / max(slide.width, slide.height)
        let config = WKSnapshotConfiguration()
        config.rect = NSRect(x: box[0], y: box[1], width: box[2], height: box[3])
        config.snapshotWidth = NSNumber(value: Double(slide.width * scale / max(window.backingScaleFactor, 1)))
        guard let image = try? await web.takeSnapshot(configuration: config),
              let full = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let small = shrunk(full),
              let fullJPEG = jpeg(full, 0.82), let smallJPEG = jpeg(small, 0.7) else { return nil }
        return Pictures(full: fullJPEG, small: smallJPEG, width: UInt32(full.width), height: UInt32(full.height))
    }

    func close() {
        window.close()
    }
}

private func shrunk(_ image: CGImage) -> CGImage? {
    let k = smallSide / CGFloat(max(image.width, image.height))
    let w = max(1, Int((CGFloat(image.width) * k).rounded()))
    let h = max(1, Int((CGFloat(image.height) * k).rounded()))
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    return context.makeImage()
}

private func jpeg(_ image: CGImage, _ quality: Double) -> Data? {
    NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: quality])
}
