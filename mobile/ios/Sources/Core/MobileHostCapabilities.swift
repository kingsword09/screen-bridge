import Foundation
import UIKit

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

    private enum CodingKeys: String, CodingKey {
        case platform
        case osVersion = "os_version"
        case state, capabilities, limitation
    }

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
            availability: .unsupported,
            reason: "当前 Broadcast Extension 原型只处理视频样本，尚未捕获或传输系统音频"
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
        // isCaptured also includes unrelated recordings and mirroring. Only our extension's
        // fresh, session-matched heartbeat is evidence of a ScreenBridge broadcast.
        guard let store = try? BroadcastSessionStore(),
              let config = try? store.readConfiguration(),
              let snapshot = try? store.readSnapshot(), snapshot.isLive(for: config.sessionID) else { return .stopped }
        switch snapshot.phase {
        case .authorized: return .authorized
        case .streaming: return .streaming
        default: return .stopped
        }
    }
}
