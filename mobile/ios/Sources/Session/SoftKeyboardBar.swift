import SwiftUI
import ScreenBridgeAppleCore

struct SoftKeyboardBar: View {
    @ObservedObject var viewModel: SessionViewModel

    private struct KeyChip: Identifiable {
        let id: String
        let label: String
        let scancode: UInt16
        let isModifier: Bool
    }

    private var isWindowsHost: Bool {
        viewModel.info.hostOS == P.osWindows
    }

    private var modifierChips: [KeyChip] {
        if isWindowsHost {
            return [
                KeyChip(id: "ctrl", label: "Ctrl", scancode: ScreenBridgeScancode.lCtrl, isModifier: true),
                KeyChip(id: "alt", label: "Alt", scancode: ScreenBridgeScancode.lAlt, isModifier: true),
                KeyChip(id: "shift", label: "Shift", scancode: ScreenBridgeScancode.lShift, isModifier: true),
                KeyChip(id: "win", label: "Win", scancode: ScreenBridgeScancode.lWin, isModifier: true),
            ]
        }
        return [
            KeyChip(id: "cmd", label: "⌘ Cmd", scancode: ScreenBridgeScancode.lWin, isModifier: true),
            KeyChip(id: "opt", label: "⌥ Opt", scancode: ScreenBridgeScancode.lAlt, isModifier: true),
            KeyChip(id: "ctrl", label: "⌃ Ctrl", scancode: ScreenBridgeScancode.lCtrl, isModifier: true),
            KeyChip(id: "shift", label: "⇧ Shift", scancode: ScreenBridgeScancode.lShift, isModifier: true),
        ]
    }

    private var actionChips: [KeyChip] {
        [
            KeyChip(id: "esc", label: "Esc", scancode: ScreenBridgeScancode.esc, isModifier: false),
            KeyChip(id: "tab", label: "Tab", scancode: ScreenBridgeScancode.tab, isModifier: false),
            KeyChip(id: "up", label: "↑", scancode: ScreenBridgeScancode.up, isModifier: false),
            KeyChip(id: "down", label: "↓", scancode: ScreenBridgeScancode.down, isModifier: false),
            KeyChip(id: "left", label: "←", scancode: ScreenBridgeScancode.left, isModifier: false),
            KeyChip(id: "right", label: "→", scancode: ScreenBridgeScancode.right, isModifier: false),
            KeyChip(id: "del", label: "Del", scancode: ScreenBridgeScancode.delete, isModifier: false),
            KeyChip(id: "home", label: "Home", scancode: ScreenBridgeScancode.home, isModifier: false),
            KeyChip(id: "end", label: "End", scancode: ScreenBridgeScancode.end, isModifier: false),
            KeyChip(id: "pgup", label: "PgUp", scancode: ScreenBridgeScancode.pageUp, isModifier: false),
            KeyChip(id: "pgdn", label: "PgDn", scancode: ScreenBridgeScancode.pageDown, isModifier: false),
            KeyChip(id: "f1", label: "F1", scancode: ScreenBridgeScancode.f1, isModifier: false),
            KeyChip(id: "f2", label: "F2", scancode: ScreenBridgeScancode.f2, isModifier: false),
            KeyChip(id: "f3", label: "F3", scancode: ScreenBridgeScancode.f3, isModifier: false),
            KeyChip(id: "f4", label: "F4", scancode: ScreenBridgeScancode.f4, isModifier: false),
            KeyChip(id: "f5", label: "F5", scancode: ScreenBridgeScancode.f5, isModifier: false),
            KeyChip(id: "f6", label: "F6", scancode: ScreenBridgeScancode.f6, isModifier: false),
            KeyChip(id: "f7", label: "F7", scancode: ScreenBridgeScancode.f7, isModifier: false),
            KeyChip(id: "f8", label: "F8", scancode: ScreenBridgeScancode.f8, isModifier: false),
            KeyChip(id: "f9", label: "F9", scancode: ScreenBridgeScancode.f9, isModifier: false),
            KeyChip(id: "f10", label: "F10", scancode: ScreenBridgeScancode.f10, isModifier: false),
            KeyChip(id: "f11", label: "F11", scancode: ScreenBridgeScancode.f11, isModifier: false),
            KeyChip(id: "f12", label: "F12", scancode: ScreenBridgeScancode.f12, isModifier: false),
        ]
    }

    var body: some View {
        HStack(spacing: 8) {
            Button {
                viewModel.showKeyboard.toggle()
            } label: {
                Image(systemName: viewModel.showKeyboard ? "keyboard.chevron.compact.down" : "keyboard")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(.white)
                    .frame(width: 34, height: 32)
                    .background(viewModel.showKeyboard ? Color.accentColor.opacity(0.85) : Color.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 8))
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(modifierChips) { chip in
                        let active = viewModel.stickyModifiers.contains(chip.scancode)
                        Button {
                            viewModel.toggleStickyModifier(chip.scancode)
                        } label: {
                            Text(chip.label)
                                .font(.system(size: 12.5, weight: active ? .semibold : .medium))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 10)
                                .frame(height: 32)
                                .background(
                                    active ? Color.accentColor : Color.white.opacity(0.14),
                                    in: RoundedRectangle(cornerRadius: 8)
                                )
                        }
                    }

                    Divider()
                        .frame(height: 20)
                        .overlay(Color.white.opacity(0.25))

                    ForEach(actionChips) { chip in
                        Button {
                            viewModel.sendSpecialKey(chip.scancode)
                        } label: {
                            Text(chip.label)
                                .font(.system(size: 12.5, weight: .medium))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 10)
                                .frame(height: 32)
                                .background(Color.white.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }
                .padding(.vertical, 2)
            }

            Button {
                viewModel.releaseStickyModifiers()
                viewModel.showKeyboard = false
                viewModel.showModifierBar = false
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.85))
                    .frame(width: 30, height: 32)
                    .background(Color.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(.ultraThinMaterial.opacity(0.95), in: RoundedRectangle(cornerRadius: 12))
        .background(Color.black.opacity(0.65), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .stroke(Color.white.opacity(0.16), lineWidth: 0.5)
        )
        .environment(\.colorScheme, .dark)
    }
}
