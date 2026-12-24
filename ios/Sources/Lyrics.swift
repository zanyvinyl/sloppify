import AVFoundation

struct Word: Hashable {
    var t: Double
    var end: Double
    var text: String
}

struct LyricLine: Hashable {
    var t: Double = 0
    var end: Double = 0
    var text: String = ""
    var words: [Word] = []
}

struct Lyrics {
    var lines: [LyricLine] = []
    var synced = false
    var source = ""

    func index(at time: Double) -> Int? {
        synced ? lines.lastIndex { $0.t <= time + 0.15 } : nil
    }

    static func clock(_ raw: String) -> Double? {
        let s = raw.trimmingCharacters(in: .whitespaces)
        if s.hasSuffix("ms") { return Double(s.dropLast(2)).map { $0 / 1000 } }
        if s.hasSuffix("s") { return Double(s.dropLast()) }
        var total = 0.0
        for p in s.split(separator: ":", omittingEmptySubsequences: false) {
            guard let v = Double(p) else { return nil }
            total = total * 60 + v
        }
        return total
    }

    static func parse(_ text: String) -> Lyrics {
        let t = text.trimmingCharacters(in: CharacterSet(charactersIn: "\u{feff}").union(.whitespacesAndNewlines))
        if t.hasPrefix("<"), let l = TTML.parse(t) { return l }
        return lrc(t)
    }

    static func lrc(_ text: String) -> Lyrics {
        var out = Lyrics()
        for raw in text.components(separatedBy: .newlines) {
            var rest = Substring(raw.trimmingCharacters(in: .whitespaces))
            var times: [Double] = []
            var meta = false
            while rest.hasPrefix("["), let close = rest.firstIndex(of: "]") {
                let inside = String(rest[rest.index(after: rest.startIndex)..<close])
                guard inside.contains(":"), let v = clock(inside) else { meta = true; break }
                times.append(v)
                rest = rest[rest.index(after: close)...].drop { $0 == " " }
            }
            if meta { continue }
            let clean = String(rest).replacingOccurrences(of: "<[^>]*>", with: "", options: .regularExpression)
            if times.isEmpty {
                out.lines.append(LyricLine(text: clean))
            } else {
                out.synced = true
                for v in times { out.lines.append(LyricLine(t: v, text: clean)) }
            }
        }
        if out.synced {
            out.lines.sort { $0.t < $1.t }
            for i in out.lines.indices { out.lines[i].end = i + 1 < out.lines.count ? out.lines[i + 1].t : out.lines[i].t + 5 }
        }
        return out
    }

    // MARK: finding them (same order as the desktop app)

    static func find(_ t: Track, file: URL?) async -> Lyrics? {
        let dir = Store.make(Store.support.appendingPathComponent("lyrics"))
        let key = Store.key(t.id + t.title)
        func labeled(_ s: String, _ source: String) -> Lyrics {
            var l = parse(s)
            l.source = source
            return l
        }
        if !t.isRemote {
            for ext in ["ttml", "lrc"] {
                if let s = try? String(contentsOf: t.file.deletingPathExtension().appendingPathExtension(ext), encoding: .utf8) {
                    return labeled(s, "local .\(ext)")
                }
            }
        }
        let manual = dir.appendingPathComponent(key + ".manual")
        if let s = try? String(contentsOf: manual, encoding: .utf8) { return labeled(s, "your file") }
        let ttml = dir.appendingPathComponent(key + ".ttml")
        if let s = try? String(contentsOf: ttml, encoding: .utf8) { return labeled(s, "saved ttml") }
        var fallback: Lyrics?
        if let file, let s = (try? await AVURLAsset(url: file).load(.lyrics)) ?? nil, !s.isEmpty {
            let l = labeled(s, "embedded tag")
            if l.synced { return l }
            fallback = l
        }
        var q = ["a": t.artist, "s": t.title]
        if !t.album.isEmpty { q["al"] = t.album }
        if t.duration > 0 { q["d"] = String(Int(t.duration)) }
        if let (d, r) = await Net.get(Net.url("https://lyrics-api.boidu.dev/getLyrics", q), headers: ["User-Agent": "sloppify/0.3"]), r.statusCode == 200 {
            var xml = String(decoding: d, as: UTF8.self)
            if !xml.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("<") {
                let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
                xml = v?["ttml"] as? String ?? v?["lyrics"] as? String ?? ""
            }
            if TTML.parse(xml) != nil {
                try? xml.write(to: ttml, atomically: true, encoding: .utf8)
                return labeled(xml, "betterlyrics")
            }
        }
        let lrcFile = dir.appendingPathComponent(key + ".lrc")
        if let s = try? String(contentsOf: lrcFile, encoding: .utf8) { return labeled(s, "saved") }
        let search = Net.url("https://lrclib.net/api/search", ["track_name": t.title, "artist_name": t.artist])
        if let (d, r) = await Net.get(search, headers: ["User-Agent": "sloppify/0.1"]), r.statusCode == 200,
           let list = (try? JSONSerialization.jsonObject(with: d)) as? [[String: Any]] {
            let pick = list.compactMap { $0["syncedLyrics"] as? String }.first { !$0.isEmpty }
                ?? list.compactMap { $0["plainLyrics"] as? String }.first { !$0.isEmpty }
            if let pick {
                try? pick.write(to: lrcFile, atomically: true, encoding: .utf8)
                return labeled(pick, "lrclib")
            }
        }
        return fallback
    }

    static func saveOwn(_ text: String, for t: Track) {
        let dir = Store.make(Store.support.appendingPathComponent("lyrics"))
        try? text.write(to: dir.appendingPathComponent(Store.key(t.id + t.title) + ".manual"), atomically: true, encoding: .utf8)
    }

    static func importFile(_ url: URL, for t: Track) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        if let s = try? String(contentsOf: url, encoding: .utf8) {
            let dir = Store.make(Store.support.appendingPathComponent("lyrics"))
            try? s.write(to: dir.appendingPathComponent(Store.key(t.id + t.title) + ".manual"), atomically: true, encoding: .utf8)
        }
    }
}

/// Apple Music style lyrics: <p> lines with optional timed <span> words.
final class TTML: NSObject, XMLParserDelegate {
    private var lines: [LyricLine] = []
    private var line: LyricLine?
    private var word: Word?
    private var depth = 0
    private var wordDepth = 0

    static func parse(_ s: String) -> Lyrics? {
        let d = TTML()
        let p = XMLParser(data: Data(s.utf8))
        p.delegate = d
        guard p.parse(), !d.lines.isEmpty else { return nil }
        return Lyrics(lines: d.lines.sorted { $0.t < $1.t }, synced: true)
    }

    func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?, attributes a: [String: String]) {
        depth += 1
        let tag = name.components(separatedBy: ":").last
        let begin = a["begin"].flatMap(Lyrics.clock)
        let end = a["end"].flatMap(Lyrics.clock)
        if tag == "p" {
            line = LyricLine(t: begin ?? -1, end: end ?? -1)
        } else if tag == "span", line != nil, word == nil, let begin {
            word = Word(t: begin, end: end ?? begin + 0.3, text: "")
            wordDepth = depth
        }
    }

    func parser(_ parser: XMLParser, foundCharacters s: String) {
        guard line != nil else { return }
        if word != nil {
            word?.text += s.replacingOccurrences(of: "\n", with: " ")
        } else if s.allSatisfy(\.isWhitespace), let n = line?.words.count, n > 0 {
            if line?.words[n - 1].text.hasSuffix(" ") == false { line?.words[n - 1].text += " " }
        } else {
            line?.text += s
        }
    }

    func parser(_ parser: XMLParser, didEndElement name: String, namespaceURI: String?, qualifiedName: String?) {
        let tag = name.components(separatedBy: ":").last
        if tag == "span", depth == wordDepth, let w = word {
            if !w.text.trimmingCharacters(in: .whitespaces).isEmpty { line?.words.append(w) }
            word = nil
        }
        if tag == "p", var l = line {
            if l.t < 0 { l.t = l.words.first?.t ?? -1 }
            if l.end < 0 { l.end = l.words.last?.end ?? l.t + 5 }
            // word times may count from the start of their line
            if l.t > 0.5, !l.words.isEmpty, l.words.allSatisfy({ $0.t < l.t - 0.5 && $0.end <= l.end - l.t + 0.5 }) {
                l.words = l.words.map { Word(t: $0.t + l.t, end: $0.end + l.t, text: $0.text) }
            }
            if !l.words.isEmpty { l.text = l.words.map(\.text).joined() }
            l.text = l.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if l.t >= 0 && !l.text.isEmpty { lines.append(l) }
            line = nil
        }
        depth -= 1
    }
}
