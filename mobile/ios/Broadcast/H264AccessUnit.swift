import Foundation

enum H264AccessUnit {
    static let maxBytes = 8 * 1024 * 1024

    static func annexB(avcc: Data, lengthBytes: Int, parameterSets: [Data] = []) throws -> Data {
        guard [1, 2, 4].contains(lengthBytes), !avcc.isEmpty, avcc.count <= maxBytes,
              parameterSets.count <= 32 else { throw BroadcastBridgeError.malformed }
        var result = Data()
        func append(_ nal: Data) throws {
            guard !nal.isEmpty, nal.count <= maxBytes - 4, result.count <= maxBytes - 4 - nal.count else {
                throw BroadcastBridgeError.malformed
            }
            result.append(contentsOf: [0, 0, 0, 1])
            result.append(nal)
        }
        for parameterSet in parameterSets { try append(parameterSet) }
        var offset = 0
        while offset < avcc.count {
            guard avcc.count - offset >= lengthBytes else { throw BroadcastBridgeError.malformed }
            var size = 0
            for byte in avcc[offset..<(offset + lengthBytes)] { size = size << 8 | Int(byte) }
            offset += lengthBytes
            guard size > 0 && size <= avcc.count - offset else { throw BroadcastBridgeError.malformed }
            try append(avcc.subdata(in: offset..<(offset + size)))
            offset += size
        }
        return result
    }
}
