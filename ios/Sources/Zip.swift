import Compression
import Foundation

/// Just enough zip reading for .zcfg and .zico (stored and deflated entries).
enum Zip {
    static func entries(_ data: Data) -> [String: Data] {
        let b = [UInt8](data)
        func u16(_ i: Int) -> Int { Int(b[i]) | Int(b[i + 1]) << 8 }
        func u32(_ i: Int) -> Int { u16(i) | u16(i + 2) << 16 }
        guard b.count > 22 else { return [:] }
        var end = b.count - 22
        while end > 0 && !(b[end] == 0x50 && b[end + 1] == 0x4b && b[end + 2] == 5 && b[end + 3] == 6) { end -= 1 }
        guard b[end] == 0x50 && b[end + 1] == 0x4b else { return [:] }
        var out: [String: Data] = [:]
        var at = u32(end + 16)
        for _ in 0..<u16(end + 10) {
            guard at + 46 <= b.count, u32(at) == 0x0201_4b50 else { break }
            let method = u16(at + 10), packed = u32(at + 20), size = u32(at + 24)
            let nameLen = u16(at + 28), local = u32(at + 42)
            let name = String(decoding: b[min(at + 46, b.count)..<min(at + 46 + nameLen, b.count)], as: UTF8.self)
            at += 46 + nameLen + u16(at + 30) + u16(at + 32)
            guard local + 30 <= b.count else { continue }
            let start = local + 30 + u16(local + 26) + u16(local + 28)
            guard start + packed <= b.count, size < 64 << 20 else { continue }
            let body = Array(b[start..<start + packed])
            if method == 0 {
                out[name] = Data(body)
            } else if method == 8, size > 0 {
                var dst = [UInt8](repeating: 0, count: size)
                let n = compression_decode_buffer(&dst, size, body, body.count, nil, COMPRESSION_ZLIB)
                if n == size { out[name] = Data(dst) }
            }
        }
        return out
    }
}
