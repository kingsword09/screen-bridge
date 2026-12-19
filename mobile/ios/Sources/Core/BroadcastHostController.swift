import Foundation
import Combine

@MainActor
final class BroadcastHostController: ObservableObject {
    @Published private(set) var snapshot: BroadcastSnapshot?
    @Published private(set) var message: String?
    @Published private(set) var prepared = false
    private var configuration: BroadcastConfiguration?

    var isActive: Bool {
        guard let configuration, let snapshot else { return false }
        return snapshot.isLive(for: configuration.sessionID)
    }

    var stateLabel: String {
        guard let snapshot else { return prepared ? "等待系统确认" : "未开始" }
        if !isActive && [.authorized, .streaming, .paused].contains(snapshot.phase) { return "扩展状态已失联" }
        switch snapshot.phase {
        case .authorized: return "已授权，等待视频样本"
        case .streaming: return snapshot.viewerConnected ? "共享中，观看端已连接" : "共享中，等待观看端"
        case .paused: return "已暂停"
        case .stopped: return "已停止"
        case .failed: return "启动失败"
        }
    }

    func prepare(password: String) {
        guard !isActive else { return }
        do {
            let store = try BroadcastSessionStore()
            if let previous = try? store.readConfiguration() {
                try BroadcastCredentialStore.remove(sessionID: previous.sessionID)
            }
            let config = BroadcastConfiguration(sessionID: UUID(), createdAt: Date(), port: 47800)
            var bytes = Data(password.utf8)
            defer { bytes.resetBytes(in: 0..<bytes.count) }
            try BroadcastCredentialStore.prepare(bytes, sessionID: config.sessionID)
            do { try store.writeConfiguration(config) } catch {
                try BroadcastCredentialStore.remove(sessionID: config.sessionID)
                throw error
            }
            configuration = config
            snapshot = nil
            prepared = true
            message = "准备有效期为两分钟。通过下方系统按钮选择 ScreenBridge 并开始广播；同一局域网观看端使用本次密码连接手机 IP 的 47800 端口。"
        } catch {
            prepared = false
            message = error.localizedDescription
        }
    }

    func refresh() {
        do {
            let store = try BroadcastSessionStore()
            if configuration == nil { configuration = try? store.readConfiguration() }
            guard let config = configuration else { return }
            var storedSnapshot: BroadcastSnapshot?
            var snapshotReadFailed = false
            do {
                storedSnapshot = try store.readSnapshot()
            } catch {
                snapshotReadFailed = store.snapshotFileExists()
            }
            if let next = storedSnapshot, next.sessionID == config.sessionID {
                snapshot = next
            }
            let disposition = BroadcastHostRefreshDisposition.resolve(
                configuration: config,
                snapshot: storedSnapshot,
                snapshotReadFailed: snapshotReadFailed,
                uptime: ProcessInfo.processInfo.systemUptime,
                now: Date()
            )
            if disposition.shouldRemoveCredential {
                try BroadcastCredentialStore.remove(sessionID: config.sessionID)
            }
            if disposition.shouldClearPrepared {
                prepared = false
                if let detail = disposition.userMessage {
                    if disposition == .stopped || disposition == .failed,
                       let extensionDetail = storedSnapshot?.message {
                        message = extensionDetail
                    } else {
                        message = detail
                    }
                }
            } else if let next = storedSnapshot, next.sessionID == config.sessionID,
                      let detail = next.message {
                message = detail
            }
        } catch {
            prepared = false
            message = error.localizedDescription
        }
    }

    func stop() {
        guard let config = configuration else { return }
        do {
            try BroadcastSessionStore().requestStop(sessionID: config.sessionID)
            try BroadcastCredentialStore.remove(sessionID: config.sessionID)
            prepared = false
            message = "已请求停止。也可随时通过系统录屏指示结束广播。"
        } catch { message = error.localizedDescription }
    }
}
