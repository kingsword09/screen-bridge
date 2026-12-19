import CoreImage
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
import ReplayKit
import ScreenBridgeMobileFFI
import VideoToolbox

/// Extension-owned media/transport: the containing app may be suspended. The only retained
/// sample is the latest pending frame, with at most one frame in VideoToolbox. Drop before
/// encoding, never by removing encoded P frames from their reference chain.
final class BroadcastVideoPipeline {
    private let queue: DispatchQueue
    private let lock = NSLock()
    private var pending: (CMSampleBuffer, UInt64)?
    private var wakeScheduled = false
    private var accepting = true
    private var stopRequested = false
    private var lifecycleRevision: UInt64 = 0
    private var inFlight = false
    private var paused = false
    private var closed = false
    private var generation: UInt64 = 0
    private var encoder: VTCompressionSession?
    private var pool: CVPixelBufferPool?
    private var host: UInt64 = 0
    private var secret: Data
    private let config: BroadcastConfiguration
    private let context = CIContext(options: [.cacheIntermediates: false])
    private let onSnapshot: (BroadcastSnapshot) -> Void
    private let onFailure: (String) -> Void
    private var snapshot: BroadcastSnapshot
    private var lastSubmittedUs: UInt64 = 0
    private var firstFrame = true
    private var inFlightStartedUptime: TimeInterval?

    private final class FrameTicket {
        weak var owner: BroadcastVideoPipeline?
        let generation: UInt64
        init(owner: BroadcastVideoPipeline, generation: UInt64) {
            self.owner = owner
            self.generation = generation
        }
    }

    init(config: BroadcastConfiguration, secret: Data,
         videoQueue: DispatchQueue = DispatchQueue(label: "screenbridge.broadcast.video"),
         onSnapshot: @escaping (BroadcastSnapshot) -> Void, onFailure: @escaping (String) -> Void) {
        queue = videoQueue
        self.config = config
        self.secret = secret
        self.onSnapshot = onSnapshot
        self.onFailure = onFailure
        snapshot = BroadcastSnapshot(sessionID: config.sessionID, phase: .authorized,
                                     updatedUptime: ProcessInfo.processInfo.systemUptime)
    }

    func append(_ sample: CMSampleBuffer) {
        let ingressUs = screenbridge_mobile_host_now_us()
        lock.lock()
        guard accepting else { lock.unlock(); return }
        pending = (sample, ingressUs)
        let schedule = !wakeScheduled
        wakeScheduled = true
        lock.unlock()
        if schedule { queue.async { self.drain() } }
    }

    func heartbeat() {
        queue.async {
            guard !self.closed else { return }
            if self.inFlight, let started = self.inFlightStartedUptime,
               ProcessInfo.processInfo.systemUptime - started > 10 {
                self.fail("视频编码器长时间未返回结果，已停止共享。")
                return
            }
            self.snapshot.updatedUptime = ProcessInfo.processInfo.systemUptime
            self.snapshot.updatedAt = Date()
            self.snapshot.viewerConnected = self.host != 0 && screenbridge_mobile_host_has_viewer(self.host)
            self.onSnapshot(self.snapshot)
        }
    }

    func setPaused(_ value: Bool) {
        lock.lock()
        // Close ingress immediately for both transitions. A resume must first reach the video
        // queue and clear paused before append can schedule a drain. Otherwise a concurrent
        // append can run its wake while still paused and strand wakeScheduled forever.
        accepting = false
        pending = nil
        wakeScheduled = false
        lifecycleRevision &+= 1
        let revision = lifecycleRevision
        // Enqueue while holding the ingress lock so concurrent lifecycle calls keep this order.
        queue.async {
            guard !self.closed else { return }
            self.lock.lock()
            let stopped = self.stopRequested
            let current = self.lifecycleRevision == revision
            self.lock.unlock()
            // Even a pause immediately followed by resume must release the old media session.
            // Only superseded resumes are skipped; stop supersedes every transition.
            guard !stopped, value || current else { return }
            self.paused = value
            if value { self.releaseMedia() }
            self.lock.lock()
            // An older resume must not reopen ingress after a newer pause or stop request.
            if self.lifecycleRevision == revision && !self.stopRequested {
                self.accepting = !value
            }
            self.lock.unlock()
            self.snapshot.phase = value ? .paused : .authorized
            self.snapshot.viewerConnected = false
            self.snapshot.updatedUptime = ProcessInfo.processInfo.systemUptime
            self.snapshot.updatedAt = Date()
            self.onSnapshot(self.snapshot)
        }
        lock.unlock()
    }

    func stop(message: String? = nil, failed: Bool = false, completion: (() -> Void)? = nil) {
        lock.lock()
        stopRequested = true
        lifecycleRevision &+= 1
        accepting = false
        pending = nil
        wakeScheduled = false
        lock.unlock()
        queue.async {
            guard !self.closed else { completion?(); return }
            self.closed = true
            self.releaseMedia()
            self.secret.resetBytes(in: 0..<self.secret.count)
            self.secret.removeAll(keepingCapacity: false)
            self.snapshot.phase = failed ? .failed : .stopped
            self.snapshot.message = message
            self.snapshot.viewerConnected = false
            self.snapshot.updatedUptime = ProcessInfo.processInfo.systemUptime
            self.snapshot.updatedAt = Date()
            self.onSnapshot(self.snapshot)
            completion?()
        }
    }

    /// ReplayKit's finish callback is synchronous. Wait briefly for host shutdown and the
    /// terminal snapshot so the extension does not return while its listener still runs.
    /// Call only from outside `queue`; a timeout remains an explicit incomplete shutdown.
    @discardableResult
    func stopAndWait(timeoutSeconds: Int = 5) -> Bool {
        let completed = DispatchSemaphore(value: 0)
        stop { completed.signal() }
        let boundedTimeout = min(max(timeoutSeconds, 0), 10)
        return completed.wait(timeout: .now() + .seconds(boundedTimeout)) == .success
    }

    private func drain() {
        guard !closed, !paused else {
            lock.lock()
            pending = nil
            wakeScheduled = false
            lock.unlock()
            return
        }
        // An in-flight callback owns the next wake; keep its latest pending sample intact.
        guard !inFlight else { return }
        lock.lock()
        let next = pending
        pending = nil
        wakeScheduled = false
        lock.unlock()
        guard let (sample, ingressUs) = next, CMSampleBufferIsValid(sample),
              let source = CMSampleBufferGetImageBuffer(sample) else { return }
        // ExpectedFrameRate is a rate-control hint, so explicitly pace raw inputs as well.
        if lastSubmittedUs > 0 && ingressUs >= lastSubmittedUs && ingressUs - lastSubmittedUs < 33_334 { return }
        do {
            var image = CIImage(cvPixelBuffer: source)
            if let orientation = CMGetAttachment(sample, key: RPVideoSampleOrientationKey as CFString,
                                                  attachmentModeOut: nil) as? NSNumber,
               let value = CGImagePropertyOrientation(rawValue: orientation.uint32Value) { image = image.oriented(value) }
            if encoder == nil { try createMedia(for: image.extent) }
            guard let encoder, let pool else { throw BroadcastBridgeError.malformed }
            var target: CVPixelBuffer?
            // The pool cap bounds images retained by the asynchronous encoder.
            let allocation = [kCVPixelBufferPoolAllocationThresholdKey: 3] as CFDictionary
            guard CVPixelBufferPoolCreatePixelBufferWithAuxAttributes(nil, pool, allocation, &target) == kCVReturnSuccess,
                  let target else { return }
            let bounds = CGRect(x: 0, y: 0, width: snapshot.width, height: snapshot.height)
            let scale = min(bounds.width / image.extent.width, bounds.height / image.extent.height)
            image = image.transformed(by: CGAffineTransform(translationX: -image.extent.minX, y: -image.extent.minY))
                .transformed(by: CGAffineTransform(scaleX: scale, y: scale))
            image = image.transformed(by: CGAffineTransform(translationX: (bounds.width - image.extent.width) / 2,
                                                           y: (bounds.height - image.extent.height) / 2))
            let composited = image.composited(over: CIImage(color: .black).cropped(to: bounds))
            context.render(composited, to: target, bounds: bounds, colorSpace: CGColorSpaceCreateDeviceRGB())
            let forceKey = firstFrame || screenbridge_mobile_host_take_keyframe_request(host)
            let properties = forceKey ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
            let ticket = Unmanaged.passRetained(FrameTicket(owner: self, generation: generation)).toOpaque()
            inFlight = true
            inFlightStartedUptime = ProcessInfo.processInfo.systemUptime
            lastSubmittedUs = ingressUs
            firstFrame = false
            // Encoder ordering uses our ingress clock. ReplayKit's sample PTS has no published
            // host-clock origin contract, so it is never relabelled as a capture timestamp.
            let status = VTCompressionSessionEncodeFrame(encoder, imageBuffer: target,
                presentationTimeStamp: CMTime(value: Int64(clamping: ingressUs), timescale: 1_000_000),
                duration: CMTime(value: 1, timescale: 30), frameProperties: properties,
                sourceFrameRefcon: ticket, infoFlagsOut: nil)
            if status != noErr {
                Unmanaged<FrameTicket>.fromOpaque(ticket).release()
                inFlight = false
                inFlightStartedUptime = nil
                throw NSError(domain: "ScreenBridge.VideoToolbox", code: Int(status),
                              userInfo: [NSLocalizedDescriptionKey: "视频编码失败（\(status)）。"])
            }
        } catch { fail(error.localizedDescription) }
    }

    private func createMedia(for extent: CGRect) throws {
        guard extent.width.isFinite, extent.height.isFinite, extent.width > 0, extent.height > 0 else {
            throw BroadcastBridgeError.malformed
        }
        let scale = min(1, 1280 / max(extent.width, extent.height), 720 / min(extent.width, extent.height))
        let width = max(320, Int(extent.width * scale) & ~1)
        let height = max(240, Int(extent.height * scale) & ~1)
        snapshot.width = width
        snapshot.height = height
        let attributes: [CFString: Any] = [kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey: width, kCVPixelBufferHeightKey: height, kCVPixelBufferIOSurfacePropertiesKey: [:]]
        guard CVPixelBufferPoolCreate(nil, nil, attributes as CFDictionary, &pool) == kCVReturnSuccess else {
            throw BroadcastBridgeError.malformed
        }
        let callback: VTCompressionOutputCallback = { _, source, status, _, sample in
            guard let source else { return }
            let ticket = Unmanaged<FrameTicket>.fromOpaque(source).takeRetainedValue()
            guard let owner = ticket.owner else { return }
            owner.queue.async { owner.output(sample, status: status, generation: ticket.generation) }
        }
        let created = VTCompressionSessionCreate(allocator: nil, width: Int32(width), height: Int32(height),
            codecType: kCMVideoCodecType_H264, encoderSpecification: nil, imageBufferAttributes: nil,
            compressedDataAllocator: nil, outputCallback: callback, refcon: nil, compressionSessionOut: &encoder)
        guard created == noErr, let encoder else { throw BroadcastBridgeError.malformed }
        for (key, value) in [(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue as CFTypeRef),
                             (kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse as CFTypeRef),
                             (kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_Baseline_AutoLevel as CFTypeRef),
                             (kVTCompressionPropertyKey_AverageBitRate, NSNumber(value: 4_000_000) as CFTypeRef),
                             (kVTCompressionPropertyKey_ExpectedFrameRate, NSNumber(value: 30) as CFTypeRef),
                             (kVTCompressionPropertyKey_MaxKeyFrameInterval, NSNumber(value: 30) as CFTypeRef)] {
            guard VTSessionSetProperty(encoder, key: key, value: value) == noErr else { throw BroadcastBridgeError.malformed }
        }
        guard VTCompressionSessionPrepareToEncodeFrames(encoder) == noErr else { throw BroadcastBridgeError.malformed }
        var cPassword = Array(secret) + [0]
        defer { _ = cPassword.withUnsafeMutableBytes { $0.initializeMemory(as: UInt8.self, repeating: 0) } }
        var error: UnsafeMutablePointer<CChar>?
        host = cPassword.withUnsafeBytes { bytes in
            screenbridge_mobile_host_start(bytes.baseAddress?.assumingMemoryBound(to: CChar.self), config.port,
                UInt16(width), UInt16(height), 30, 4_000, &error)
        }
        if let error { defer { screenbridge_free_string(error) }; throw NSError(
            domain: "ScreenBridge.Host", code: 1, userInfo: [NSLocalizedDescriptionKey: String(cString: error)]) }
        guard host != 0 else { throw BroadcastBridgeError.malformed }
        firstFrame = true
        lastSubmittedUs = 0
    }

    private func output(_ sample: CMSampleBuffer?, status: OSStatus, generation: UInt64) {
        guard generation == self.generation, !closed, !paused else { return }
        inFlight = false
        inFlightStartedUptime = nil
        guard status == noErr else { fail("VideoToolbox 视频输出失败（\(status)）。"); return }
        if let sample {
            do {
                let (data, keyframe) = try Self.annexB(sample)
                snapshot.encodedFrames += 1
                // 0 is explicitly unknown: do not invent a capture or end-to-end timestamp.
                let accepted = data.withUnsafeBytes { bytes in
                    screenbridge_mobile_host_push_frame(host, bytes.baseAddress?.assumingMemoryBound(to: UInt8.self),
                                                        bytes.count, keyframe, 0)
                }
                if accepted { snapshot.acceptedFrames += 1 }
                snapshot.phase = .streaming
            } catch { fail(error.localizedDescription); return }
        }
        heartbeat()
        drain()
    }

    private func releaseMedia() {
        generation &+= 1
        if host != 0 { screenbridge_mobile_host_stop(host); host = 0 }
        if let encoder {
            VTCompressionSessionCompleteFrames(encoder, untilPresentationTimeStamp: .invalid)
            VTCompressionSessionInvalidate(encoder)
        }
        encoder = nil
        pool = nil
        inFlight = false
        inFlightStartedUptime = nil
        lastSubmittedUs = 0
    }

    private func fail(_ message: String) {
        stop(message: message, failed: true)
        onFailure(message)
    }

    /// VideoToolbox emits AVCC length-prefixed access units. Validate every length before
    /// converting, and include parameter sets with IDR frames for late viewer connections.
    static func annexB(_ sample: CMSampleBuffer) throws -> (Data, Bool) {
        guard CMSampleBufferDataIsReady(sample), let block = CMSampleBufferGetDataBuffer(sample),
              let format = CMSampleBufferGetFormatDescription(sample) else { throw BroadcastBridgeError.malformed }
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]]
        let keyframe = !(attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool ?? false)
        var lengthBytes: Int32 = 0
        var setCount = 0
        guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: 0,
            parameterSetPointerOut: nil, parameterSetSizeOut: nil, parameterSetCountOut: &setCount,
            nalUnitHeaderLengthOut: &lengthBytes) == noErr, [1, 2, 4].contains(lengthBytes),
            setCount > 0 && setCount <= 32 else {
            throw BroadcastBridgeError.malformed
        }
        var parameterSets: [Data] = []
        if keyframe {
            for index in 0..<setCount {
                var pointer: UnsafePointer<UInt8>?
                var count = 0
                guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: index,
                    parameterSetPointerOut: &pointer, parameterSetSizeOut: &count, parameterSetCountOut: nil,
                    nalUnitHeaderLengthOut: nil) == noErr, let pointer, count > 0, count < 65_536 else {
                    throw BroadcastBridgeError.malformed
                }
                parameterSets.append(Data(bytes: pointer, count: count))
            }
        }
        let count = CMBlockBufferGetDataLength(block)
        guard count > 0 && count <= 8 * 1024 * 1024 else { throw BroadcastBridgeError.malformed }
        var source = Data(count: count)
        let copied = source.withUnsafeMutableBytes { bytes in
            CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: count, destination: bytes.baseAddress!)
        }
        guard copied == noErr else { throw BroadcastBridgeError.malformed }
        return (try H264AccessUnit.annexB(avcc: source, lengthBytes: Int(lengthBytes), parameterSets: parameterSets), keyframe)
    }
}
