import AppKit

@main enum MacTrackpadTests {
    static func main() {
        precondition(MacTrackpad.available)
        var pad = MacTrackpad()
        func send(_ bytes: [UInt8]) -> [CGEvent] {
            pad.events(MacTrackpad.Packet(bytes)!, source: nil, flags: [.maskShift])
        }
        for invalid: [UInt8] in [[], [1, 1, 0], [1, 1, 0, 0, 0, 0, 0], [255, 0, 0, 0, 0, 0],
                                 [1, 0, 0, 0, 0, 0], [1, 2, 0, 128, 0, 0], [2, 2, 0, 0, 1, 0],
                                 [3, 2, 0, 120, 0, 0], [2, 4, 1, 0, 0, 0], [3, 3, 0, 0, 0, 0],
                                 [4, 1, 0, 0, 0, 0], [9, 0, 1, 0, 0, 0]] {
            precondition(MacTrackpad.Packet(invalid) == nil)
        }
        precondition(send([2, 2, 0, 0, 0, 0]).isEmpty)
        for kind: UInt8 in 1...3 {
            let begin = send([kind, 1, 0, 0, 0, 0])
            precondition(NSEvent(cgEvent: begin[0])?.phase == .began)
            precondition(send([2, 1, 0, 0, 0, 0]).isEmpty)
            precondition(send([6, 0, 0, 0, 0, 0]).isEmpty)
            let changed = send([kind, 2, 0x0c, 0xfe, 0, 0]) // -500
            let event = NSEvent(cgEvent: changed[0])!
            precondition(event.phase == .changed && event.modifierFlags.contains(.shift))
            switch kind {
            case 1:
                precondition(event.type == .scrollWheel && event.hasPreciseScrollingDeltas)
                precondition(event.scrollingDeltaX < 0 && event.scrollingDeltaY == 0)
            case 2: precondition(event.type == .magnify && abs(event.magnification + 0.05) < 0.0001)
            default: precondition(event.type == .rotate && event.rotation == -5)
            }
            let end = send([kind, 4, 0, 0, 0, 0])
            precondition(NSEvent(cgEvent: end[0])?.phase == .ended && pad.active == nil)
            _ = send([kind, 1, 0, 0, 0, 0])
            let cancel = send([kind, 8, 0, 0, 0, 0])
            precondition(NSEvent(cgEvent: cancel[0])?.phase == .cancelled && pad.active == nil)
        }
        precondition(NSEvent(cgEvent: send([4, 0, 0, 0, 0, 0])[0])?.type == .smartMagnify)
        let keys: [Int64] = [0x02, 0x21, 0x1E, 0x2D, 0x7E, 0x7D, 0x7B, 0x7C, 0x67, 0]
        for (index, key) in keys.enumerated() {
            let pair = send([UInt8(index + 5), 0, 0, 0, 0, 0])
            precondition(pair.map(\.type) == [.keyDown, .keyUp])
            precondition(pair.allSatisfy { $0.getIntegerValueField(.keyboardEventKeycode) == key })
            precondition(pair[0].flags == pair[1].flags && !pair[0].flags.isEmpty)
        }
        print("TP1 packet validation, AppKit event phases/values and shortcut pairs passed")
        if CommandLine.arguments.contains("--self-delivery") { verifyLocalDelivery() }
    }

    /// Optional WindowServer check. Never post globally or send a shortcut.
    private static func verifyLocalDelivery() {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        app.finishLaunching()
        var pad = MacTrackpad()
        let packets: [[UInt8]] = [
            [2, 1, 0, 0, 0, 0], [2, 2, 232, 3, 0, 0], [2, 4, 0, 0, 0, 0],
            [3, 1, 0, 0, 0, 0], [3, 2, 0, 1, 0, 0], [3, 4, 0, 0, 0, 0],
            [4, 0, 0, 0, 0, 0],
        ]
        for bytes in packets {
            let pair = pad.events(MacTrackpad.Packet(bytes)!, source: nil, flags: [])
            pair[0].postToPid(getpid())
        }
        let deadline = Date().addingTimeInterval(3)
        var types: [NSEvent.EventType] = []
        while types.count < packets.count,
              let event = app.nextEvent(matching: .any, until: deadline, inMode: .default, dequeue: true) {
            switch event.type {
            case .magnify, .rotate, .smartMagnify: types.append(event.type)
            default: break
            }
        }
        precondition(types == [.magnify, .magnify, .magnify, .rotate, .rotate, .rotate, .smartMagnify])
        print("Received all 7 gestures in the test process via WindowServer")
    }
}
