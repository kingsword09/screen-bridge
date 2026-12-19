import CoreMedia
import CoreVideo
import Foundation
import ScreenBridgeMobileFFI

@_silgen_name("screenbridge_test_host_starts") private func hostStarts() -> UInt64
@_silgen_name("screenbridge_test_host_stops") private func hostStops() -> UInt64
@_silgen_name("screenbridge_test_host_frames") private func hostFrames() -> UInt64
@_silgen_name("screenbridge_test_host_valid_keyframe") private func validKeyframe() -> Bool

@main
enum BroadcastPipelineTests {
    static func main() throws {
        var checks = 0
        func check(_ condition: @autoclosure () -> Bool, _ message: String) {
            precondition(condition(), message)
            checks += 1
        }
        let session = UUID()
        let config = BroadcastConfiguration(sessionID: session, createdAt: Date(timeIntervalSince1970: 100), port: 47800)
        check(config.isFresh(at: Date(timeIntervalSince1970: 100)), "new configuration")
        check(!config.isFresh(at: Date(timeIntervalSince1970: 99)), "future configuration rejected")
        check(!config.isFresh(at: Date(timeIntervalSince1970: 221)), "expired configuration rejected")
        let status = BroadcastSnapshot(sessionID: session, phase: .streaming, updatedUptime: 10)
        check(status.isLive(for: session, at: 12), "matching fresh extension heartbeat")
        check(!status.isLive(for: UUID(), at: 12), "another session cannot appear active")
        check(!status.isLive(for: session, at: 16), "stale extension heartbeat rejected")
        check(!status.isLive(for: session, at: 9), "pre-reboot heartbeat rejected")
        check(!status.isLive(for: session, at: 12, now: status.updatedAt.addingTimeInterval(6)), "old wall-time cannot match a later boot's uptime")
        let configTime = Date(timeIntervalSince1970: 100)
        let refreshConfig = BroadcastConfiguration(sessionID: session, createdAt: configTime, port: 47800)
        let waiting = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig, snapshot: nil,
            uptime: 10, now: configTime)
        check(waiting == .waitingForSystemStart && !waiting.shouldRemoveCredential && !waiting.shouldClearPrepared,
              "fresh system-start handoff retains its one-time credential")
        var liveSnapshot = BroadcastSnapshot(sessionID: session, phase: .paused, updatedUptime: 10)
        liveSnapshot.updatedAt = configTime
        let active = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig, snapshot: liveSnapshot,
            uptime: 12, now: configTime.addingTimeInterval(2))
        check(active == .active && !active.shouldRemoveCredential, "fresh paused heartbeat remains an active ReplayKit session")
        let stale = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig, snapshot: liveSnapshot,
            uptime: 16, now: configTime.addingTimeInterval(6))
        check(stale == .extensionLost && stale.shouldRemoveCredential && stale.shouldClearPrepared,
              "crashed extension heartbeat clears the unused one-time credential")
        var stoppedSnapshot = liveSnapshot
        stoppedSnapshot.phase = .stopped
        let stoppedDisposition = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig,
            snapshot: stoppedSnapshot, uptime: 11, now: configTime.addingTimeInterval(1))
        check(stoppedDisposition == .stopped && stoppedDisposition.shouldRemoveCredential,
              "terminal stop clears an unconsumed one-time credential")
        var failedSnapshot = liveSnapshot
        failedSnapshot.phase = .failed
        let failedDisposition = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig,
            snapshot: failedSnapshot, uptime: 11, now: configTime.addingTimeInterval(1))
        check(failedDisposition == .failed && failedDisposition.shouldRemoveCredential,
              "extension failure clears an unconsumed one-time credential")
        let otherSessionSnapshot = BroadcastSnapshot(sessionID: UUID(), phase: .failed, updatedUptime: 10)
        let unrelated = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig,
            snapshot: otherSessionSnapshot, uptime: 11, now: configTime.addingTimeInterval(1))
        check(unrelated == .waitingForSystemStart && !unrelated.shouldRemoveCredential,
              "another session's stale status cannot revoke a fresh handoff")
        let unreadableStatus = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig, snapshot: nil,
            snapshotReadFailed: true, uptime: 11, now: configTime.addingTimeInterval(1))
        check(unreadableStatus == .invalidStatus && unreadableStatus.shouldRemoveCredential,
              "unreadable persisted extension status fails closed and removes a pending credential")
        let expired = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig, snapshot: nil,
            uptime: 200, now: configTime.addingTimeInterval(121))
        check(expired == .expired && expired.shouldRemoveCredential && expired.shouldClearPrepared,
              "expired system-start handoff clears its one-time credential")
        var longRunningSnapshot = liveSnapshot
        longRunningSnapshot.updatedAt = configTime.addingTimeInterval(180)
        longRunningSnapshot.updatedUptime = 200
        let longRunning = BroadcastHostRefreshDisposition.resolve(configuration: refreshConfig,
            snapshot: longRunningSnapshot, uptime: 201, now: configTime.addingTimeInterval(181))
        check(longRunning == .active, "active broadcast outlives the two-minute preparation window")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = try BroadcastSessionStore(directory: directory)
        let missingStop = try store.stopRequested(sessionID: session)
        check(!missingStop, "absent stop request is normal")
        try store.requestStop(sessionID: UUID())
        let otherStop = try store.stopRequested(sessionID: session)
        check(!otherStop, "other session stop request does not match")
        try store.requestStop(sessionID: session)
        let matchingStop = try store.stopRequested(sessionID: session)
        check(matchingStop, "matching session stops")
        try Data("malformed".utf8).write(to: directory.appendingPathComponent("stop.json"))
        do { _ = try store.stopRequested(sessionID: session); fatalError("malformed stop ignored") } catch { checks += 1 }
        try store.writeSnapshot(status)
        let persisted = try store.readSnapshot()
        check(persisted.sessionID == session && persisted.phase == .streaming, "status roundtrip")
        let avcc = Data([0, 0, 0, 2, 0x65, 0xaa, 0, 0, 0, 1, 0x41])
        let converted = try H264AccessUnit.annexB(avcc: avcc, lengthBytes: 4, parameterSets: [Data([0x67]), Data([0x68])])
        check(converted == Data([0, 0, 0, 1, 0x67, 0, 0, 0, 1, 0x68, 0, 0, 0, 1, 0x65, 0xaa, 0, 0, 0, 1, 0x41]),
              "parameter sets and complete AVCC access unit converted")
        for (data, length) in [(Data(), 4), (Data([0, 0, 0]), 4), (Data([0, 0, 0, 9, 0x65]), 4),
                               (Data([0, 0, 0, 0]), 4), (Data([1, 0x65]), 3)] {
            do { _ = try H264AccessUnit.annexB(avcc: data, lengthBytes: length); fatalError("invalid AVCC accepted") } catch { checks += 1 }
        }
        let observed = DispatchSemaphore(value: 0)
        let paused = DispatchSemaphore(value: 0)
        let resumed = DispatchSemaphore(value: 0)
        let videoQueue = DispatchQueue(label: "screenbridge.broadcast.fixture.video")
        var observedFrames: UInt64 = 0
        let pipeline = BroadcastVideoPipeline(config: config, secret: Data("test-only-fixture".utf8), videoQueue: videoQueue, onSnapshot: { snapshot in
            if snapshot.encodedFrames > observedFrames {
                observedFrames = snapshot.encodedFrames
                observed.signal()
            }
            if snapshot.phase == .paused { paused.signal() }
            if snapshot.phase == .authorized { resumed.signal() }
        }, onFailure: { message in fatalError("synthetic encoder failed: \(message)") })
        check(hostStarts() == 0, "pipeline initialization must not open a listener")
        var pixel: CVPixelBuffer?
        let attrs = [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary
        check(CVPixelBufferCreate(nil, 320, 240, kCVPixelFormatType_32BGRA, attrs, &pixel) == kCVReturnSuccess, "synthetic buffer")
        CVPixelBufferLockBaseAddress(pixel!, [])
        memset(CVPixelBufferGetBaseAddress(pixel!), 0, CVPixelBufferGetDataSize(pixel!))
        CVPixelBufferUnlockBaseAddress(pixel!, [])
        var format: CMVideoFormatDescription?
        check(CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: pixel!, formatDescriptionOut: &format) == noErr, "synthetic format")
        var sample: CMSampleBuffer?
        var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: 30), presentationTimeStamp: .zero, decodeTimeStamp: .invalid)
        check(CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: pixel!, formatDescription: format!,
            sampleTiming: &timing, sampleBufferOut: &sample) == noErr, "synthetic sample")
        pipeline.append(sample!)
        check(observed.wait(timeout: .now() + 20) == .success, "VideoToolbox output received")
        check(hostStarts() == 1 && hostFrames() > 0, "real encoder invokes host adapter fixture")
        check(validKeyframe(), "Annex-B SPS/PPS/IDR and unknown capture timing forwarded")

        pipeline.setPaused(true)
        check(paused.wait(timeout: .now() + 5) == .success && hostStops() == 1, "pause releases the active host")
        let entered = DispatchSemaphore(value: 0)
        let release = DispatchSemaphore(value: 0)
        videoQueue.async {
            entered.signal()
            release.wait()
        }
        check(entered.wait(timeout: .now() + 5) == .success, "controlled video queue is blocked before resume")
        pipeline.setPaused(false)
        // This append is concurrent with a queued, not-yet-applied resume. Ingress must remain
        // closed until paused=false is committed on the video queue. No timing sleeps are used.
        pipeline.append(sample!)
        release.signal()
        videoQueue.sync {}
        check(resumed.wait(timeout: .now() + 5) == .success, "resume transition is applied")
        check(hostStarts() == 1, "samples arriving before resume commits cannot restart media")
        let framesBeforeResume = hostFrames()
        pipeline.append(sample!)
        check(observed.wait(timeout: .now() + 20) == .success, "first post-resume sample is encoded without a stranded wake")
        check(hostStarts() == 2 && hostFrames() > framesBeforeResume, "resume reopens the host and delivers a new encoded frame")

        // Back-to-back callbacks must still apply the pause and release the previous host, even
        // though its newer resume is already queued before either transition is processed.
        let transitionEntered = DispatchSemaphore(value: 0)
        let transitionRelease = DispatchSemaphore(value: 0)
        videoQueue.async { transitionEntered.signal(); transitionRelease.wait() }
        check(transitionEntered.wait(timeout: .now() + 5) == .success, "controlled queue blocks a pause-resume pair")
        pipeline.setPaused(true)
        pipeline.setPaused(false)
        transitionRelease.signal()
        videoQueue.sync {}
        check(paused.wait(timeout: .now() + 5) == .success && hostStops() == 2, "superseded pause still releases the old host")
        check(resumed.wait(timeout: .now() + 5) == .success && hostStarts() == 2, "queued resume waits for a new sample")
        pipeline.append(sample!)
        check(observed.wait(timeout: .now() + 20) == .success && hostStarts() == 3, "rapid pause-resume rebuilds and encodes normally")

        // A queued resume that is superseded by another pause must not restart media.
        pipeline.setPaused(true)
        check(paused.wait(timeout: .now() + 5) == .success && hostStops() == 3, "final pause releases the resumed host")
        let reentered = DispatchSemaphore(value: 0)
        let rerelease = DispatchSemaphore(value: 0)
        videoQueue.async { reentered.signal(); rerelease.wait() }
        check(reentered.wait(timeout: .now() + 5) == .success, "controlled queue blocks superseded resume")
        pipeline.setPaused(false)
        pipeline.setPaused(true)
        pipeline.append(sample!)
        rerelease.signal()
        videoQueue.sync {}
        check(paused.wait(timeout: .now() + 5) == .success && hostStarts() == 3, "superseded resume cannot accept or encode input")
        check(resumed.wait(timeout: .now()) == .timedOut, "superseded resume cannot publish an authorized phase")

        // A normal ReplayKit finish waits for resource release, but bounds how long its
        // synchronous lifecycle callback can wait on the encoder/network worker.
        pipeline.setPaused(false)
        videoQueue.sync {}
        check(resumed.wait(timeout: .now() + 5) == .success, "final resume is applied before shutdown")
        pipeline.append(sample!)
        check(observed.wait(timeout: .now() + 20) == .success && hostStarts() == 4, "active host is restored for finish shutdown")
        let finishEntered = DispatchSemaphore(value: 0)
        let finishRelease = DispatchSemaphore(value: 0)
        videoQueue.async { finishEntered.signal(); finishRelease.wait() }
        check(finishEntered.wait(timeout: .now() + 5) == .success, "controlled queue blocks extension finish")
        check(!pipeline.stopAndWait(timeoutSeconds: 0), "finish reports incomplete teardown at its bounded deadline")
        finishRelease.signal()
        check(pipeline.stopAndWait(timeoutSeconds: 5) && hostStops() == 4,
              "ReplayKit finish waits for host stop and terminal snapshot")
        pipeline.setPaused(false)
        videoQueue.sync {}
        pipeline.append(sample!)
        videoQueue.sync {}
        check(hostStarts() == 4, "closed pipeline cannot resume or reopen host")
        print("Broadcast pipeline: \(checks) checks passed (synthetic pixels + real VideoToolbox + fixture host; no ReplayKit/device claim)")
    }
}
