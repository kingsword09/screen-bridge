import UIKit
import UIKit.UIGestureRecognizerSubclass
import ScreenBridgeAppleCore

/// Direct fingers only. UIKit continues to recognize one-finger taps, holds and pans.
/// The first lift ends the remote action. Ignore the remaining contacts until all lift.
final class MacTrackpadRecognizer: UIGestureRecognizer {
    // TP1 mobile ABI in screenbridge_mobile.h
    private enum Action: UInt8 { case begin, move, end, cancel, flush }
    private enum Reply: UInt8 { case idle, wait, haptic, drag, rightClick }

    var onButton: ((UInt8, Bool) -> Void)?
    var onDrag: ((CGPoint, TimeInterval) -> Void)?
    var onHaptic: (() -> Void)?

    private weak var session: ViewerSession?
    private var flags: UInt8 = 0
    private var fingers: Set<UITouch> = []
    private var active = false
    private var draining = false
    private var dragging = false
    private var lastCenter = CGPoint.zero
    private var lastTime: TimeInterval = 0
    private var pending: DispatchWorkItem?

    func configure(session: ViewerSession?, flags: UInt8) {
        guard self.session !== session || self.flags != flags || isEnabled != (session != nil) else { return }
        cancelInput()
        isEnabled = false
        self.session = session
        self.flags = flags
        isEnabled = session != nil
    }

    private func send(_ action: Action, points: [Float] = []) -> Reply {
        guard let session else { return .idle }
        let result = session.trackpad(action: action.rawValue, points: points,
                                      width: Float(view?.bounds.width ?? 0), flags: flags)
        return Reply(rawValue: result) ?? .idle
    }

    private func setDragging(_ down: Bool) {
        guard dragging != down else { return }
        dragging = down
        onButton?(0, down)
        if down { onHaptic?() }
    }

    func cancelInput() {
        pending?.cancel()
        pending = nil
        _ = send(.cancel)
        setDragging(false)
        active = false
        draining = !fingers.isEmpty
    }

    private func sample(_ action: Action, at time: TimeInterval) {
        guard (2...4).contains(fingers.count) else { cancelInput(); return }
        var points: [Float] = []
        var center = CGPoint.zero
        for touch in fingers {
            let p = touch.location(in: view)
            points.append(Float(p.x))
            points.append(Float(p.y))
            center.x += p.x / CGFloat(fingers.count)
            center.y += p.y / CGFloat(fingers.count)
        }
        setDragging(send(action, points: points) == .drag)
        if dragging {
            onDrag?(CGPoint(x: center.x - lastCenter.x, y: center.y - lastCenter.y), time - lastTime)
        }
        lastCenter = center
        lastTime = time
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        fingers.formUnion(touches)
        guard !draining, fingers.count >= 2 else { return }
        if active {
            sample(.move, at: event.timestamp)
        } else {
            state = .began
            guard state == .began || state == .changed else { return }
            pending?.cancel()
            pending = nil
            active = true
            sample(.begin, at: event.timestamp)
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard active else { return }
        state = .changed
        sample(.move, at: event.timestamp)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        fingers.subtract(touches)
        if active {
            active = false
            draining = true
            setDragging(false)
            switch send(.end) {
            case .wait:
                let work = DispatchWorkItem { [weak self] in
                    guard let self, self.send(.flush) == .rightClick else { return }
                    self.pending = nil
                    self.onButton?(1, true)
                    self.onButton?(1, false)
                    self.onHaptic?()
                }
                pending = work
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.28, execute: work)
            case .haptic: onHaptic?()
            default: break
            }
        }
        if fingers.isEmpty { state = state == .possible ? .failed : .ended }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        cancelInput()
        state = state == .possible ? .failed : .cancelled
    }

    override func reset() {
        if active { cancelInput() }
        fingers.removeAll()
        draining = false
        super.reset()
    }
}
