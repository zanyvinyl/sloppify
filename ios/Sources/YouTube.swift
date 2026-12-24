import AVFoundation
import SwiftUI
import YouTubeKit

/// Downloads the audio of a youtube link (or the first result for a song name) into the music folder,
/// then names and tags it the way the desktop app does.
@MainActor
final class Downloader: ObservableObject {
    static let shared = Downloader()
    @Published var log: [String] = []
    @Published var busy = false

    func start(_ query: String, into library: Library) async {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if q.isEmpty || busy { return }
        busy = true
        let bg = UIApplication.shared.beginBackgroundTask(expirationHandler: nil)
        defer {
            busy = false
            UIApplication.shared.endBackgroundTask(bg)
        }
        do {
            log.append("looking up \(q)…")
            let id: String
            if let found = Self.videoID(q) {
                id = found
            } else if let found = await Self.search(q) {
                id = found
            } else {
                log.append("nothing found")
                return
            }
            let streams = try await YouTube(videoID: id, methods: [.local, .remote]).streams
            guard let stream = streams.filterAudioOnly().filter({ $0.fileExtension == .m4a }).highestAudioBitrateStream() else {
                log.append("no audio stream for that video")
                return
            }
            let page = "https://www.youtube.com/watch?v=" + id
            var uploader = "", video = id
            if let (d, _) = await Net.get(Net.url("https://www.youtube.com/oembed", ["url": page, "format": "json"])),
               let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] {
                uploader = v["author_name"] as? String ?? ""
                video = v["title"] as? String ?? id
            }
            log.append("downloading \(video)…")
            let (tmp, resp) = try await URLSession.shared.download(from: stream.url)
            guard let code = (resp as? HTTPURLResponse)?.statusCode, code < 300 else {
                log.append("youtube refused the download, try again")
                return
            }
            let source = FileManager.default.temporaryDirectory.appendingPathComponent(id + ".m4a")
            try? FileManager.default.removeItem(at: source)
            try FileManager.default.moveItem(at: tmp, to: source)
            var (artist, title) = Self.split(uploader: uploader, video: video)
            var album = ""
            var art: Data?
            let seconds = (try? await AVURLAsset(url: source).load(.duration).seconds) ?? 0
            if let found = await Self.lookup(artist: artist, title: title, seconds: seconds) {
                (artist, title, album) = (found.artist, found.title, found.album)
                if let u = URL(string: found.art), let (d, _) = await Net.get(u) { art = d }
            }
            let name = Self.fileSafe("\(artist) - \(title)")
            var dest = Store.music.appendingPathComponent(name + ".m4a")
            var n = 2
            while FileManager.default.fileExists(atPath: dest.path) {
                dest = Store.music.appendingPathComponent("\(name) \(n).m4a")
                n += 1
            }
            if await !Self.tag(source, to: dest, title: title, artist: artist, album: album, art: art) {
                try? FileManager.default.removeItem(at: dest)
                try FileManager.default.moveItem(at: source, to: dest)
            }
            try? FileManager.default.removeItem(at: source)
            await library.scan()
            log.append("saved \(artist) - \(title)")
            Haptic.done()
        } catch {
            log.append("failed: \(error.localizedDescription)")
        }
    }

    static func videoID(_ s: String) -> String? {
        guard s.contains("youtu"), let r = s.range(of: "(?<=v=|youtu\\.be/|shorts/|live/)[A-Za-z0-9_-]{11}", options: .regularExpression) else { return nil }
        return String(s[r])
    }

    static func search(_ q: String) async -> String? {
        let url = Net.url("https://www.youtube.com/results", ["search_query": q])
        guard let (d, _) = await Net.get(url, headers: ["User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Cookie": "CONSENT=YES+1"]) else { return nil }
        let html = String(decoding: d, as: UTF8.self)
        guard let r = html.range(of: "(?<=\"videoId\":\")[A-Za-z0-9_-]{11}", options: .regularExpression) else { return nil }
        return String(html[r])
    }

    // the same clean-up rules as the desktop app

    static func stripNoise(_ s: String) -> String {
        let noise = "official|video|audio|lyric|visuali[sz]er|m/v|\\bhd\\b|\\b4k\\b|full song"
        return s.replacingOccurrences(of: "[\\(\\[【][^\\)\\]】]*(\(noise))[^\\)\\]】]*[\\)\\]】]", with: "", options: [.regularExpression, .caseInsensitive])
            .replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespaces)
    }

    static func key(_ s: String) -> String { s.lowercased().filter { $0.isLetter || $0.isNumber } }

    static func sameArtist(_ a: String, _ b: String) -> Bool {
        let x = key(a), y = key(b)
        return !x.isEmpty && !y.isEmpty && (x.contains(y) || y.contains(x))
    }

    static func split(uploader: String, video: String) -> (String, String) {
        var artist = uploader.trimmingCharacters(in: .whitespaces)
        for tail in [" - Topic", "VEVO", " Official", " official"] where artist.hasSuffix(tail) {
            artist = String(artist.dropLast(tail.count)).trimmingCharacters(in: .whitespaces)
        }
        let title = stripNoise(video)
        for sep in [" - ", " – ", " — ", " | "] {
            guard let r = title.range(of: sep) else { continue }
            let left = String(title[..<r.lowerBound]).trimmingCharacters(in: .whitespaces)
            let right = String(title[r.upperBound...]).trimmingCharacters(in: .whitespaces)
            if left.isEmpty || right.isEmpty { continue }
            if sameArtist(right, artist) && !sameArtist(left, artist) { return (artist, left) }
            return (left, right)
        }
        return (artist, title)
    }

    static func lookup(artist: String, title: String, seconds: Double) async -> (artist: String, title: String, album: String, art: String)? {
        let url = Net.url("https://itunes.apple.com/search", ["term": "\(artist) \(title)", "entity": "song", "limit": "8"])
        guard let (d, _) = await Net.get(url),
              let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any],
              let results = v["results"] as? [[String: Any]] else { return nil }
        for r in results {
            guard let t = r["trackName"] as? String, let a = r["artistName"] as? String else { continue }
            let length = (r["trackTimeMillis"] as? Double ?? 0) / 1000
            if key(stripNoise(t)) != key(title) || !sameArtist(a, artist) || (seconds > 0 && abs(length - seconds) > 12) { continue }
            let album = (r["collectionName"] as? String ?? "").replacingOccurrences(of: " - Single", with: "")
            let art = (r["artworkUrl100"] as? String ?? "").replacingOccurrences(of: "100x100", with: "600x600")
            return (a, t, album, art)
        }
        return nil
    }

    static func fileSafe(_ s: String) -> String {
        String(s.map { "/\\:*?\"<>|".contains($0) ? "_" : $0 }.prefix(120))
    }

    /// copies the audio untouched into a new file that carries the tags
    nonisolated static func tag(_ source: URL, to dest: URL, title: String, artist: String, album: String, art: Data?) async -> Bool {
        guard let export = AVAssetExportSession(asset: AVURLAsset(url: source), presetName: AVAssetExportPresetPassthrough) else { return false }
        func item(_ id: AVMetadataIdentifier, _ value: NSCopying & NSObjectProtocol) -> AVMetadataItem {
            let m = AVMutableMetadataItem()
            m.identifier = id
            m.value = value
            m.extendedLanguageTag = "und"
            return m
        }
        var items = [item(.commonIdentifierTitle, title as NSString), item(.commonIdentifierArtist, artist as NSString),
                     item(.commonIdentifierAlbumName, album as NSString)]
        if let art { items.append(item(.commonIdentifierArtwork, art as NSData)) }
        export.metadata = items
        export.outputURL = dest
        export.outputFileType = .m4a
        await export.export()
        return export.status == .completed
    }
}

struct DownloadView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @ObservedObject private var downloader = Downloader.shared
    @State private var query = ""

    var body: some View {
        List {
            TextField("youtube link or a song name", text: $query)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .onSubmit { go() }
            Button { go() } label: {
                HStack {
                    Label("download", systemImage: "arrow.down.circle.fill")
                    Spacer()
                    if downloader.busy { ProgressView() }
                }
            }
            .disabled(downloader.busy || query.isEmpty)
            ForEach(Array(downloader.log.enumerated().reversed()), id: \.offset) { _, line in
                Text(line).font(theme.font(13)).foregroundStyle(theme.muted)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Backdrop(image: theme.data.background_image))
        .navigationTitle("youtube downloader")
    }

    private func go() {
        Haptic.tap()
        Task { await downloader.start(query, into: library) }
    }
}
