import Foundation
import Security

enum BroadcastPhase: String, Codable {
    case authorized, streaming, paused, stopped, failed
}

struct BroadcastConfiguration: Codable {
    let sessionID: UUID
    let createdAt: Date
    let port: UInt16
    static let lifetime: TimeInterval = 120

    func isFresh(at now: Date = Date()) -> Bool {
        let age = now.timeIntervalSince(createdAt)
        return age >= 0 && age <= Self.lifetime && port > 0 && port < UInt16.max
    }
}

struct BroadcastSnapshot: Codable {
    let sessionID: UUID
    var phase: BroadcastPhase
    var updatedUptime: TimeInterval
    var updatedAt = Date()
    var width = 0
    var height = 0
    var encodedFrames: UInt64 = 0
    var acceptedFrames: UInt64 = 0
    var viewerConnected = false
    var message: String?

    func isLive(for id: UUID, at uptime: TimeInterval = ProcessInfo.processInfo.systemUptime, now: Date = Date()) -> Bool {
        let age = uptime - updatedUptime
        let wallAge = now.timeIntervalSince(updatedAt)
        // Both clocks must be fresh, so a previous boot's uptime cannot accidentally match
        // after a reboot. A wall-clock adjustment conservatively makes the status unavailable.
        return sessionID == id && age >= 0 && age <= 5 && wallAge >= 0 && wallAge <= 5 &&
            [.authorized, .streaming, .paused].contains(phase)
    }
}

/// Pure containing-app interpretation of the persisted extension heartbeat. Terminal or stale
/// extension state invalidates the one-time credential; a fresh configuration with no snapshot
/// remains available while ReplayKit is waiting for the user to start the broadcast.
enum BroadcastHostRefreshDisposition: Equatable {
    case waitingForSystemStart
    case active
    case stopped
    case failed
    case extensionLost
    case expired
    case invalidStatus

    var shouldRemoveCredential: Bool {
        switch self {
        case .stopped, .failed, .extensionLost, .expired, .invalidStatus: return true
        case .waitingForSystemStart, .active: return false
        }
    }

    var shouldClearPrepared: Bool {
        switch self {
        case .stopped, .failed, .extensionLost, .expired, .invalidStatus: return true
        case .waitingForSystemStart, .active: return false
        }
    }

    var userMessage: String? {
        switch self {
        case .waitingForSystemStart, .active: return nil
        case .stopped: return "屏幕广播已停止；一次性凭据已清理。"
        case .failed: return "屏幕广播扩展已失败；一次性凭据已清理，请重新准备。"
        case .extensionLost: return "屏幕广播扩展状态已失联；一次性凭据已清理，请重新准备。"
        case .expired: return "广播准备已过期；一次性凭据已清理，请重新准备。"
        case .invalidStatus: return "屏幕广播状态文件无法读取；一次性凭据已清理，请重新准备。"
        }
    }

    static func resolve(
        configuration: BroadcastConfiguration,
        snapshot: BroadcastSnapshot?,
        snapshotReadFailed: Bool = false,
        uptime: TimeInterval = ProcessInfo.processInfo.systemUptime,
        now: Date = Date()
    ) -> BroadcastHostRefreshDisposition {
        if let snapshot, snapshot.sessionID == configuration.sessionID {
            switch snapshot.phase {
            case .stopped: return .stopped
            case .failed: return .failed
            case .authorized, .streaming, .paused:
                return snapshot.isLive(for: configuration.sessionID, at: uptime, now: now)
                    ? .active
                    : .extensionLost
            }
        }
        if snapshotReadFailed { return .invalidStatus }
        return configuration.isFresh(at: now) ? .waitingForSystemStart : .expired
    }
}

enum BroadcastBridgeError: LocalizedError {
    case unavailable, expired, credential, credentialCleanup, malformed
    var errorDescription: String? {
        switch self {
        case .unavailable: return "屏幕广播共享容器不可用；需要具有 App Group 与共享钥匙串权限的签名。"
        case .expired: return "广播准备已过期，请重新准备后通过系统按钮开始。"
        case .credential: return "无法读取广播专用凭据，请重新准备屏幕广播。"
        case .credentialCleanup: return "无法清理广播专用凭据；请解锁设备后重试。"
        case .malformed: return "屏幕广播配置无效，已停止。"
        }
    }
}

/// Only non-sensitive configuration/status crosses the App Group filesystem. Never store screen
/// buffers or passwords here. Both processes fail closed if their signed group is unavailable.
final class BroadcastSessionStore {
    private let directory: URL
    static let appGroupInfoKey = "ScreenBridgeAppGroup"

    convenience init(bundle: Bundle = .main) throws {
        guard let group = bundle.object(forInfoDictionaryKey: Self.appGroupInfoKey) as? String,
              let root = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            throw BroadcastBridgeError.unavailable
        }
        try self.init(directory: root.appendingPathComponent("Broadcast", isDirectory: true))
    }

    /// Explicit directory injection for offscreen tests. App/Extension runtime uses the signed
    /// App Group initializer above; an unavailable entitlement never falls back to this path.
    init(directory: URL) throws {
        self.directory = directory
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true,
                                               attributes: [.posixPermissions: 0o700])
    }

    func readConfiguration() throws -> BroadcastConfiguration { try read("configuration.json") }
    func writeConfiguration(_ value: BroadcastConfiguration) throws {
        try write(value, name: "configuration.json")
        try? FileManager.default.removeItem(at: directory.appendingPathComponent("stop.json"))
    }
    func readSnapshot() throws -> BroadcastSnapshot { try read("status.json") }
    func writeSnapshot(_ value: BroadcastSnapshot) throws { try write(value, name: "status.json") }
    func snapshotFileExists() -> Bool {
        FileManager.default.fileExists(atPath: directory.appendingPathComponent("status.json").path)
    }
    func requestStop(sessionID: UUID) throws { try write(sessionID, name: "stop.json") }
    func stopRequested(sessionID: UUID) throws -> Bool {
        do {
            let requested: UUID = try read("stop.json")
            return requested == sessionID
        } catch let error as NSError where error.domain == NSCocoaErrorDomain &&
            [NSFileReadNoSuchFileError, NSFileNoSuchFileError].contains(error.code) {
            return false
        }
    }

    private func read<T: Decodable>(_ name: String) throws -> T {
        let url = directory.appendingPathComponent(name)
        let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
        guard ((attributes[.size] as? NSNumber)?.intValue ?? Int.max) <= 16_384 else {
            throw BroadcastBridgeError.malformed
        }
        return try JSONDecoder().decode(T.self, from: Data(contentsOf: url))
    }

    private func write<T: Encodable>(_ value: T, name: String) throws {
        let url = directory.appendingPathComponent(name)
        try JSONEncoder().encode(value).write(to: url, options: [.atomic, .completeFileProtection])
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}

/// One-time handoff: read and delete before accepting video. Passwords are never put in
/// UserDefaults, App Group files, setupInfo, notifications or logs.
enum BroadcastCredentialStore {
    private static let service = "ScreenBridge.Broadcast.OneTimeCredential"

    private static func base(sessionID: UUID, bundle: Bundle) throws -> [String: Any] {
        guard let group = bundle.object(forInfoDictionaryKey: "ScreenBridgeKeychainAccessGroup") as? String,
              !group.isEmpty, !group.contains("$(") else { throw BroadcastBridgeError.unavailable }
        return [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                kSecAttrAccount as String: sessionID.uuidString, kSecAttrAccessGroup as String: group,
                kSecAttrSynchronizable as String: false]
    }

    static func prepare(_ data: Data, sessionID: UUID, bundle: Bundle = .main) throws {
        guard data.count >= 8 && data.count <= 256 && !data.contains(0) else { throw BroadcastBridgeError.credential }
        var query = try base(sessionID: sessionID, bundle: bundle)
        let deleted = SecItemDelete(query as CFDictionary)
        guard deleted == errSecSuccess || deleted == errSecItemNotFound else { throw BroadcastBridgeError.credentialCleanup }
        query[kSecValueData as String] = data
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        guard SecItemAdd(query as CFDictionary, nil) == errSecSuccess else { throw BroadcastBridgeError.credential }
    }

    static func consume(sessionID: UUID, bundle: Bundle = .main) throws -> Data {
        let query = try base(sessionID: sessionID, bundle: bundle)
        var lookup = query
        lookup[kSecReturnData as String] = true
        lookup[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(lookup as CFDictionary, &result)
        let deleted = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess, deleted == errSecSuccess, let data = result as? Data,
              data.count >= 8 && data.count <= 256 && !data.contains(0) else { throw BroadcastBridgeError.credential }
        return data
    }

    static func remove(sessionID: UUID, bundle: Bundle = .main) throws {
        let query = try base(sessionID: sessionID, bundle: bundle)
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw BroadcastBridgeError.credentialCleanup }
    }
}
