import Foundation

enum RdpDesktopCapturePolicy {
    static func screenRecordingFailure(isGranted: Bool) -> String? {
        isGranted ? nil : "Screen Recording permission is required for RDP hosting"
    }

    static func boundedSize(nativeWidth: Int, nativeHeight: Int) -> (width: Int, height: Int)? {
        guard nativeWidth > 0, nativeHeight > 0 else { return nil }
        let scale = min(
            1.0,
            Double(RdpDesktopFrameStore.maxWidth) / Double(nativeWidth),
            Double(RdpDesktopFrameStore.maxHeight) / Double(nativeHeight)
        )
        let width = max(1, Int((Double(nativeWidth) * scale).rounded(.down)))
        let height = max(1, Int((Double(nativeHeight) * scale).rounded(.down)))
        guard width <= RdpDesktopFrameStore.maxWidth, height <= RdpDesktopFrameStore.maxHeight else { return nil }
        return (width, height)
    }
}
