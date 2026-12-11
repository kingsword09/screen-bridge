import Foundation
import ReplayKit

public enum MobileHostAvailability: String, Codable, CaseIterable, Sendable {
    case available
    case requiresPermission = "requires_permission"
    case unsupported
}

public enum MobileHostState: String, Codable, CaseIterable, Sendable {
    case starting
    case authorized
    case streaming
    case inputUnavailable = "input_unavailable"
    case stopped
}

public struct MobileHostCapability: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let availability: MobileHostAvailability
    public let reason: String
    public let action: String?

    public init(id: String, availability: MobileHostAvailability, reason: String, action: String? = nil) {
        self.id = id
        self.availability = availability
        self.reason = reason
        self.action = action
    }
}

public struct MobileHostCapabilities: Codable, Equatable, Sendable {
    public let platform: String
    public let osVersion: String
    public let state: MobileHostState
    public let capabilities: [MobileHostCapability]
    public let limitation: String

    public static func probe() -> MobileHostCapabilities {
        let capture = MobileHostCapability(
            id: "screen_capture",
            availability: .requiresPermission,
            reason: "需要 ReplayKit Broadcast Extension 和系统录屏确认",
            action: "开始屏幕广播"
        )
        let input = MobileHostCapability(
            id: "remote_input",
            availability: .unsupported,
            reason: "iOS/iPadOS 不提供对任意 App 的通用远程键盘鼠标注入"
        )
        let audio = MobileHostCapability(
            id: "audio_capture",
            availability: .requiresPermission,
            reason: "音频是否可用取决于 ReplayKit 广播设置和用户选择"
        )
        let background = MobileHostCapability(
            id: "background_session",
            availability: .requiresPermission,
            reason: "只由 ReplayKit 广播扩展在系统允许的生命周期内维持"
        )
        return MobileHostCapabilities(
            platform: "ios",
            osVersion: ProcessInfo.processInfo.operatingSystemVersionString,
            state: .stopped,
            capabilities: [capture, input, audio, background],
            limitation: "屏幕广播会显示系统录屏指示；本评估不提供完整远程输入，也不承诺后台或锁屏持续运行。"
        )
    }

    public static func currentState() -> MobileHostState {
        let raw = UserDefaults(suiteName: "group.io.github.kingsword09.screenbridge")?.string(forKey: "mobileHostState")
        return MobileHostState(rawValue: raw ?? "stopped") ?? .stopped
    }
}
