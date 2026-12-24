import AVFoundation
import Foundation

/// Moving album covers from artwork.m8tec.top, saved as plain files (the lock screen needs a local video).
actor AnimatedCover {
    static let shared = AnimatedCover()

    struct Files {
        var square: URL?
        var tall: URL?
    }

    private var working: [String: Task<Files, Never>] = [:]

    func files(artist: String, album: String, title: String) async -> Files {
        let artist = artist.components(separatedBy: ", ")[0]
        if artist.isEmpty || album.isEmpty { return Files() }
        let key = Store.key(artist.lowercased() + "|" + album.lowercased())
        if let t = working[key] { return await t.value }
        let task = Task { await Self.fetch(key: key, artist: artist, album: album, title: title) }
        working[key] = task
        let out = await task.value
        working[key] = nil
        return out
    }

    private static func fetch(key: String, artist: String, album: String, title: String) async -> Files {
        let dir = Store.make(Store.caches.appendingPathComponent("animcovers"))
        let square = dir.appendingPathComponent(key + ".mp4"), tall = dir.appendingPathComponent(key + "-tall.mp4")
        let miss = dir.appendingPathComponent(key + ".miss")
        let fm = FileManager.default
        func have() -> Files {
            Files(square: fm.fileExists(atPath: square.path) ? square : nil, tall: fm.fileExists(atPath: tall.path) ? tall : nil)
        }
        let cached = have()
        if cached.square != nil || cached.tall != nil { return cached }
        if let at = (try? fm.attributesOfItem(atPath: miss.path))?[.modificationDate] as? Date, Date().timeIntervalSince(at) < 3 * 86400 { return cached }
        let url = Net.url("https://artwork.m8tec.top/api/v1/artwork/search", ["artist": artist, "album": album, "title": title])
        guard let (d, r) = await Net.get(url, headers: ["User-Agent": "sloppify"], timeout: 20) else { return cached }
        let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
        let s = (v?["url"] as? String).flatMap(URL.init(string:)), t = (v?["url_tall"] as? String).flatMap(URL.init(string:))
        if r.statusCode == 404 || (r.statusCode == 200 && s?.scheme == nil && t?.scheme == nil) {
            try? Data().write(to: miss)
            return cached
        }
        if let s, s.scheme != nil { await download(s, to: square) }
        if let t, t.scheme != nil { await download(t, to: tall) }
        return have()
    }

    private static func text(_ u: URL) async -> String? {
        guard let (d, r) = await Net.get(u, headers: ["User-Agent": "sloppify"]), r.statusCode == 200 else { return nil }
        return String(data: d, encoding: .utf8)
    }

    /// Saves an HLS stream as one file: its init segment and media segments, in order.
    private static func download(_ master: URL, to dest: URL) async {
        guard var list = await text(master) else { return }
        var base = master
        // master playlist: take the smallest stream at least 1000 px wide, else the biggest
        let lines = list.components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }
        var variants: [(Int, URL)] = []
        for (i, l) in lines.enumerated() where l.hasPrefix("#EXT-X-STREAM-INF") {
            let width = l.components(separatedBy: "RESOLUTION=").dropFirst().first?.split(separator: "x").first.flatMap { Int($0) } ?? 0
            if let next = lines[(i + 1)...].first(where: { !$0.isEmpty && !$0.hasPrefix("#") }), let u = URL(string: next, relativeTo: master) {
                variants.append((width, u.absoluteURL))
            }
        }
        if !variants.isEmpty {
            let wide = variants.filter { $0.0 >= 1000 }.min { $0.0 < $1.0 }
            base = (wide ?? variants.max { $0.0 < $1.0 }!).1
            guard let media = await text(base) else { return }
            list = media
        }
        // encrypted streams cannot be saved
        if list.contains("#EXT-X-KEY") && !list.contains("METHOD=NONE") { return }
        var parts: [URL] = []
        for l in list.components(separatedBy: .newlines).map({ $0.trimmingCharacters(in: .whitespaces) }) {
            var name: String?
            if l.hasPrefix("#EXT-X-MAP:") {
                name = l.components(separatedBy: "URI=\"").dropFirst().first?.components(separatedBy: "\"").first
            } else if !l.isEmpty && !l.hasPrefix("#") {
                name = l
            }
            // byte-range playlists name the same file over and over: it only needs downloading once
            if let name, let u = URL(string: name, relativeTo: base)?.absoluteURL, !parts.contains(u) { parts.append(u) }
        }
        var data = Data()
        for u in parts {
            guard let (d, r) = await Net.get(u, headers: ["User-Agent": "sloppify"], timeout: 60), r.statusCode == 200, data.count + d.count < 80 << 20 else { return }
            data.append(d)
        }
        if data.count > 1024 { try? data.write(to: dest, options: .atomic) }
    }
}
