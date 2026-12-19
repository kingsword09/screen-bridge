import AppKit
import CoreGraphics
import Foundation

/// One authenticated RDP desktop session's native capture and input resources.
final class RdpDesktopSession {
    private let lock = NSLock()
    private let capture: RdpDesktopCapture
    private var injector: InputInjector?
    private var inputState = RdpDesktopInputState()
    private var width = 0
    private var height = 0
    private var active = false

    init() {
        capture = RdpDesktopCapture()
    }

    func start() throws -> RdpDesktopInfo {
        if let failure = RdpDesktopCapturePolicy.screenRecordingFailure(isGranted: HostPermissions.screenRecording) {
            throw HostError.capture(failure)
        }
        if let failure = HostPermissions.rdpInputFailure { throw HostError.capture(failure) }
        let info = try capture.start()
        lock.lock()
        width = Int(info.width)
        height = Int(info.height)
        injector = InputInjector(displayID: info.displayID, scrollScale: 1.0)
        active = true
        lock.unlock()
        return info
    }

    func copyLatestFrame(after sequence: UInt64) -> RdpDesktopFrame? {
        lock.lock(); defer { lock.unlock() }
        guard active else { return nil }
        return capture.latestFrame(after: sequence)
    }

    func isHealthy() -> Bool {
        lock.lock(); defer { lock.unlock() }
        guard active, HostPermissions.screenRecording, HostPermissions.rdpInputFailure == nil, capture.isHealthy else { return false }
        let session = CGSessionCopyCurrentDictionary() as? [String: Any]
        return session?["CGSSessionScreenIsLocked"] as? Bool != true
    }

    func key(code: UInt8, extended: Bool, extended1: Bool, down: Bool) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector else { return }
        switch inputState.key(code: code, extended: extended, extended1: extended1, down: down) {
        case let .down(scancode, isRepeat): injector.key(scancode: scancode, down: true, isRepeat: isRepeat)
        case let .up(scancode): injector.key(scancode: scancode, down: false, isRepeat: false)
        case nil: break
        }
    }

    func unicode(_ unit: UInt16, down: Bool) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector, let pressed = inputState.unicode(unit, down: down) else { return }
        injector.unicode(unit, down: pressed)
    }

    func mouseMove(x: UInt16, y: UInt16) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector else { return }
        injector.mouseMove(
            x: RdpDesktopInputState.normalizedCoordinate(x, dimension: width),
            y: RdpDesktopInputState.normalizedCoordinate(y, dimension: height)
        )
    }

    func mouseButton(_ button: UInt8, down: Bool, x: UInt16, y: UInt16, atCurrent: Bool = false) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector, let pressed = inputState.button(button, down: down) else { return }
        injector.mouseButton(
            button,
            down: pressed,
            x: RdpDesktopInputState.normalizedCoordinate(x, dimension: width),
            y: RdpDesktopInputState.normalizedCoordinate(y, dimension: height),
            atCurrent: atCurrent
        )
    }

    func mouseButtonRelative(_ button: UInt8, down: Bool, dx: Int32, dy: Int32) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector, let pressed = inputState.button(button, down: down) else { return }
        injector.mouseRelative(dx: Int16(clamping: dx), dy: Int16(clamping: dy))
        injector.mouseButton(button, down: pressed, x: 0, y: 0, atCurrent: true)
    }

    func mouseRelative(dx: Int32, dy: Int32) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector else { return }
        injector.mouseRelative(dx: Int16(clamping: dx), dy: Int16(clamping: dy))
    }

    func scroll(dx: Int16, dy: Int16) {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector else { return }
        injector.scroll(dx: dx, dy: dy)
    }

    func releaseAll() {
        lock.lock(); defer { lock.unlock() }
        guard active, let injector else { return }
        for unit in inputState.takePressedUnicode() { injector.unicode(unit, down: false) }
        inputState.clear()
        injector.releaseAll()
    }

    func stop() {
        lock.lock()
        if active || injector != nil {
            active = false
            if let injector {
                for unit in inputState.takePressedUnicode() { injector.unicode(unit, down: false) }
                inputState.clear()
                injector.releaseAll()
            }
            injector = nil
        }
        lock.unlock()
        // Stop outside the session lock. ScreenCaptureKit may wait for a callback that
        // publishes through this object, and that callback must be able to observe inactive.
        capture.stop()
    }

    deinit { stop() }
}
