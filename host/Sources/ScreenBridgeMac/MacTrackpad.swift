import AppKit

/// TP1. Owned by InputInjector under its input lock. Only fixed actions cross the wire.
struct MacTrackpad {
    enum Kind: UInt8 {
        case scroll = 1, magnify, rotate, smartMagnify, lookup, back, forward, notifications
        case missionControl, appWindows, leftSpace, rightSpace, desktop, apps

        // Use the default Mac shortcuts. Supply the flags on the key pair itself to avoid
        // pressing or releasing any of the viewer's physical or sticky modifiers.
        var shortcut: (CGKeyCode, CGEventFlags)? {
            let arrow: CGEventFlags = [.maskControl, .maskNumericPad, .maskSecondaryFn]
            switch self {
            case .scroll, .magnify, .rotate, .smartMagnify: return nil
            case .lookup:         return (0x02, [.maskControl, .maskCommand]) // D
            case .back:           return (0x21, .maskCommand) // [
            case .forward:        return (0x1E, .maskCommand) // ]
            case .notifications:  return (0x2D, .maskSecondaryFn) // N
            case .missionControl: return (0x7E, arrow)
            case .appWindows:     return (0x7D, arrow)
            case .leftSpace:      return (0x7B, arrow)
            case .rightSpace:     return (0x7C, arrow)
            case .desktop:        return (0x67, .maskSecondaryFn) // F11
            case .apps:           return (0x00, [.maskSecondaryFn, .maskShift]) // A
            }
        }
    }

    enum Phase: UInt8 {
        case discrete = 0, began = 1, changed = 2, ended = 4, cancelled = 8
    }

    struct Packet {
        let kind: Kind
        let phase: Phase
        let x: Int
        let y: Int

        init?(_ bytes: [UInt8]) {
            guard bytes.count == 6, let kind = Kind(rawValue: bytes[0]),
                  let phase = Phase(rawValue: bytes[1]) else { return nil }
            func signed(_ index: Int) -> Int {
                Int(Int16(bitPattern: UInt16(bytes[index]) | UInt16(bytes[index + 1]) << 8))
            }
            let x = signed(2), y = signed(4)
            guard phase == .changed || (x == 0 && y == 0) else { return nil }
            switch kind {
            case .scroll: guard phase != .discrete, abs(x) <= 1024, abs(y) <= 1024 else { return nil }
            case .magnify: guard phase != .discrete, abs(x) <= 4000, y == 0 else { return nil }
            case .rotate: guard phase != .discrete, abs(x) <= 4500, y == 0 else { return nil }
            default: guard phase == .discrete else { return nil }
            }
            self.kind = kind
            self.phase = phase
            self.x = x
            self.y = y
        }
    }

    private(set) var active: Kind?

    // Quartz doesn't publish gesture constructors. Keep the undocumented fields here,
    // probe local AppKit decoding before advertising TP1, and never accept field IDs
    // from a peer. See docs/mobile-mac-trackpad.md for provenance and limitations.
    private static func makeEvent(_ packet: Packet, source: CGEventSource?) -> CGEvent? {
        if packet.kind == .scroll {
            let ev = CGEvent(scrollWheelEvent2Source: source, units: .pixel, wheelCount: 2,
                             wheel1: Int32(packet.y), wheel2: Int32(packet.x), wheel3: 0)
            ev?.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
            ev?.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(packet.phase.rawValue))
            return ev
        }
        guard let ev = CGEvent(source: source), let type = CGEventType(rawValue: 29),
              let subtype = CGEventField(rawValue: 110), let phase = CGEventField(rawValue: 132),
              let scale = CGEventField(rawValue: 113), let angle = CGEventField(rawValue: 114) else { return nil }
        ev.type = type
        ev.setIntegerValueField(phase, value: Int64(packet.phase.rawValue))
        switch packet.kind {
        case .magnify:
            ev.setIntegerValueField(subtype, value: 8)
            ev.setDoubleValueField(scale, value: Double(packet.x) / 10000)
        case .rotate:
            ev.setIntegerValueField(subtype, value: 5)
            ev.setDoubleValueField(angle, value: Double(packet.x) / 100)
        case .smartMagnify:
            ev.setIntegerValueField(subtype, value: 22)
        default: return nil
        }
        return ev
    }

    static let available: Bool = {
        for (kind, expected) in [(Kind.magnify, NSEvent.EventType.magnify),
                                 (.rotate, .rotate), (.smartMagnify, .smartMagnify)] {
            let phase: Phase = kind == .smartMagnify ? .discrete : .began
            guard let packet = Packet([kind.rawValue, phase.rawValue, 0, 0, 0, 0]),
                  let event = makeEvent(packet, source: nil),
                  let decoded = NSEvent(cgEvent: event), decoded.type == expected,
                  phase == .discrete || decoded.phase == .began else { return false }
        }
        return true
    }()

    mutating func events(_ packet: Packet, source: CGEventSource?, flags: CGEventFlags) -> [CGEvent] {
        switch packet.phase {
        case .discrete, .began: guard active == nil else { return [] }
        case .changed, .ended, .cancelled: guard active == packet.kind else { return [] }
        }
        if let (key, keyFlags) = packet.kind.shortcut {
            guard let down = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true),
                  let up = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false) else { return [] }
            down.flags = keyFlags
            up.flags = keyFlags
            return [down, up]
        }
        if packet.phase == .ended || packet.phase == .cancelled { active = nil }
        guard let event = Self.makeEvent(packet, source: source) else { return [] }
        if packet.phase == .began { active = packet.kind }
        event.flags = flags
        return [event]
    }

    mutating func receive(_ packet: Packet, source: CGEventSource?, flags: CGEventFlags) {
        for event in events(packet, source: source, flags: flags) {
            event.post(tap: .cghidEventTap)
        }
    }

    mutating func cancel(source: CGEventSource?, flags: CGEventFlags) {
        guard let kind = active,
              let packet = Packet([kind.rawValue, Phase.cancelled.rawValue, 0, 0, 0, 0]) else { return }
        receive(packet, source: source, flags: flags)
    }
}
