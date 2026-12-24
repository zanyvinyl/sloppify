import Foundation

/// Where things live, and small json persistence.
enum Store {
    static let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    static let support: URL = make(FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0])
    static let caches: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]

    static var music: URL { make(documents.appendingPathComponent("Music")) }

    @discardableResult
    static func make(_ u: URL) -> URL {
        try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
        return u
    }

    static func load<T: Decodable>(_ name: String, _ fallback: T) -> T {
        guard let d = try? Data(contentsOf: support.appendingPathComponent(name)),
              let v = try? JSONDecoder().decode(T.self, from: d) else { return fallback }
        return v
    }

    static func save<T: Encodable>(_ name: String, _ value: T) {
        if let d = try? JSONEncoder().encode(value) {
            try? d.write(to: support.appendingPathComponent(name), options: .atomic)
        }
    }

    /// a file name that is safe to make out of any text
    static func key(_ s: String) -> String {
        var h: UInt64 = 0xcbf29ce484222325
        for b in s.utf8 { h = (h ^ UInt64(b)) &* 0x100000001b3 }
        return String(h, radix: 16)
    }
}

enum Net {
    static func get(_ url: URL, headers: [String: String] = [:], timeout: TimeInterval = 15) async -> (Data, HTTPURLResponse)? {
        var r = URLRequest(url: url, timeoutInterval: timeout)
        for (k, v) in headers { r.setValue(v, forHTTPHeaderField: k) }
        guard let (d, resp) = try? await URLSession.shared.data(for: r), let h = resp as? HTTPURLResponse else { return nil }
        return (d, h)
    }

    static func url(_ base: String, _ query: [String: String]) -> URL {
        var c = URLComponents(string: base)!
        c.queryItems = query.map { URLQueryItem(name: $0.key, value: $0.value) }
        // a plain + would be read as a space by the other side
        c.percentEncodedQuery = c.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return c.url!
    }
}
