import ReplayKit

/// Minimal ReplayKit host probe. It drains the system-provided sample buffers and records the
/// lifecycle; encoding, v3 transport and remote input remain separate capabilities by design.
final class BroadcastUploadHandler: RPBroadcastSampleHandler {
    private var videoFrames = 0
    private var audioFrames = 0

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        videoFrames = 0
        audioFrames = 0
        writeStatus("authorized")
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
        guard CMSampleBufferIsValid(sampleBuffer) else { return }
        switch sampleBufferType {
        case .video:
            videoFrames += 1
        case .audioApp, .audioMic:
            audioFrames += 1
        @unknown default:
            break
        }
        if (videoFrames + audioFrames) % 60 == 0 {
            writeStatus("streaming")
        }
    }

    override func broadcastFinished() {
        writeStatus("stopped")
    }

    private func writeStatus(_ state: String) {
        let defaults = UserDefaults(suiteName: "group.io.github.kingsword09.screenbridge")
        defaults?.set(state, forKey: "mobileHostState")
        defaults?.set(videoFrames, forKey: "mobileHostVideoFrames")
        defaults?.set(audioFrames, forKey: "mobileHostAudioFrames")
    }
}
