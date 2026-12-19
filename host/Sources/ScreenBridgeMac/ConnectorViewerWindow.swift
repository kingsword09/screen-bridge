import AppKit
import CoreGraphics
import QuartzCore

// Candidate presentation only. No network, credentials, v3 ViewerSession, clipboard or files.
struct ConnectorViewerParameters {
    let protocolName: String
    let title: String
    let width: Int
    let height: Int

    var protocolLabel: String {
        protocolName == "windows_rdp" ? "Windows RDP" : "Apple Screen Sharing"
    }
}

struct ConnectorViewerState {
    let state: String
    let reason: String
    let mouseInput: Bool
    let keyboardInput: Bool

    var connected: Bool { state == "connected" }
    static let initial = Self(state: "connecting", reason: "", mouseInput: false, keyboardInput: false)
}

struct ConnectorRGBAFrame {
    static let maximumBytes = 64 * 1024 * 1024
    let width: Int
    let height: Int
    let stride: Int
    let bytes: Data

    static func validLayout(width: Int, height: Int, stride: Int, count: Int) -> Bool {
        guard width > 0, height > 0, stride > 0, count > 0, count <= maximumBytes else { return false }
        let (rowBytes, rowOverflow) = width.multipliedReportingOverflow(by: 4)
        let (required, sizeOverflow) = stride.multipliedReportingOverflow(by: height)
        return !rowOverflow && !sizeOverflow && stride >= rowBytes && required == count
    }

    func image() -> CGImage? {
        guard Self.validLayout(width: width, height: height, stride: stride, count: bytes.count),
              let provider = CGDataProvider(data: bytes as CFData),
              let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        // Explicit R,G,B,unused byte order: framebuffer alpha is always presented opaque.
        let bitmap = CGBitmapInfo.byteOrder32Big.union(CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue))
        return CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                       bytesPerRow: stride, space: colorSpace, bitmapInfo: bitmap,
                       provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
    }
}

private final class ConnectorFramebufferView: NSView {
    weak var controller: ConnectorViewerController?
    private let picture = CALayer()
    private var tracking: NSTrackingArea?
    private var pressedButtons = Set<Int>()
    private var wheelX = 0.0
    private var wheelY = 0.0
    private var pixelSize = CGSize(width: 1, height: 1)
    private var hasFrame = false

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = NSColor.black.cgColor
        picture.contentsGravity = .resizeAspect
        picture.minificationFilter = .linear
        picture.magnificationFilter = .nearest
        layer?.addSublayer(picture)
    }

    required init?(coder: NSCoder) { fatalError() }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func menu(for event: NSEvent) -> NSMenu? { nil }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.frame = bounds
        picture.contentsScale = window?.backingScaleFactor ?? 1
        CATransaction.commit()
    }

    func present(_ frame: ConnectorRGBAFrame) -> Bool {
        guard let image = frame.image() else { return false }
        pixelSize = CGSize(width: frame.width, height: frame.height)
        hasFrame = true
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = image
        CATransaction.commit()
        return true
    }

    func clear() {
        hasFrame = false
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = nil
        CATransaction.commit()
        resetInput()
    }

    func resetInput() {
        pressedButtons.removeAll()
        wheelX = 0
        wheelY = 0
    }

    private var videoRect: CGRect {
        let scale = min(bounds.width / pixelSize.width, bounds.height / pixelSize.height)
        let size = CGSize(width: pixelSize.width * scale, height: pixelSize.height * scale)
        return CGRect(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2,
                      width: size.width, height: size.height)
    }

    private func point(_ event: NSEvent, clamp: Bool) -> (Int, Int)? {
        guard hasFrame, bounds.width > 0, bounds.height > 0 else { return nil }
        let position = convert(event.locationInWindow, from: nil)
        let rect = videoRect
        guard rect.width > 0, rect.height > 0, clamp || rect.contains(position) else { return nil }
        let x = Int((max(0, min(1, (position.x - rect.minX) / rect.width)) * pixelSize.width).rounded(.down))
        let y = Int((max(0, min(1, (rect.maxY - position.y) / rect.height)) * pixelSize.height).rounded(.down))
        return (min(Int(pixelSize.width) - 1, x), min(Int(pixelSize.height) - 1, y))
    }

    private func move(_ event: NSEvent, clamp: Bool) -> Bool {
        guard controller?.canUseMouse == true, let (x, y) = point(event, clamp: clamp) else { return false }
        controller?.send(["type": "pointer_move", "x": x, "y": y])
        return true
    }

    override func updateTrackingAreas() {
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self)
        addTrackingArea(area)
        tracking = area
        super.updateTrackingAreas()
    }

    override func mouseMoved(with event: NSEvent) { _ = move(event, clamp: !pressedButtons.isEmpty) }
    override func mouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    override func rightMouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    override func otherMouseDragged(with event: NSEvent) { mouseMoved(with: event) }

    private func button(_ event: NSEvent, number: Int, down: Bool) {
        guard (0...2).contains(number), controller?.canUseMouse == true else { return }
        if !down && !pressedButtons.contains(number) { return }
        guard move(event, clamp: !down) else { return }
        if down { pressedButtons.insert(number) } else { pressedButtons.remove(number) }
        controller?.send(["type": "pointer_button", "button": number, "pressed": down])
    }

    override func mouseDown(with event: NSEvent) { button(event, number: 0, down: true) }
    override func mouseUp(with event: NSEvent) { button(event, number: 0, down: false) }
    override func rightMouseDown(with event: NSEvent) { button(event, number: 1, down: true) }
    override func rightMouseUp(with event: NSEvent) { button(event, number: 1, down: false) }
    override func otherMouseDown(with event: NSEvent) { button(event, number: event.buttonNumber, down: true) }
    override func otherMouseUp(with event: NSEvent) { button(event, number: event.buttonNumber, down: false) }

    override func scrollWheel(with event: NSEvent) {
        guard move(event, clamp: false) else { return }
        let units = event.hasPreciseScrollingDeltas ? 2.5 : 120.0
        wheelX -= Double(event.scrollingDeltaX) * units
        wheelY += Double(event.scrollingDeltaY) * units
        guard wheelX.isFinite, wheelY.isFinite else { controller?.closeForInputOverflow(); return }
        // A finite per-NSEvent burst, no native input queue. The Rust callback must also use a
        // bounded nonblocking queue and fail closed rather than losing key/button releases.
        for _ in 0..<16 {
            let x = Int(max(-256, min(255, wheelX.rounded(.towardZero))))
            let y = Int(max(-256, min(255, wheelY.rounded(.towardZero))))
            if x == 0 && y == 0 { return }
            wheelX -= Double(x)
            wheelY -= Double(y)
            controller?.send(["type": "pointer_wheel", "horizontal": x, "vertical": y])
        }
        if abs(wheelX) >= 1 || abs(wheelY) >= 1 { controller?.closeForInputOverflow() }
    }
}

final class ConnectorViewerController: NSObject, NSWindowDelegate {
    let window: NSWindow
    private let parameters: ConnectorViewerParameters
    private let framebuffer = ConnectorFramebufferView(frame: .zero)
    private let status = NSTextField(labelWithString: "")
    private var currentState = ConnectorViewerState.initial
    private var keyboardMonitor: Any?
    private var activeObserver: NSObjectProtocol?
    private var closed = false
    var onEvent: (([String: Any]) -> Void)?
    var onClosed: (() -> Void)?

    var canUseMouse: Bool { !closed && currentState.connected && currentState.mouseInput && window.isKeyWindow }
    private var canUseKeyboard: Bool { !closed && currentState.connected && currentState.keyboardInput && window.isKeyWindow }

    init(parameters: ConnectorViewerParameters) {
        self.parameters = parameters
        let available = NSScreen.main?.visibleFrame.size ?? CGSize(width: 1280, height: 800)
        let scale = min(1, min(max(320, available.width - 80) / CGFloat(parameters.width),
                               max(240, available.height - 120) / CGFloat(parameters.height)))
        let size = CGSize(width: max(320, CGFloat(parameters.width) * scale),
                          height: max(240, CGFloat(parameters.height) * scale + 44))
        window = NSWindow(contentRect: CGRect(origin: .zero, size: size),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.acceptsMouseMovedEvents = true
        window.title = "\(parameters.protocolLabel) — \(parameters.title)"
        window.contentMinSize = CGSize(width: 320, height: 240)
        window.delegate = self
        window.collectionBehavior = [.fullScreenPrimary]
        framebuffer.controller = self
        let content = NSView(frame: CGRect(origin: .zero, size: size))
        window.contentView = content
        status.font = .systemFont(ofSize: 12)
        status.textColor = .secondaryLabelColor
        status.maximumNumberOfLines = 2
        status.lineBreakMode = .byTruncatingTail
        for child in [status, framebuffer] {
            child.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(child)
        }
        NSLayoutConstraint.activate([
            status.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 10),
            status.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -10),
            status.topAnchor.constraint(equalTo: content.topAnchor, constant: 4),
            status.heightAnchor.constraint(equalToConstant: 36),
            framebuffer.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            framebuffer.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            framebuffer.topAnchor.constraint(equalTo: status.bottomAnchor, constant: 4),
            framebuffer.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        apply(.initial)
        keyboardMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { [weak self] event in
            guard let self, event.window === self.window, self.canUseKeyboard else { return event }
            return self.key(event) ? nil : event
        }
        activeObserver = NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification,
                                                               object: nil, queue: .main) { [weak self] _ in self?.focusLost() }
    }

    func show() {
        guard !closed else { return }
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(framebuffer)
        NSApp.activate(ignoringOtherApps: true)
    }

    func apply(_ state: ConnectorViewerState) {
        guard !closed else { return }
        if currentState.connected && (!state.connected || (currentState.mouseInput && !state.mouseInput)
                                     || (currentState.keyboardInput && !state.keyboardInput)) { focusLost() }
        currentState = state
        let label: String
        switch state.state {
        case "connected": label = state.mouseInput || state.keyboardInput ? "已连接" : "已连接 · 仅观看"
        case "failed": label = "连接失败"
        case "disconnected": label = "已断开"
        default: label = "连接中"
        }
        status.stringValue = "\(parameters.protocolLabel) · 候选 viewer · \(label)"
            + (state.reason.isEmpty ? "" : "\n\(state.reason)")
        status.setAccessibilityLabel(status.stringValue)
        if !state.connected { framebuffer.clear() }
    }

    func present(_ frame: ConnectorRGBAFrame) -> Bool {
        guard !closed, currentState.connected else { return true }
        return framebuffer.present(frame)
    }

    func send(_ input: [String: Any]) {
        guard !closed, currentState.connected else { return }
        onEvent?(["event": "input", "input": input])
    }

    private func key(_ event: NSEvent) -> Bool {
        guard let scancode = ViewerKeys.toScancode[event.keyCode] else { return false }
        switch event.type {
        case .keyDown, .keyUp:
            send(["type": "key", "code": Int(scancode), "pressed": event.type == .keyDown])
        case .flagsChanged:
            if event.keyCode == 0x39 {
                send(["type": "key", "code": 0x3A, "pressed": true])
                send(["type": "key", "code": 0x3A, "pressed": false])
            } else if let bit = ViewerKeys.modifierBits[event.keyCode] {
                send(["type": "key", "code": Int(scancode), "pressed": event.modifierFlags.rawValue & bit != 0])
            } else { return false }
        default: return false
        }
        return true
    }

    private func focusLost() {
        guard !closed else { return }
        framebuffer.resetInput()
        onEvent?(["event": "focus_lost"])
    }

    func closeForInputOverflow() {
        focusLost()
        window.close()
    }

    func windowDidResignKey(_ notification: Notification) { focusLost() }
    func windowWillClose(_ notification: Notification) { onClosed?() }

    func shutdown() {
        guard !closed else { return }
        closed = true
        onEvent = nil
        onClosed = nil
        if let keyboardMonitor { NSEvent.removeMonitor(keyboardMonitor) }
        keyboardMonitor = nil
        if let activeObserver { NotificationCenter.default.removeObserver(activeObserver) }
        activeObserver = nil
        framebuffer.clear()
        window.delegate = nil
        window.close()
    }
}
