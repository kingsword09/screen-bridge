import Foundation

@main
struct RdpDesktopFrameStoreTests {
    static func main() {
        testPaddedRowsArePacked()
        testOnlyNewestFrameIsAvailable()
        testInvalidDimensionsStrideAndBufferAreRejected()
        testCapturePermissionAndDesktopSizePolicy()
        testRdpKeyboardMouseMappingAndReleaseState()
        print("RDP desktop capture and input policy: 5 checks passed")
    }

    private static func testPaddedRowsArePacked() {
        let store = RdpDesktopFrameStore()
        let source = Data([1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16, 88, 88])
        precondition(store.publish(bgra: source, width: 2, height: 2, sourceStride: 10))
        let frame = store.copyLatest(after: 0)!
        precondition(frame.strideBytes == 8)
        precondition(Array(frame.bgra) == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16])
    }

    private static func testOnlyNewestFrameIsAvailable() {
        let store = RdpDesktopFrameStore()
        precondition(store.publish(bgra: Data(repeating: 1, count: 4), width: 1, height: 1, sourceStride: 4))
        let first = store.copyLatest(after: 0)!
        precondition(store.publish(bgra: Data(repeating: 2, count: 4), width: 1, height: 1, sourceStride: 4))
        let latest = store.copyLatest(after: first.sequence)!
        precondition(latest.sequence == first.sequence + 1)
        precondition(Array(latest.bgra) == [2, 2, 2, 2])
        precondition(store.copyLatest(after: latest.sequence) == nil)
        store.clear()
        precondition(store.copyLatest(after: 0) == nil)
    }

    private static func testInvalidDimensionsStrideAndBufferAreRejected() {
        let store = RdpDesktopFrameStore()
        precondition(!store.publish(bgra: Data([1, 2, 3, 4]), width: 0, height: 1, sourceStride: 4))
        precondition(!store.publish(bgra: Data([1, 2, 3, 4]), width: 1, height: 1, sourceStride: 3))
        precondition(!store.publish(bgra: Data([1, 2, 3]), width: 1, height: 1, sourceStride: 4))
        precondition(RdpDesktopFrameStore.packedStride(width: 3841, height: 1, sourceStride: 3841 * 4) == nil)
        precondition(RdpDesktopFrameStore.packedStride(width: 3840, height: 2161, sourceStride: 3840 * 4) == nil)
        precondition(store.copyLatest(after: 0) == nil)
    }

    private static func testCapturePermissionAndDesktopSizePolicy() {
        precondition(RdpDesktopCapturePolicy.screenRecordingFailure(isGranted: true) == nil)
        precondition(RdpDesktopCapturePolicy.screenRecordingFailure(isGranted: false)?.contains("Screen Recording") == true)
        let fourK = RdpDesktopCapturePolicy.boundedSize(nativeWidth: 3840, nativeHeight: 2160)!
        precondition(fourK.width == 3840 && fourK.height == 2160)
        let scaled = RdpDesktopCapturePolicy.boundedSize(nativeWidth: 5120, nativeHeight: 2880)!
        precondition(scaled.width == 3840 && scaled.height == 2160)
        precondition(RdpDesktopCapturePolicy.boundedSize(nativeWidth: 0, nativeHeight: 1080) == nil)
    }

    private static func testRdpKeyboardMouseMappingAndReleaseState() {
        precondition(RdpDesktopInputState.scancode(code: 0x1D, extended: false, extended1: false) == 0x001D)
        precondition(RdpDesktopInputState.scancode(code: 0x1D, extended: true, extended1: false) == 0xE01D)
        precondition(RdpDesktopInputState.scancode(code: 0x1D, extended: false, extended1: true) == 0xE11D)
        precondition(RdpDesktopInputState.scancode(code: 0x1D, extended: true, extended1: true) == nil)
        precondition(RdpDesktopInputState.normalizedCoordinate(0, dimension: 1920) == 0)
        precondition(RdpDesktopInputState.normalizedCoordinate(1919, dimension: 1920) == UInt16.max)
        precondition(RdpDesktopInputState.normalizedCoordinate(5000, dimension: 1920) == UInt16.max)

        var state = RdpDesktopInputState()
        if case .down(scancode: 0xE01D, isRepeat: false) = state.key(code: 0x1D, extended: true, extended1: false, down: true) {}
        else { preconditionFailure("extended key press was not mapped") }
        if case .down(scancode: 0xE01D, isRepeat: true) = state.key(code: 0x1D, extended: true, extended1: false, down: true) {}
        else { preconditionFailure("duplicate press was not recognized as a repeat") }
        precondition(state.key(code: 0x1D, extended: true, extended1: false, down: false) != nil)
        precondition(state.key(code: 0x1D, extended: true, extended1: false, down: false) == nil)
        precondition(state.button(2, down: true) == true)
        precondition(state.button(2, down: true) == nil)
        precondition(state.button(2, down: false) == false)
        precondition(state.button(5, down: true) == nil)
        precondition(state.unicode(0x4E2D, down: true) == true)
        precondition(state.takePressedUnicode() == [0x4E2D])
        state.clear()
        precondition(state.pressedKeys.isEmpty && state.pressedButtons.isEmpty && state.pressedUnicode.isEmpty)
    }
}
