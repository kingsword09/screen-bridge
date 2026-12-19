import Foundation

/// Pure mapping and held-input state for the desktop events admitted by RDP.
struct RdpDesktopInputState {
    enum KeyAction {
        case down(scancode: UInt16, isRepeat: Bool)
        case up(scancode: UInt16)
    }

    private(set) var pressedKeys: Set<UInt16> = []
    private(set) var pressedButtons: Set<UInt8> = []
    private(set) var pressedUnicode: Set<UInt16> = []

    mutating func key(code: UInt8, extended: Bool, extended1: Bool, down: Bool) -> KeyAction? {
        guard let scancode = Self.scancode(code: code, extended: extended, extended1: extended1) else { return nil }
        if down {
            let inserted = pressedKeys.insert(scancode).inserted
            return .down(scancode: scancode, isRepeat: !inserted)
        }
        guard pressedKeys.remove(scancode) != nil else { return nil }
        return .up(scancode: scancode)
    }

    mutating func button(_ button: UInt8, down: Bool) -> Bool? {
        guard button <= 4 else { return nil }
        if down { return pressedButtons.insert(button).inserted ? true : nil }
        guard pressedButtons.remove(button) != nil else { return nil }
        return false
    }

    mutating func unicode(_ unit: UInt16, down: Bool) -> Bool? {
        if down { return pressedUnicode.insert(unit).inserted ? true : nil }
        guard pressedUnicode.remove(unit) != nil else { return nil }
        return false
    }

    mutating func takePressedUnicode() -> [UInt16] {
        let held = Array(pressedUnicode)
        pressedUnicode.removeAll(keepingCapacity: false)
        return held
    }

    mutating func clear() {
        pressedKeys.removeAll(keepingCapacity: false)
        pressedButtons.removeAll(keepingCapacity: false)
        pressedUnicode.removeAll(keepingCapacity: false)
    }

    static func scancode(code: UInt8, extended: Bool, extended1: Bool) -> UInt16? {
        guard !(extended && extended1) else { return nil }
        let prefix: UInt16 = extended1 ? 0xE100 : (extended ? 0xE000 : 0)
        return prefix | UInt16(code)
    }

    /// InputInjector accepts normalized coordinates while IronRDP reports pixels.
    static func normalizedCoordinate(_ pixel: UInt16, dimension: Int) -> UInt16 {
        guard dimension > 1 else { return 0 }
        let clamped = min(Int(pixel), dimension - 1)
        return UInt16((Double(clamped) * 65535.0 / Double(dimension - 1)).rounded())
    }
}
