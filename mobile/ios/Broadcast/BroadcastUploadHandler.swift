import Foundation
import ReplayKit

/// System-started, video-only host. No capture, encoder or listener exists before ReplayKit
/// calls broadcastStarted. The containing app cannot start recording by writing configuration.
final class BroadcastUploadHandler: RPBroadcastSampleHandler {
    private let lock = NSLock()
    private var pipeline: BroadcastVideoPipeline?
    private var timer: DispatchSourceTimer?
    private var failed = false

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        var startupStore: BroadcastSessionStore?
        var startupSessionID: UUID?
        do {
            let store = try BroadcastSessionStore()
            let config = try store.readConfiguration()
            startupStore = store
            startupSessionID = config.sessionID
            guard config.isFresh() else {
                try BroadcastCredentialStore.remove(sessionID: config.sessionID)
                throw BroadcastBridgeError.expired
            }
            var secret = try BroadcastCredentialStore.consume(sessionID: config.sessionID)
            defer { secret.resetBytes(in: 0..<secret.count) }
            let media = BroadcastVideoPipeline(config: config, secret: secret, onSnapshot: { [weak self] snapshot in
                do { try store.writeSnapshot(snapshot) } catch { self?.terminate("无法更新广播状态，已停止共享。") }
            }, onFailure: { [weak self] message in self?.terminate(message) })
            lock.lock()
            failed = false
            pipeline = media
            lock.unlock()
            try store.writeSnapshot(BroadcastSnapshot(sessionID: config.sessionID, phase: .authorized,
                updatedUptime: ProcessInfo.processInfo.systemUptime))
            let heartbeat = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "screenbridge.broadcast.heartbeat"))
            heartbeat.schedule(deadline: .now() + 1, repeating: 1)
            heartbeat.setEventHandler { [weak self, weak media] in
                guard let self else { return }
                guard let current = try? store.readConfiguration(), current.sessionID == config.sessionID else {
                    self.terminate("广播会话配置已改变，已停止共享。")
                    return
                }
                do {
                    if try store.stopRequested(sessionID: config.sessionID) {
                        self.terminate("用户已停止屏幕广播。", failed: false)
                    } else { media?.heartbeat() }
                } catch { self.terminate("无法读取广播停止状态，已停止共享。") }
            }
            lock.lock()
            if failed {
                lock.unlock()
                heartbeat.setEventHandler {}
                heartbeat.resume()
                heartbeat.cancel()
                return
            }
            timer = heartbeat
            lock.unlock()
            heartbeat.resume()
        } catch {
            if let store = startupStore, let sessionID = startupSessionID {
                try? store.writeSnapshot(BroadcastSnapshot(sessionID: sessionID, phase: .failed,
                    updatedUptime: ProcessInfo.processInfo.systemUptime, message: error.localizedDescription))
            }
            terminate(error.localizedDescription)
        }
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
        guard sampleBufferType == .video, CMSampleBufferIsValid(sampleBuffer),
              CMSampleBufferDataIsReady(sampleBuffer) else { return }
        lock.lock()
        let media = pipeline
        lock.unlock()
        media?.append(sampleBuffer)
        // AudioApp/AudioMic are intentionally ignored; the host advertises no audio support.
    }

    override func broadcastPaused() { currentPipeline()?.setPaused(true) }
    override func broadcastResumed() { currentPipeline()?.setPaused(false) }

    override func broadcastFinished() {
        lock.lock()
        let heartbeat = timer
        timer = nil
        let media = pipeline
        pipeline = nil
        let wasFailed = failed
        lock.unlock()
        heartbeat?.cancel()
        if !wasFailed, let media,
           !media.stopAndWait(timeoutSeconds: 5) {
            // The heartbeat is canceled. The containing app reports extensionLost if no
            // terminal snapshot arrives after this bounded wait.
            return
        }
    }

    private func currentPipeline() -> BroadcastVideoPipeline? {
        lock.lock()
        defer { lock.unlock() }
        return pipeline
    }

    private func terminate(_ message: String, failed: Bool = true) {
        lock.lock()
        guard !self.failed else { lock.unlock(); return }
        self.failed = true
        let media = pipeline
        let heartbeat = timer
        timer = nil
        lock.unlock()
        heartbeat?.cancel()
        let finish: () -> Void = { [weak self] in
            self?.finishBroadcastWithError(NSError(domain: "ScreenBridge.Broadcast", code: failed ? 1 : 0,
                userInfo: [NSLocalizedDescriptionKey: message]))
        }
        if let media { media.stop(message: message, failed: failed, completion: finish) } else { finish() }
    }
}
