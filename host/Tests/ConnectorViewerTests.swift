import AppKit
import CoreGraphics
import QuartzCore

// Compiled with the actual ConnectorViewerWindow/FFI sources by test-connector-viewer.sh.
// Only synthetic pixels and this process's own CALayers are inspected. No screen capture.
private enum FixtureFailure: Error, CustomStringConvertible {
    case failed(String)
    var description: String { switch self { case let .failed(message): return message } }
}

private final class Events {
    var names: [String] = []
    var allOnMain = true
}

private let recordEvent: LSEventCallback = { context, json in
    guard let context, let json else { return }
    let events = Unmanaged<Events>.fromOpaque(context).takeUnretainedValue()
    events.allOnMain = events.allOnMain && Thread.isMainThread
    guard let data = String(cString: json).data(using: .utf8),
          let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
          let event = object["event"] as? String else { return }
    events.names.append(event)
}

@main
private enum ConnectorViewerTests {
    private static var checks = 0

    private static func require(_ condition: @autoclosure () -> Bool, _ message: String) throws {
        checks += 1
        if !condition() { throw FixtureFailure.failed(message) }
    }

    private static func spin(until predicate: () -> Bool, seconds: TimeInterval = 3) throws {
        let deadline = Date().addingTimeInterval(seconds)
        while !predicate(), Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        }
        try require(predicate(), "native fixture run-loop timeout")
    }

    private static func json(_ object: [String: Any]) throws -> String {
        String(decoding: try JSONSerialization.data(withJSONObject: object), as: UTF8.self)
    }

    private static func parameters(_ title: String) throws -> String {
        try json(["protocol": "windows_rdp", "title": title, "width": 2, "height": 2])
    }

    private static func connectedState(mouse: Bool = false, keyboard: Bool = false) throws -> String {
        try json(["state": "connected", "reason": "", "mouse_input": mouse, "keyboard_input": keyboard])
    }

    private static func open(_ text: String, events: Events) -> UInt64 {
        text.withCString { ls_connector_viewer_open($0, recordEvent, Unmanaged.passUnretained(events).toOpaque()) }
    }

    private static func push(_ id: UInt64, _ bytes: [UInt8], width: UInt32 = 2, height: UInt32 = 2,
                             stride: UInt32 = 12, count: Int? = nil) -> Bool {
        bytes.withUnsafeBufferPointer {
            ls_connector_viewer_push_rgba(id, $0.baseAddress, count ?? bytes.count, width, height, stride)
        }
    }

    // Top row red/green, bottom row blue/white. Alpha deliberately varies: presentation must
    // ignore it. Magenta row padding must not become a third pixel or shift the second row.
    private static let pixels: [UInt8] = [
        255, 0, 0, 0, 0, 255, 0, 127, 255, 0, 255, 255,
        0, 0, 255, 1, 255, 255, 255, 0, 255, 0, 255, 255,
    ]

    private static func render(_ image: CGImage) throws -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: 16)
        let drawn = bytes.withUnsafeMutableBytes { storage -> Bool in
            guard let space = CGColorSpace(name: CGColorSpace.sRGB),
                  let context = CGContext(data: storage.baseAddress, width: 2, height: 2,
                                          bitsPerComponent: 8, bytesPerRow: 8, space: space,
                                          bitmapInfo: CGBitmapInfo.byteOrder32Big.rawValue
                                            | CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.interpolationQuality = .none
            context.setBlendMode(.copy)
            context.draw(image, in: CGRect(x: 0, y: 0, width: 2, height: 2))
            return true
        }
        try require(drawn, "CoreGraphics context construction failed")
        return bytes
    }

    private static func verifyColors(_ image: CGImage) throws {
        try require(image.width == 2 && image.height == 2, "image dimensions changed")
        try require(image.bytesPerRow == 12, "padded stride was discarded")
        try require(image.alphaInfo == .noneSkipLast, "framebuffer alpha is not ignored")
        try require(image.colorSpace?.name == CGColorSpace.sRGB, "image color space is not sRGB")
        let rendered = try render(image)
        try require(rendered == [255, 0, 0, 255, 0, 255, 0, 255,
                                          0, 0, 255, 255, 255, 255, 255, 255],
                    "RGBA colors, row order, padding or opaque alpha are incorrect")
    }

    private static func image(in layer: CALayer?) -> CGImage? {
        guard let layer else { return nil }
        if let contents = layer.contents, CFGetTypeID(contents as CFTypeRef) == CGImage.typeID {
            return (contents as! CGImage)
        }
        for child in layer.sublayers ?? [] {
            if let image = image(in: child) { return image }
        }
        return nil
    }

    private static func image(in view: NSView?) -> CGImage? {
        guard let view else { return nil }
        if let image = image(in: view.layer) { return image }
        for child in view.subviews {
            if let image = image(in: child) { return image }
        }
        return nil
    }

    private static func layoutAndImageBoundaries() throws {
        let frame = ConnectorRGBAFrame(width: 2, height: 2, stride: 12, bytes: Data(pixels))
        guard let image = frame.image() else { throw FixtureFailure.failed("actual raw-frame image construction failed") }
        try verifyColors(image)
        let invalid: [(Int, Int, Int, Int)] = [
            (0, 2, 12, 24), (-1, 2, 12, 24), (2, 0, 12, 24),
            (2, 2, 7, 14), (2, 2, 12, 23), (2, 2, 12, 25),
            (Int.max, 2, Int.max, 24), (2, Int.max, 12, 24),
            (2, 2, 12, -1), (1, 1, ConnectorRGBAFrame.maximumBytes + 1, ConnectorRGBAFrame.maximumBytes + 1),
        ]
        for (width, height, stride, count) in invalid {
            try require(!ConnectorRGBAFrame.validLayout(width: width, height: height, stride: stride, count: count),
                        "invalid or oversized layout accepted")
        }
        try require(ConnectorRGBAFrame.validLayout(width: 4096, height: 4096, stride: 16384,
                                                  count: 64 * 1024 * 1024), "64 MiB boundary rejected")
        try require(!ConnectorRGBAFrame.validLayout(width: 4096, height: 4097, stride: 16384,
                                                   count: 16384 * 4097), "over-64 MiB frame accepted")
        try require(ConnectorRGBAFrame(width: 2, height: 2, stride: 7, bytes: Data(pixels)).image() == nil,
                    "image bypassed invalid stride rejection")
    }

    private static func invalidOpen() throws {
        let events = Events()
        let invalid = [
            "{}", "not-json", String(repeating: "x", count: 4097),
            try json(["protocol": "screenbridge", "title": "fixture-invalid", "width": 2, "height": 2]),
            try json(["protocol": "windows_rdp", "title": "fixture-invalid", "width": true, "height": 2]),
            try json(["protocol": "windows_rdp", "title": "fixture-invalid", "width": 2.5, "height": 2]),
            try json(["protocol": "windows_rdp", "title": "fixture-invalid", "width": 2, "height": 0]),
            try json(["protocol": "windows_rdp", "title": "fixture-invalid", "width": 4096, "height": 4097]),
            try json(["protocol": "windows_rdp", "title": "fixture-invalid", "width": 2, "height": 2, "endpoint": "invalid.example"]),
        ]
        for text in invalid { try require(open(text, events: events) == 0, "invalid open retained a nonzero handle") }
        try require(ls_connector_viewer_open(nil, recordEvent, nil) == 0, "null open accepted")
        let valid = try parameters("fixture-invalid")
        try require(valid.withCString { ls_connector_viewer_open($0, nil, nil) } == 0, "null callback accepted")
        RunLoop.main.run(until: Date().addingTimeInterval(0.03))
        try require(events.names.isEmpty, "invalid open emitted a callback")
        try require(!NSApp.windows.contains { $0.title.contains("fixture-invalid") }, "invalid open created a window")
        try require(!push(0, pixels), "invalid handle accepted a frame")
    }

    private static func nativeCopyAndClose() throws {
        let events = Events()
        let title = "fixture-synthetic-rgba"
        let id = open(try parameters(title), events: events)
        try require(id != 0, "valid native open failed")
        defer { ls_connector_viewer_close(id) }
        let state = try connectedState()
        state.withCString { ls_connector_viewer_set_state(id, $0) }
        try require(!push(id, pixels, width: 0), "FFI accepted zero width")
        try require(!push(id, pixels, stride: 7), "FFI accepted insufficient stride")
        try require(!push(id, pixels, count: 23), "FFI accepted inconsistent byte count")
        // Deliberately oversized count must be rejected BEFORE dereferencing the tiny source.
        try require(!push(id, pixels, width: 4096, height: 4097, stride: 16384, count: 16384 * 4097),
                    "FFI copied an oversized frame")
        try require(!ls_connector_viewer_push_rgba(id, nil, 24, 2, 2, 12), "FFI accepted null pixel data")
        try require(push(id, [UInt8](repeating: 0, count: 24)), "first synthetic frame was rejected")
        var source = pixels
        try require(source.withUnsafeMutableBufferPointer {
            ls_connector_viewer_push_rgba(id, $0.baseAddress, $0.count, 2, 2, 12)
        }, "padded synthetic frame was rejected")
        // Mutate the same storage before main gets to consume it, not a copy-on-write clone.
        source.withUnsafeMutableBufferPointer { storage in
            for index in storage.indices { storage[index] = 0 }
        }
        var window: NSWindow?
        try spin {
            window = NSApp.windows.first { $0.title.contains(title) && $0.isVisible }
            return image(in: window?.contentView) != nil
        }
        guard let actual = image(in: window?.contentView) else { throw FixtureFailure.failed("native layer has no synthetic image") }
        try verifyColors(actual)
        try require(!events.names.contains("closed"), "native window closed before requested")
        ls_connector_viewer_close(id)
        try require(!push(id, pixels), "close returned while stale frames were still accepted")
        try spin { events.names.contains("closed") }
        try require(events.names.filter { $0 == "closed" }.count == 1, "closed callback was not unique")
        try require(events.names.last == "closed" && events.allOnMain, "closed was not last or callback ran off-main")
        try require(events.names.contains("focus_lost"), "close did not request held-input release")
        try require(window?.isVisible == false && image(in: window?.contentView) == nil, "close retained a visible or populated native layer")
        let count = events.names.count
        ls_connector_viewer_close(id)
        state.withCString { ls_connector_viewer_set_state(id, $0) }
        try require(!push(id, pixels), "released handle was revived")
        RunLoop.main.run(until: Date().addingTimeInterval(0.03))
        try require(events.names.count == count, "callback occurred after final closed")
    }

    private static func safeRdpFailureIsRenderedWithoutFeatureControls() throws {
        let events = Events()
        let title = "fixture-safe-rdp-failure"
        let id = open(try parameters(title), events: events)
        try require(id != 0, "RDP failure fixture open failed")
        defer { ls_connector_viewer_close(id) }

        let reason = "RDP 服务器身份未获信任：严格 TLS 证书校验未通过，连接已停止。"
        let state = try json([
            "state": "failed",
            "reason": reason,
            "mouse_input": false,
            "keyboard_input": false,
        ])
        state.withCString { ls_connector_viewer_set_state(id, $0) }
        try spin {
            guard let window = NSApp.windows.first(where: { $0.title.contains(title) }) else { return false }
            let labels = window.contentView?.subviews.compactMap { $0 as? NSTextField } ?? []
            return labels.contains {
                $0.stringValue.contains("Windows RDP · 候选 viewer · 连接失败")
                    && $0.stringValue.contains(reason)
            }
        }

        guard let window = NSApp.windows.first(where: { $0.title.contains(title) }) else {
            throw FixtureFailure.failed("RDP failure fixture window disappeared")
        }
        let labels = window.contentView?.subviews.compactMap { $0 as? NSTextField } ?? []
        try require(labels.count == 1, "candidate viewer exposed extra feature labels")
        let buttons = window.contentView?.subviews.filter { $0 is NSButton } ?? []
        try require(buttons.isEmpty, "candidate viewer exposed unrelated feature controls")
        try require(!labels[0].stringValue.contains("剪贴板"), "candidate viewer claimed clipboard support")
        try require(!labels[0].stringValue.contains("隐私屏"), "candidate viewer claimed privacy-screen support")

        ls_connector_viewer_close(id)
        try spin { events.names.last == "closed" }
    }

    private static func immediateCloseAndInvalidState() throws {
        for invalidState in [false, true] {
            let events = Events()
            let title = invalidState ? "fixture-invalid-state" : "fixture-immediate-close"
            let id = open(try parameters(title), events: events)
            try require(id != 0, "lifecycle fixture open failed")
            if invalidState {
                "{}".withCString { ls_connector_viewer_set_state(id, $0) }
            } else {
                ls_connector_viewer_close(id)
            }
            try require(!push(id, pixels), "close/invalid state did not synchronously reject frame")
            try spin { events.names.last == "closed" }
            try require(events.names.filter { $0 == "closed" }.count == 1 && events.allOnMain,
                        "immediate lifecycle did not finish once on main")
            try require(!NSApp.windows.contains { $0.title.contains(title) && $0.isVisible },
                        "immediately canceled open exposed a visible window")
        }
    }

    static func main() {
        let application = NSApplication.shared
        _ = application.setActivationPolicy(.accessory)
        application.finishLaunching()
        do {
            try layoutAndImageBoundaries()
            try invalidOpen()
            try nativeCopyAndClose()
            try safeRdpFailureIsRenderedWithoutFeatureControls()
            try immediateCloseAndInvalidState()
            print("connector native fixture: \(checks) checks passed; synthetic CALayer/CGImage only; keyboard mapping, physical presentation and endpoint interoperability unverified")
        } catch {
            fputs("connector native fixture failed: \(error)\n", stderr)
            exit(1)
        }
    }
}
