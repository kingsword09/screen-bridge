import AppKit
import CoreGraphics
import CoreVideo
import Foundation
import ScreenCaptureKit

struct RdpDesktopInfo {
    let width: UInt16
    let height: UInt16
    let displayID: CGDirectDisplayID
    let displayName: String
}

/// Main-display capture dedicated to an authenticated RDP session. The ScreenCaptureKit callback
/// only replaces a single bounded BGRA frame; RDP output consumes the latest complete frame.
final class RdpDesktopCapture {
    static let maxWidth = RdpDesktopFrameStore.maxWidth
    static let maxHeight = RdpDesktopFrameStore.maxHeight
    static let maxFps = 30

    private let lock = NSLock()
    private let frames: RdpDesktopFrameStore
    private let screenRecordingAllowed: () -> Bool
    private var capture: ScreenCapture?
    private var isStarting = false
    private var generation: UInt64 = 0
    private var failed = false

    init(
        screenRecordingAllowed: @escaping () -> Bool = { HostPermissions.screenRecording },
        frames: RdpDesktopFrameStore = RdpDesktopFrameStore()
    ) {
        self.screenRecordingAllowed = screenRecordingAllowed
        self.frames = frames
    }

    func start() throws -> RdpDesktopInfo {
        lock.lock()
        guard capture == nil, !isStarting else {
            lock.unlock()
            throw HostError.capture("RDP desktop capture is already active")
        }
        generation &+= 1
        failed = false
        let startGeneration = generation
        isStarting = true
        lock.unlock()
        defer {
            lock.lock()
            if generation == startGeneration { isStarting = false }
            lock.unlock()
        }
        if let permissionFailure = RdpDesktopCapturePolicy.screenRecordingFailure(isGranted: screenRecordingAllowed()) {
            throw HostError.capture(permissionFailure)
        }

        let displayID = CGMainDisplayID()
        guard let display = try ScreenCapture.shareableDisplays().first(where: { $0.displayID == displayID }) else {
            throw HostError.capture("The macOS main display is not available to ScreenCaptureKit")
        }
        guard let size = RdpDesktopCapturePolicy.boundedSize(
            nativeWidth: Int(CGDisplayPixelsWide(displayID)), nativeHeight: Int(CGDisplayPixelsHigh(displayID))
        ) else {
            throw HostError.capture("The macOS main display has invalid dimensions")
        }
        let width = size.width
        let height = size.height
        guard let wireWidth = UInt16(exactly: width), let wireHeight = UInt16(exactly: height) else {
            throw HostError.capture("The macOS main display exceeds the RDP desktop size limit")
        }

        let stream = ScreenCapture { [weak self] pixelBuffer, _, _ in
            self?.publish(pixelBuffer, generation: startGeneration)
        }
        stream.onCaptureFailure = { [weak self] in
            guard let self else { return }
            self.lock.lock()
            if self.generation == startGeneration { self.failed = true }
            self.lock.unlock()
        }
        do {
            try stream.start(
                display: display,
                width: width,
                height: height,
                fps: Self.maxFps,
                showCursor: true,
                audio: false,
                chroma444: false,
                forceBGRA: true
            )
        } catch {
            stream.stop()
            throw error
        }
        let result = RdpDesktopInfo(
            width: wireWidth,
            height: wireHeight,
            displayID: displayID,
            displayName: "Main display"
        )
        lock.lock()
        guard generation == startGeneration, isStarting else {
            lock.unlock()
            stream.stop()
            throw HostError.capture("RDP desktop capture was stopped while starting")
        }
        capture = stream
        isStarting = false
        lock.unlock()
        return result
    }

    func latestFrame(after sequence: UInt64) -> RdpDesktopFrame? {
        frames.copyLatest(after: sequence)
    }

    var isHealthy: Bool {
        lock.lock(); defer { lock.unlock() }
        return capture != nil && !failed
    }

    func stop() {
        lock.lock()
        generation &+= 1
        isStarting = false
        let stream = capture
        capture = nil
        lock.unlock()
        stream?.stop()
        frames.clear()
    }

    private func publish(_ pixelBuffer: CVPixelBuffer, generation frameGeneration: UInt64) {
        guard CVPixelBufferGetPixelFormatType(pixelBuffer) == kCVPixelFormatType_32BGRA else { return }
        let width = CVPixelBufferGetWidth(pixelBuffer)
        let height = CVPixelBufferGetHeight(pixelBuffer)
        let sourceStride = CVPixelBufferGetBytesPerRow(pixelBuffer)
        guard RdpDesktopFrameStore.packedStride(width: width, height: height, sourceStride: sourceStride) != nil,
              CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly) == kCVReturnSuccess else { return }
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(pixelBuffer) else { return }
        let source = Data(bytes: base, count: sourceStride * height)
        guard source.count >= sourceStride * height else { return }
        lock.lock()
        defer { lock.unlock() }
        guard generation == frameGeneration, isStarting || capture != nil else { return }
        _ = frames.publish(bgra: source, width: width, height: height, sourceStride: sourceStride)
    }
}
