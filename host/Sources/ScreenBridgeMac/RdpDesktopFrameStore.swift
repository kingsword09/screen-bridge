import Foundation

struct RdpDesktopFrame {
    let sequence: UInt64
    let width: Int
    let height: Int
    let strideBytes: Int
    let bgra: Data
}

/// Stores a single packed BGRA frame. Replacing the slot drops stale frames instead of
/// accumulating work when an RDP client cannot consume updates at capture rate.
final class RdpDesktopFrameStore {
    static let maxWidth = 3840
    static let maxHeight = 2160
    static let maxBytes = 3840 * 2160 * 4

    private let lock = NSLock()
    private var sequence: UInt64 = 0
    private var latest: RdpDesktopFrame?

    @discardableResult
    func publish(bgra source: Data, width: Int, height: Int, sourceStride: Int) -> Bool {
        guard let packedStride = Self.packedStride(width: width, height: height, sourceStride: sourceStride),
              source.count >= sourceStride * height else { return false }

        var packed = Data(count: packedStride * height)
        source.withUnsafeBytes { sourceBytes in
            packed.withUnsafeMutableBytes { targetBytes in
                guard let sourceBase = sourceBytes.baseAddress, let targetBase = targetBytes.baseAddress else { return }
                let rowBytes = packedStride
                for row in 0..<height {
                    targetBase.advanced(by: row * rowBytes)
                        .copyMemory(from: sourceBase.advanced(by: row * sourceStride), byteCount: rowBytes)
                }
            }
        }

        lock.lock()
        sequence &+= 1
        latest = RdpDesktopFrame(
            sequence: sequence,
            width: width,
            height: height,
            strideBytes: packedStride,
            bgra: packed
        )
        lock.unlock()
        return true
    }

    func copyLatest(after previousSequence: UInt64) -> RdpDesktopFrame? {
        lock.lock()
        defer { lock.unlock() }
        guard let latest, latest.sequence > previousSequence else { return nil }
        return latest
    }

    func clear() {
        lock.lock()
        latest = nil
        lock.unlock()
    }

    static func packedStride(width: Int, height: Int, sourceStride: Int) -> Int? {
        guard width > 0, height > 0,
              width <= maxWidth, height <= maxHeight,
              sourceStride > 0 else { return nil }
        let (rowBytes, rowOverflow) = width.multipliedReportingOverflow(by: 4)
        let (totalBytes, totalOverflow) = rowBytes.multipliedReportingOverflow(by: height)
        let (sourceBytes, sourceOverflow) = sourceStride.multipliedReportingOverflow(by: height)
        guard !rowOverflow, !totalOverflow, !sourceOverflow,
              sourceStride >= rowBytes,
              sourceStride <= rowBytes + 4096,
              sourceBytes <= maxBytes + (4096 * maxHeight),
              totalBytes <= maxBytes else { return nil }
        return rowBytes
    }
}
