// The slide renderer behind `--wis-render-slides` (`src/canvas/deck/slides.rs`).
// Quick Look turns a PowerPoint file into HTML in its own process; an offscreen
// web view, with scripts, remote loads and navigation off, draws each slide
// and reports where its lines of text sit. Each slide goes to Rust through
// the sink as two JPEGs and the lines as JSON. A slide with builds also
// goes as a JPEG without its animated parts and each part as a PNG alone.

import AppKit
import Foundation
import WebKit

/// (context, index, count, width, height, full, full length, preview,
/// preview length, lines as JSON, base, base length, parts as JSON) ->
/// whether to go on. `count` is every slide the file shows, though only the
/// first `max` are drawn. Base and parts are null for a slide without builds.
public typealias WisSlideSink = @convention(c) (
    UnsafeMutableRawPointer?, Int, Int, UInt32, UInt32,
    UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafePointer<CChar>?,
    UnsafePointer<UInt8>?, Int, UnsafePointer<CChar>?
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
private let buildSeconds: TimeInterval = 40
private let maxParts = 600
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

/// Finds a slide's animated parts: by their place, a drawn shape by its
/// middle (Quick Look pads its picture), else by their text; a paragraph is
/// its shape's n-th `p`. Gives the targets found, and keeps the parts for
/// `staging`. Reaches the page only through prototypes, since its elements'
/// names could shadow `document`'s own.
private let find = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const slide = Document.prototype.querySelectorAll.call(document, 'div.slide')[at]
const b = Element.prototype.getBoundingClientRect.call(slide)
const flat = (t) => (t || '').replace(/\\s+/g, '')
const tops = Array.from(get(Element.prototype, 'children', slide)).map((el) => {
  const r = Element.prototype.getBoundingClientRect.call(el)
  return { el, x: r.left - b.left, y: r.top - b.top, w: r.width, h: r.height, text: flat(get(Node.prototype, 'textContent', el)) }
})
const near = (a, c) => Math.abs(a - c) <= 2.5
const claimed = new Set()
const shapes = new Map()
const found = []
JSON.parse(targets).forEach((t, i) => {
  let held = shapes.get(t.shape)
  if (held === undefined) {
    const free = tops.filter((c) => !claimed.has(c))
    if (t.at) {
      const [x, y, w, h] = [t.at[0] * b.width, t.at[1] * b.height, t.at[2] * b.width, t.at[3] * b.height]
      held = free.find((c) => near(c.x, x) && near(c.y, y) && near(c.w, w) && near(c.h, h))
        ?? free.find((c) => Math.abs(c.x + c.w / 2 - x - w / 2) <= 3 && Math.abs(c.y + c.h / 2 - y - h / 2) <= 3
          && c.w >= w && c.w - w <= 50 && c.h >= h && c.h - h <= 50)
    }
    const text = flat(t.text.join(''))
    if (!held && text) held = free.find((c) => c.text === text)
    shapes.set(t.shape, held ?? null)
    if (held) claimed.add(held)
  }
  if (!held) return
  const parts = t.paras
    ? Array.from(Element.prototype.querySelectorAll.call(held.el, 'p')).slice(t.paras[0], t.paras[1] + 1)
    : [held.el]
  if (parts.length === 0) return
  found.push({ target: i, parts, paragraph: Boolean(t.paras), el: held.el, slide })
})
window.__wisParts = found
return found.map((f) => f.target)
"""

/// Shows the page as `mode` asks: `base` hides every part found, `part`
/// shows part `index` alone over a clear ground, anything else resets.
private let staging = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const classes = (el) => get(Element.prototype, 'classList', el)
const pick = (sel) => Document.prototype.querySelector.call(document, sel)
if (!Document.prototype.getElementById.call(document, 'wis-build-style')) {
  const style = Document.prototype.createElement.call(document, 'style')
  style.id = 'wis-build-style'
  style.textContent = '.wis-hide{visibility:hidden!important}.wis-show{visibility:visible!important}.wis-clear{background:transparent!important}'
  Node.prototype.appendChild.call(pick('head') ?? pick('html'), style)
}
for (const el of Array.from(Document.prototype.querySelectorAll.call(document, '.wis-hide, .wis-show, .wis-clear'))) {
  classes(el).remove('wis-hide', 'wis-show', 'wis-clear')
}
const parts = window.__wisParts ?? []
if (mode === 'base') {
  for (const f of parts) for (const p of f.parts) classes(p).add('wis-hide')
} else if (mode === 'part' && parts[index]) {
  const f = parts[index]
  for (const el of [pick('html'), pick('body'), f.slide]) if (el) classes(el).add('wis-clear')
  for (const el of Array.from(get(Element.prototype, 'children', f.slide))) classes(el).add('wis-hide')
  for (const other of Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))) {
    if (other !== f.slide) classes(other).add('wis-hide')
  }
  if (f.paragraph) {
    for (const p of f.parts) classes(p).add('wis-show')
  } else {
    classes(f.el).remove('wis-hide')
    classes(f.el).add('wis-show')
    for (const other of parts) if (other.paragraph && other.el === f.el) for (const p of other.parts) classes(p).add('wis-hide')
  }
}
return true
"""

/// Stretches the pictures that fill shapes, which Quick Look draws tiled at
/// their own size, at the places the file gives, when the page has the
/// slides the file shows.
private let stretching = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const slides = Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))
if (slides.length !== shown) return 0
const near = (a, c) => Math.abs(a - c) <= 2.5
let done = 0
JSON.parse(fills).forEach((places, at) => {
  const slide = slides[at]
  if (!slide || places.length === 0) return
  const b = Element.prototype.getBoundingClientRect.call(slide)
  for (const el of Array.from(get(Element.prototype, 'children', slide))) {
    if (getComputedStyle(el).backgroundImage === 'none') continue
    const r = Element.prototype.getBoundingClientRect.call(el)
    const fits = ([x, y, w, h]) => near(r.left - b.left, x * b.width) && near(r.top - b.top, y * b.height)
      && near(r.width, w * b.width) && near(r.height, h * b.height)
    if (!places.some(fits)) continue
    CSSStyleDeclaration.prototype.setProperty.call(get(HTMLElement.prototype, 'style', el), 'background-size', '100% 100%', 'important')
    done += 1
  }
})
return done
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
    _ builds: UnsafePointer<CChar>?, _ sink: WisSlideSink, _ context: UnsafeMutableRawPointer?
) -> Int32 {
    let file = URL(fileURLWithPath: String(cString: file))
    let work = URL(fileURLWithPath: String(cString: work), isDirectory: true)
    let builds = builds.map { String(cString: $0) }
    let out = Sink(call: sink, context: context)
    let done = Done()
    MainActor.assumeIsolated {
        NSApplication.shared.setActivationPolicy(.prohibited)
        Task { @MainActor in done.code = await render(file, work, max, builds, out) }
    }
    while done.code == nil {
        autoreleasepool { _ = RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.05)) }
    }
    return done.code ?? 2
}

/// 0 when every slide went to the sink (or it stopped them), 1 when Quick
/// Look made nothing of the file, 2 when the web view failed.
@MainActor
private func render(_ file: URL, _ work: URL, _ max: Int, _ builds: String?, _ sink: Sink) async -> Int32 {
    guard let page = quickLook(file, work) else { return 1 }
    guard let view = await Renderer.made(work), await view.load(page) else { return 2 }
    await view.stretch(builds)
    guard let slides = await view.measured(), !slides.isEmpty else { return 2 }
    let planned = plans(builds, drawn: slides.count)
    let buildsUntil = Date().addingTimeInterval(buildSeconds)
    var partsLeft = maxParts
    for (at, slide) in slides.prefix(max).enumerated() {
        guard let pictures = await view.picture(slide) else { return 2 }
        var layered: Layered?
        if let targets = planned[at], partsLeft > 0, Date() < buildsUntil {
            layered = await view.layered(slide, targets, size: (pictures.width, pictures.height), until: buildsUntil)
            partsLeft -= layered?.count ?? 0
        }
        let lines = (try? JSONSerialization.data(withJSONObject: slide.lines)) ?? Data("[]".utf8)
        let more = pictures.full.withUnsafeBytes { full in
            pictures.small.withUnsafeBytes { small in
                (layered?.base ?? Data()).withUnsafeBytes { base in
                    withOptionalCString(layered?.layers) { layers in
                        (String(decoding: lines, as: UTF8.self)).withCString { text in
                            sink.call(
                                sink.context, at, slides.count, pictures.width, pictures.height,
                                full.bindMemory(to: UInt8.self).baseAddress, full.count,
                                small.bindMemory(to: UInt8.self).baseAddress, small.count, text,
                                base.isEmpty ? nil : base.bindMemory(to: UInt8.self).baseAddress, base.count, layers)
                        }
                    }
                }
            }
        }
        if !more { break }
    }
    view.close()
    return 0
}

private func withOptionalCString<T>(_ text: String?, _ body: (UnsafePointer<CChar>?) -> T) -> T {
    guard let text else { return body(nil) }
    return text.withCString { body($0) }
}

/// Each drawn slide's parts to find, as JSON, when Rust's list of slides
/// matches the slides Quick Look drew.
private func plans(_ builds: String?, drawn: Int) -> [Int: String] {
    guard let builds, let root = try? JSONSerialization.jsonObject(with: Data(builds.utf8)) as? [String: Any],
          let shown = root["shown"] as? Int, shown == drawn,
          let slides = root["slides"] as? [Any] else { return [:] }
    var out: [Int: String] = [:]
    for (at, entry) in slides.enumerated() {
        guard let targets = entry as? [Any], !targets.isEmpty,
              let json = try? JSONSerialization.data(withJSONObject: targets) else { continue }
        out[at] = String(decoding: json, as: UTF8.self)
    }
    return out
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

/// A slide drawn without its animated parts, and the parts found, as JSON.
struct Layered {
    let base: Data
    let layers: String
    let count: Int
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
        window.isOpaque = false
        window.backgroundColor = .clear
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

    func stretch(_ plan: String?) async {
        guard let plan, let root = try? JSONSerialization.jsonObject(with: Data(plan.utf8)) as? [String: Any],
              let shown = root["shown"] as? Int, let fills = root["stretch"] as? [Any], !fills.isEmpty,
              let json = try? JSONSerialization.data(withJSONObject: fills) else { return }
        _ = try? await web.callAsyncJavaScript(
            stretching, arguments: ["shown": shown, "fills": String(decoding: json, as: UTF8.self)], contentWorld: .defaultClient)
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

    /// The slide without the parts of `targets` found on it, and each of
    /// those parts alone over a clear ground; nil when none is found.
    func layered(_ slide: Measured, _ targets: String, size: (UInt32, UInt32), until: Date) async -> Layered? {
        guard let box = try? await web.callAsyncJavaScript(show, arguments: ["at": slide.index], contentWorld: .defaultClient) as? [Double],
              box.count == 4,
              let found = try? await web.callAsyncJavaScript(find, arguments: ["at": slide.index, "targets": targets], contentWorld: .defaultClient) as? [Int],
              !found.isEmpty else { return nil }
        let scale = fullSide / max(slide.width, slide.height)
        var layers: [[String: Any]] = []
        var base: Data?
        if await stage("base"), let image = await snapshot(NSRect(x: box[0], y: box[1], width: box[2], height: box[3]), slide.width * scale),
           image.width == Int(size.0), image.height == Int(size.1) {
            base = jpeg(image, 0.82)
        }
        web.setValue(false, forKey: "drawsBackground")
        let whole = NSRect(x: box[0], y: box[1], width: box[2], height: box[3])
        for (index, target) in found.enumerated() where base != nil {
            guard Date() < until, await stage("part", index),
                  let image = await snapshot(whole, slide.width * scale) else {
                base = nil
                break
            }
            switch inked(image) {
            case .none:
                continue
            case .failed:
                base = nil
            case .cut(let part, let rect):
                guard let png = NSBitmapImageRep(cgImage: part).representation(using: .png, properties: [:]) else {
                    base = nil
                    continue
                }
                let w = Double(image.width), h = Double(image.height)
                let at = [rect.minX / w, rect.minY / h, rect.width / w, rect.height / h]
                layers.append(["target": target, "at": at, "png": png.base64EncodedString()])
            }
        }
        web.setValue(true, forKey: "drawsBackground")
        _ = await stage("reset")
        guard let base, !layers.isEmpty, JSONSerialization.isValidJSONObject(layers),
              let json = try? JSONSerialization.data(withJSONObject: layers) else { return nil }
        return Layered(base: base, layers: String(decoding: json, as: UTF8.self), count: layers.count)
    }

    private func stage(_ mode: String, _ index: Int = 0) async -> Bool {
        let done = try? await web.callAsyncJavaScript(staging, arguments: ["mode": mode, "index": index], contentWorld: .defaultClient)
        try? await Task.sleep(nanoseconds: 40_000_000)
        return (done as? Bool) == true
    }

    /// Where a part drawn alone has ink.
    enum Ink {
        case none
        case cut(CGImage, CGRect)
        case failed
    }

    /// `image` cut to where it is not clear, in 8 bits a channel.
    private func inked(_ image: CGImage) -> Ink {
        let w = image.width, h = image.height
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let data = context.data else { return .failed }
        context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        let pixels = data.bindMemory(to: UInt8.self, capacity: w * h * 4)
        var left = w, top = h, right = -1, bottom = -1
        for y in 0..<h {
            let row = y * w * 4
            for x in 0..<w where pixels[row + x * 4 + 3] != 0 {
                left = min(left, x)
                right = max(right, x)
                top = min(top, y)
                bottom = y
            }
        }
        guard right >= left, bottom >= top else { return .none }
        let rect = CGRect(x: left, y: top, width: right - left + 1, height: bottom - top + 1)
        guard let drawn = context.makeImage(), let cut = drawn.cropping(to: rect) else { return .failed }
        return .cut(cut, rect)
    }

    /// `rect` of the view drawn `width` pixels across.
    private func snapshot(_ rect: NSRect, _ width: CGFloat) async -> CGImage? {
        let config = WKSnapshotConfiguration()
        config.rect = rect
        config.snapshotWidth = NSNumber(value: Double(width / max(window.backingScaleFactor, 1)))
        let image = try? await web.takeSnapshot(configuration: config)
        return image?.cgImage(forProposedRect: nil, context: nil, hints: nil)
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
