// The slide renderer behind `--wis-render-slides` (`src/canvas/deck/slides.rs`).
// Quick Look turns a PowerPoint file into HTML in its own process; an offscreen
// web view, with scripts, remote loads and navigation off, draws each slide
// and reports where its lines of text sit. Each slide goes to Rust through
// the sink as two JPEGs and the lines as JSON. A slide with builds also
// goes as a JPEG without its animated parts and each part as a PNG alone.
//
// A Word file goes the same way behind `--wis-render-document`, laid out in
// pages first.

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
/// Two hundred inches in points.
private let maxSide: CGFloat = 14400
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
    return waited { await render(file, work, max, builds, out) }
}

/// A Word file's pages, of the `width` and `height` in points its first
/// section gives when Rust read them from the file, else 0, with what
/// Quick Look drops put back by the `layout` Rust read (JSON), if any.
@_cdecl("wis_document_render")
public func wisDocumentRender(
    _ file: UnsafePointer<CChar>, _ work: UnsafePointer<CChar>, _ max: Int,
    _ width: Double, _ height: Double, _ layout: UnsafePointer<CChar>?,
    _ sink: WisSlideSink, _ context: UnsafeMutableRawPointer?
) -> Int32 {
    let file = URL(fileURLWithPath: String(cString: file))
    let work = URL(fileURLWithPath: String(cString: work), isDirectory: true)
    let layout = layout.map { String(cString: $0) }
    let out = Sink(call: sink, context: context)
    return waited { await renderDocument(file, work, max, (width, height), layout, out) }
}

/// Runs `job` on the main actor, turning the run loop until it is done.
private func waited(_ job: @escaping @MainActor @Sendable () async -> Int32) -> Int32 {
    let done = Done()
    MainActor.assumeIsolated {
        NSApplication.shared.setActivationPolicy(.prohibited)
        Task { @MainActor in done.code = await job() }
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
    var plan = builds.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    await view.stretch(plan)
    await view.draw(plan)
    await view.shape(plan)
    let parts = (shown: plan?["shown"] as? Int, slides: plan?["slides"] as? [Any])
    plan = nil
    guard let slides = await view.measured(), !slides.isEmpty else { return 2 }
    let planned = plans(parts.shown, parts.slides, drawn: slides.count)
    let buildsUntil = Date().addingTimeInterval(buildSeconds)
    var partsLeft = maxParts
    for (at, slide) in slides.prefix(max).enumerated() {
        guard let pictures = await view.picture(slide) else { return 2 }
        var layered: Layered?
        if let targets = planned[at], partsLeft > 0, Date() < buildsUntil {
            layered = await view.layered(slide, targets, size: (pictures.width, pictures.height), until: buildsUntil)
            partsLeft -= layered?.count ?? 0
        }
        if !send(sink, at, slides.count, pictures, slide.lines, layered) { break }
    }
    view.close()
    return 0
}

/// 0 when every page went to the sink (or it stopped them), 1 when Quick
/// Look made nothing of the file, 2 when the web view failed.
@MainActor
private func renderDocument(_ file: URL, _ work: URL, _ max: Int, _ size: (Double, Double), _ layout: String?, _ sink: Sink) async -> Int32 {
    guard let page = quickLook(file, work) else { return 1 }
    guard let view = await Renderer.made(work), await view.load(page) else { return 2 }
    guard let laid = await view.paginated(size, layout: layout, max: max), !laid.pages.isEmpty else { return 2 }
    for (at, page) in laid.pages.enumerated() {
        guard let pictures = await view.picture(page, show: DocumentScripts.showPage) else { return 2 }
        if !send(sink, at, laid.count, pictures, page.lines, nil) { break }
    }
    view.close()
    return 0
}

/// Hands one slide or page to Rust; `false` when it wants no more.
private func send(_ sink: Sink, _ at: Int, _ count: Int, _ pictures: Pictures, _ lines: [[Any]], _ layered: Layered?) -> Bool {
    let lines = (try? JSONSerialization.data(withJSONObject: lines)) ?? Data("[]".utf8)
    return pictures.full.withUnsafeBytes { full in
        pictures.small.withUnsafeBytes { small in
            (layered?.base ?? Data()).withUnsafeBytes { base in
                withOptionalCString(layered?.layers) { layers in
                    (String(decoding: lines, as: UTF8.self)).withCString { text in
                        sink.call(
                            sink.context, at, count, pictures.width, pictures.height,
                            full.bindMemory(to: UInt8.self).baseAddress, full.count,
                            small.bindMemory(to: UInt8.self).baseAddress, small.count, text,
                            base.isEmpty ? nil : base.bindMemory(to: UInt8.self).baseAddress, base.count, layers)
                    }
                }
            }
        }
    }
}

private func withOptionalCString<T>(_ text: String?, _ body: (UnsafePointer<CChar>?) -> T) -> T {
    guard let text else { return body(nil) }
    return text.withCString { body($0) }
}

/// Each drawn slide's parts to find, as JSON, when Rust's list of slides
/// matches the slides Quick Look drew.
private func plans(_ shown: Int?, _ slides: [Any]?, drawn: Int) -> [Int: String] {
    guard let shown, shown == drawn, let slides else { return [:] }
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

    func stretch(_ plan: [String: Any]?) async {
        guard let plan, let shown = plan["shown"] as? Int, let fills = plan["stretch"] as? [Any], !fills.isEmpty,
              let json = try? JSONSerialization.data(withJSONObject: fills) else { return }
        _ = try? await web.callAsyncJavaScript(
            PageScripts.stretching, arguments: ["shown": shown, "fills": String(decoding: json, as: UTF8.self)], contentWorld: .defaultClient)
    }

    func draw(_ plan: [String: Any]?) async {
        guard let plan, let shown = plan["shown"] as? Int, let diagrams = plan["diagrams"] as? [Any],
              diagrams.contains(where: { ($0 as? [Any])?.isEmpty == false }),
              let json = try? JSONSerialization.data(withJSONObject: diagrams) else { return }
        _ = try? await web.callAsyncJavaScript(
            PageScripts.drawing, arguments: ["shown": shown, "diagrams": String(decoding: json, as: UTF8.self)], contentWorld: .defaultClient)
    }

    func shape(_ plan: [String: Any]?) async {
        guard let plan, let shown = plan["shown"] as? Int, let shapes = plan["shapes"] as? [Any],
              shapes.contains(where: { ($0 as? [Any])?.isEmpty == false }),
              let json = try? JSONSerialization.data(withJSONObject: shapes) else { return }
        let arguments: [String: Any] = ["shown": shown, "shapes": String(decoding: json, as: UTF8.self)]
        _ = try? await web.callAsyncJavaScript(PageScripts.shaping, arguments: arguments, contentWorld: .defaultClient)
    }

    func measured() async -> [Measured]? {
        guard let text = try? await web.callAsyncJavaScript(PageScripts.measure, contentWorld: .defaultClient) as? String,
              let slides = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [[String: Any]] else { return nil }
        return fitted(slides.compactMap(measuredOf))
    }

    /// A Word document laid out in pages: how many there are, and the first
    /// `max` of them.
    func paginated(_ size: (Double, Double), layout: String?, max: Int) async -> (count: Int, pages: [Measured])? {
        let arguments: [String: Any] = ["pageWidth": size.0, "height": size.1, "max": max, "layout": layout ?? NSNull()]
        guard let text = try? await web.callAsyncJavaScript(DocumentScripts.pages, arguments: arguments, contentWorld: .defaultClient) as? String,
              let laid = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
              let count = laid["count"] as? Int, let pages = laid["pages"] as? [[String: Any]] else { return nil }
        return (count: count, pages: fitted(pages.compactMap(measuredOf)))
    }

    private func measuredOf(_ slide: [String: Any]) -> Measured? {
        guard let index = slide["index"] as? Int, let w = slide["w"] as? Double, let h = slide["h"] as? Double,
              w >= 1, h >= 1 else { return nil }
        return Measured(index: index, width: w, height: h, lines: slide["lines"] as? [[Any]] ?? [])
    }

    /// Sizes the window to the largest of `measured`, which it gives back;
    /// none when one is too large to draw.
    private func fitted(_ measured: [Measured]) -> [Measured] {
        let wide = measured.map(\.width).max() ?? 1000
        let tall = measured.map(\.height).max() ?? 800
        guard wide <= maxSide, tall <= maxSide else { return [] }
        let size = NSSize(width: wide + 40, height: tall + 40)
        window.setContentSize(size)
        web.frame = NSRect(origin: .zero, size: size)
        return measured
    }

    func picture(_ slide: Measured, show: String = PageScripts.show) async -> Pictures? {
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
        guard let box = try? await web.callAsyncJavaScript(PageScripts.show, arguments: ["at": slide.index], contentWorld: .defaultClient) as? [Double],
              box.count == 4,
              let found = try? await web.callAsyncJavaScript(PageScripts.find, arguments: ["at": slide.index, "targets": targets], contentWorld: .defaultClient) as? [Int],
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
        let done = try? await web.callAsyncJavaScript(PageScripts.staging, arguments: ["mode": mode, "index": index], contentWorld: .defaultClient)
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
