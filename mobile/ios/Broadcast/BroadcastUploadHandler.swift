import ReplayKit

/// Minimal ReplayKit host probe. It drains the system-provided sample buffers and records the
/// lifecycle; encoding, v3 transport and remote input remain separate capabilities by design.
final class BroadcastUploadHandler: RPBroadcastSampleHandler {
    private var videoFrames = 0

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        videoFrames = 0
        NSLog("ScreenBridge ReplayKit probe started")
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
        guard CMSampleBufferIsValid(sampleBuffer) else { return }
        guard sampleBufferType == .video else { return }
        videoFrames += 1
        if videoFrames % 60 == 0 { NSLog("ScreenBridge ReplayKit probe samples: video=\(videoFrames)") }
    }

    override func broadcastFinished() {
        NSLog("ScreenBridge ReplayKit probe stopped: video=\(videoFrames)")
    }
}
