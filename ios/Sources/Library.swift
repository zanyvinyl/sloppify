import AVFoundation
import AudioToolbox
import ImageIO
import UIKit

struct Track: Codable, Identifiable, Hashable {
    /// stays the same between launches: the path inside Music, or "server:<id>"
    var id: String
    var title = ""
    var artist = ""
    var album = ""
    var trackNo = 0
    /// (optional so songs saved by earlier versions still load; those are read once more)
    var disc: Int? = nil
    var duration: Double = 0
    var ext = "mp3"
    var remote: String? = nil

    var isRemote: Bool { remote != nil }
    var file: URL {
        isRemote ? Store.make(Store.caches.appendingPathComponent("songs")).appendingPathComponent(Store.key(id + album + title) + "." + ext)
                 : Store.music.appendingPathComponent(id)
    }
    /// downloads the user asked to keep are not in the cache folder iOS may empty
    var kept: URL { Store.make(Store.support.appendingPathComponent("offline")).appendingPathComponent(Store.key(id + album + title) + "." + ext) }
}

struct Playlist: Codable, Identifiable {
    var id = UUID()
    var name: String
    var tracks: [String] = []
    /// picture file (optional so playlists saved earlier still load)
    var image: String? = nil
}

struct ServerList: Identifiable {
    var id: Int
    var name: String
    var hasImage: Bool
    var songs: [String]
}

struct Stat: Codable {
    var plays = 0
    var last: Date?
    var liked = false
    var hidden = false
}

@MainActor
final class Library: ObservableObject {
    static let audio = ["mp3", "flac", "m4a", "aac", "wav", "aif", "aiff", "caf"]

    @Published var local: [Track] = Store.load("library.json", []) { didSet { forgetLists() } }
    @Published var remote: [Track] = Store.load("remote.json", []) { didSet { forgetLists() } }
    @Published var playlists: [Playlist] = Store.load("playlists.json", []) { didSet { Store.save("playlists.json", playlists) } }
    @Published var server: String = UserDefaults.standard.string(forKey: "server") ?? ""
    @Published var password: String = UserDefaults.standard.string(forKey: "password") ?? ""
    @Published var status = ""
    /// song groups, and the line colour picked for some of them (by the group's first song)
    @Published var groups: [[String]] = Store.load("groups.json", []) { didSet { Store.save("groups.json", groups) } }
    @Published var groupColors: [String: Int] = Store.load("groupcolors.json", [:]) { didSet { Store.save("groupcolors.json", groupColors) } }
    /// play counts, likes and "private" songs, by track id
    @Published var stats: [String: Stat] = Store.load("stats.json", [:]) { didSet { Store.save("stats.json", stats) } }

    func stat(_ id: String) -> Stat { stats[id] ?? Stat() }
    func change(_ id: String, _ edit: (inout Stat) -> Void) {
        var s = stat(id)
        edit(&s)
        stats[id] = s
    }
    var liked: [Track] { all.filter { stat($0.id).liked } }
    var mostPlayed: [Track] { all.filter { stat($0.id).plays > 0 }.sorted { stat($0.id).plays > stat($1.id).plays } }
    /// the songs this app played last
    var lastPlayed: [(track: Track, at: Date)] {
        let played = all.compactMap { t in stat(t.id).last.map { (track: t, at: $0) } }
        return Array(played.sorted { $0.at > $1.at }.prefix(50))
    }
    @Published var busy = false
    /// the server answered the last time it was asked
    @Published var online = false { didSet { if online != oldValue { forgetLists() } } }
    @Published var disconnected = UserDefaults.standard.bool(forKey: "disconnected") {
        didSet { UserDefaults.standard.set(disconnected, forKey: "disconnected") }
    }
    private var edits: [String: [String]] = Store.load("edits.json", [:])
    @Published var serverLists: [ServerList] = []

    /// the sorted list and the songs by id, worked out when they are first needed after a change
    private var sorted: [Track]?
    private var byId: [String: Track]?

    private func forgetLists() {
        sorted = nil
        byId = nil
    }

    var all: [Track] {
        if let sorted { return sorted }
        let list = (local + remote.filter { online || isDownloaded($0) }).sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        sorted = list
        return list
    }

    func isDownloaded(_ t: Track) -> Bool { t.isRemote && FileManager.default.fileExists(atPath: t.kept.path) }

    func download(song t: Track) async {
        if await fetch(t, keep: true) != nil {
            objectWillChange.send()
            forgetLists()
            Haptic.done()
        }
    }

    func disconnect() {
        disconnected = true
        online = false
        serverLists = []
        status = "disconnected"
    }

    /// the password was wrong: asking again by itself would only make the server lock this phone out for longer
    private var refused = false

    /// notices when the server goes away or comes back
    func ping() async {
        guard !disconnected, !refused, !server.isEmpty, !busy, let url = URL(string: base + "/api/playlists") else { return }
        let up = await Net.get(url, headers: auth, timeout: 5) != nil
        if up && !online {
            await sync()
        } else if !up && online {
            online = false
            serverLists = []
            status = "lost the server"
        }
    }

    // MARK: corrected song details

    private func coverFile(_ id: String) -> URL {
        Store.make(Store.support.appendingPathComponent("own_covers")).appendingPathComponent(Store.key(id))
    }

    private func applied(_ t: Track) -> Track {
        guard let e = edits[t.id], e.count == 3 else { return t }
        var t = t
        (t.title, t.artist, t.album) = (e[0], e[1], e[2])
        return t
    }

    func edit(_ t: Track, title: String, artist: String, album: String, cover: Data?) {
        if let cover {
            try? cover.write(to: coverFile(t.id))
            ownCovers.insert(Store.key(t.id))
            covers.removeAllObjects()
        }
        // lyrics are filed under the title, so they move along
        let dir = Store.support.appendingPathComponent("lyrics")
        for ext in ["manual", "ttml", "lrc"] {
            try? FileManager.default.moveItem(at: dir.appendingPathComponent(Store.key(t.id + t.title) + "." + ext),
                                              to: dir.appendingPathComponent(Store.key(t.id + title) + "." + ext))
        }
        // a downloaded server song is named after its details too
        let oldKept = t.kept
        edits[t.id] = [title, artist, album]
        Store.save("edits.json", edits)
        local = local.map(applied)
        remote = remote.map(applied)
        if t.isRemote, let new = track(t.id)?.kept, new != oldKept { try? FileManager.default.moveItem(at: oldKept, to: new) }
        forgetLists()
        Store.save("library.json", local)
        Store.save("remote.json", remote)
    }

    func track(_ id: String) -> Track? {
        if byId == nil { byId = Dictionary(local.map { ($0.id, $0) } + remote.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a }) }
        return byId?[id]
    }

    var albums: [(name: String, artist: String, tracks: [Track])] {
        Dictionary(grouping: all.filter { !$0.album.isEmpty }, by: { $0.album })
            .map { (name: $0.key, artist: $0.value[0].artist, tracks: $0.value.sorted { $0.comes(before: $1) }) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    var artists: [(name: String, tracks: [Track])] {
        Self.byArtist(all)
            .map { (name: $0.key, tracks: $0.value) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: files on the phone

    /// copies picked files or folders into the app's Music folder
    func importFiles(_ urls: [URL]) async {
        busy = true
        let music = Store.music
        await Task.detached {
            let fm = FileManager.default
            for u in urls {
                let scoped = u.startAccessingSecurityScopedResource()
                var dest = music.appendingPathComponent(u.lastPathComponent)
                var n = 2
                while fm.fileExists(atPath: dest.path) && n < 100 {
                    let stem = u.deletingPathExtension().lastPathComponent
                    let ext = u.pathExtension.isEmpty ? "" : "." + u.pathExtension
                    dest = music.appendingPathComponent("\(stem) \(n)\(ext)")
                    n += 1
                }
                try? fm.copyItem(at: u, to: dest)
                if scoped { u.stopAccessingSecurityScopedResource() }
            }
        }.value
        await scan()
    }

    func scan() async {
        busy = true
        defer { busy = false }
        let root = Store.music
        var files: [String] = []
        if let e = FileManager.default.enumerator(atPath: root.path) {
            while let p = e.nextObject() as? String {
                if Self.audio.contains((p as NSString).pathExtension.lowercased()) { files.append(p) }
            }
        }
        let known = Dictionary(local.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var out: [Track] = []
        for (i, p) in files.enumerated() {
            if let t = known[p], t.disc != nil { out.append(t); continue }
            status = "reading \(i + 1) of \(files.count)"
            out.append(await Self.read(root.appendingPathComponent(p), id: p))
        }
        local = out.map(applied)
        status = ""
        Store.save("library.json", local)
    }

    /// the number in a tag like "2" or "2/3", or in the bytes that .m4a files keep it in
    nonisolated private static func number(_ item: AVMetadataItem) async -> Int? {
        let text = (try? await item.load(.stringValue)) ?? nil
        if let text, let n = Int((text.split(separator: "/").first ?? "").trimmingCharacters(in: .whitespaces)) { return n }
        let data = (try? await item.load(.dataValue)) ?? nil
        if let data, data.count >= 4 {
            let b = [UInt8](data.prefix(4))
            return Int(b[2]) << 8 | Int(b[3])
        }
        return nil
    }

    nonisolated static func read(_ url: URL, id: String) async -> Track {
        var t = Track(id: id, ext: url.pathExtension.lowercased())
        let asset = AVURLAsset(url: url)
        if let d = try? await asset.load(.duration) { t.duration = d.seconds.isFinite ? d.seconds : 0 }
        for item in (try? await asset.load(.commonMetadata)) ?? [] {
            let value = (try? await item.load(.stringValue)) ?? nil
            guard let value else { continue }
            switch item.commonKey {
            case .commonKeyTitle: t.title = value
            case .commonKeyArtist: t.artist = value
            case .commonKeyAlbumName: t.album = value
            default: break
            }
        }
        // (called TPOS, disk, disc or DISCNUMBER, depending on the kind of file)
        t.disc = 1
        for item in (try? await asset.load(.metadata)) ?? [] {
            let name = (item.identifier?.rawValue ?? "").lowercased()
            guard name.hasSuffix("tpos") || name.hasSuffix("disk") || name.hasSuffix("disc") || name.hasSuffix("discnumber") else { continue }
            if let n = await number(item), n > 0 { t.disc = n }
        }
        // flac and some others only give their tags through the older audio file interface
        var file: AudioFileID?
        if AudioFileOpenURL(url as CFURL, .readPermission, 0, &file) == noErr, let file {
            var size = UInt32(MemoryLayout<Unmanaged<CFDictionary>?>.size)
            var dict: Unmanaged<CFDictionary>?
            if AudioFileGetProperty(file, kAudioFilePropertyInfoDictionary, &size, &dict) == noErr,
               let info = dict?.takeRetainedValue() as? [String: Any] {
                if t.title.isEmpty { t.title = info["title"] as? String ?? "" }
                if t.artist.isEmpty { t.artist = info["artist"] as? String ?? "" }
                if t.album.isEmpty { t.album = info["album"] as? String ?? "" }
                t.trackNo = Int((info["track number"] as? String ?? "").split(separator: "/").first ?? "") ?? 0
            }
            AudioFileClose(file)
        }
        if t.title.isEmpty {
            let stem = url.deletingPathExtension().lastPathComponent
            let parts = stem.components(separatedBy: " - ")
            if parts.count >= 2 && t.artist.isEmpty {
                t.artist = parts[0]
                t.title = parts.dropFirst().joined(separator: " - ")
            } else {
                t.title = stem
            }
        }
        if t.artist.isEmpty { t.artist = "unknown artist" }
        return t
    }

    func delete(_ t: Track) {
        if t.isRemote {
            try? FileManager.default.removeItem(at: t.file)
            try? FileManager.default.removeItem(at: t.kept)
        } else {
            try? FileManager.default.removeItem(at: t.file)
            local.removeAll { $0.id == t.id }
            Store.save("library.json", local)
        }
        objectWillChange.send()
        forgetLists()
    }

    // MARK: the song server

    private var base: String {
        var u = server.trimmingCharacters(in: .whitespaces)
        while u.hasSuffix("/") { u.removeLast() }
        return u.hasPrefix("http://") || u.hasPrefix("https://") ? u : "http://" + u
    }

    private var auth: [String: String] { ["Authorization": "Bearer \(password)"] }

    func sync() async {
        UserDefaults.standard.set(server, forKey: "server")
        UserDefaults.standard.set(password, forKey: "password")
        guard !disconnected else { return }
        guard !server.isEmpty else {
            remote = []
            Store.save("remote.json", remote)
            return
        }
        busy = true
        defer { busy = false }
        status = "connecting…"
        guard let url = URL(string: base + "/api/library"), let (data, resp) = await Net.get(url, headers: auth, timeout: 30) else {
            status = "cannot reach the server"
            online = false
            serverLists = []
            return
        }
        guard resp.statusCode == 200, let list = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else {
            switch resp.statusCode {
            case 401: status = "wrong password"
            case 429: status = "too many wrong passwords: wait half a minute and try again"
            default: status = "the server sent something unexpected"
            }
            refused = resp.statusCode == 401 || resp.statusCode == 429
            online = false
            return
        }
        remote = list.compactMap { it in
            guard let id = it["id"] as? String, id.allSatisfy({ $0.isLetter || $0.isNumber }) else { return nil }
            let ext = (it["ext"] as? String ?? "mp3").lowercased()
            guard Self.audio.contains(ext) else { return nil }
            return Track(id: "server:" + id, title: it["title"] as? String ?? "", artist: it["artist"] as? String ?? "",
                         album: it["album"] as? String ?? "", trackNo: it["track_no"] as? Int ?? 0, disc: max(it["disc_no"] as? Int ?? 1, 1),
                         duration: (it["duration"] as? NSNumber)?.doubleValue ?? 0, ext: ext, remote: base + "/api/stream/" + id)
        }
        remote = remote.map(applied)
        online = true
        refused = false
        Store.save("remote.json", remote)
        status = "\(remote.count) songs on the server"
        await loadServerLists()
    }

    /// empty when the server does not share playlists (or is older)
    func loadServerLists() async {
        var found: [ServerList] = []
        if let url = URL(string: base + "/api/playlists"), let (d, r) = await Net.get(url, headers: auth), r.statusCode == 200,
           let list = (try? JSONSerialization.jsonObject(with: d)) as? [[String: Any]] {
            for (i, l) in list.enumerated() {
                found.append(ServerList(id: i, name: l["name"] as? String ?? "playlist", hasImage: l["image"] as? Bool ?? false, songs: l["songs"] as? [String] ?? []))
            }
        }
        serverLists = found
    }

    /// copies a shared playlist onto the phone as ordinary files, with covers, lyrics and its picture
    func download(_ list: ServerList) async {
        guard !busy else { return }
        busy = true
        let bg = UIApplication.shared.beginBackgroundTask(expirationHandler: nil)
        defer {
            busy = false
            UIApplication.shared.endBackgroundTask(bg)
        }
        func clean(_ s: String) -> String { String(s.map { "/\\:*?\"<>|".contains($0) ? "_" : $0 }.prefix(90)) }
        var folder = clean(list.name)
        if folder.trimmingCharacters(in: CharacterSet(charactersIn: ". ")).isEmpty { folder = "playlist" }
        folder = "server playlists/" + folder
        Store.make(Store.music.appendingPathComponent(folder))
        var ids: [String] = []
        var failed = 0
        for (n, song) in list.songs.enumerated() {
            status = "\(list.name): \(n + 1) of \(list.songs.count)"
            guard let t = remote.first(where: { $0.id == "server:" + song }) else { continue }
            if let same = local.first(where: { $0.title.lowercased() == t.title.lowercased() && $0.artist.lowercased() == t.artist.lowercased() }) {
                ids.append(same.id)
                continue
            }
            let name = folder + "/" + clean("\(t.artist) - \(t.title)") + "." + t.ext
            let dest = Store.music.appendingPathComponent(name)
            if !FileManager.default.fileExists(atPath: dest.path) {
                guard let got = await fetch(t), (try? FileManager.default.copyItem(at: got, to: dest)) != nil else {
                    failed += 1
                    continue
                }
            }
            // the server's picture covers songs whose art was a separate file over there
            if let art = await cover(t)?.jpegData(compressionQuality: 0.9) {
                let embedded = ((try? await AVURLAsset(url: dest).load(.commonMetadata)) ?? []).contains { $0.commonKey == .commonKeyArtwork }
                if !embedded {
                    let key = t.album.isEmpty ? name : t.artist + "\u{1}" + t.album
                    try? art.write(to: Store.make(Store.caches.appendingPathComponent("covers")).appendingPathComponent(Store.key(key)))
                }
            }
            if let u = URL(string: base + "/api/lyrics/" + song), let (d, r) = await Net.get(u, headers: auth), r.statusCode == 200,
               let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any],
               let ext = v["ext"] as? String, ["ttml", "lrc", "txt"].contains(ext), let text = v["text"] as? String {
                // only the kinds this app reads from beside a song
                let side = dest.deletingPathExtension().appendingPathExtension(ext == "txt" ? "lrc" : ext)
                if !FileManager.default.fileExists(atPath: side.path) { try? text.write(to: side, atomically: true, encoding: .utf8) }
            }
            ids.append(name)
        }
        var image: String? = nil
        if list.hasImage, let u = URL(string: base + "/api/playlist_image/\(list.id)"), let (d, r) = await Net.get(u, headers: auth), r.statusCode == 200 {
            let file = "playlist_" + Store.key(list.name)
            try? d.write(to: Store.support.appendingPathComponent(file))
            image = file
        }
        await scan()
        busy = true
        if let i = playlists.firstIndex(where: { $0.name == list.name }) {
            playlists[i].tracks += ids.filter { !playlists[i].tracks.contains($0) }
            if playlists[i].image == nil { playlists[i].image = image }
        } else {
            playlists.append(Playlist(name: list.name, tracks: ids, image: image))
        }
        status = failed > 0 ? "got \(ids.count) songs, \(failed) could not be downloaded" : "got \(list.name)"
        Haptic.done()
    }

    /// a playable file for the song, downloading it first when it lives on the server
    func fetch(_ t: Track, keep: Bool = false) async -> URL? {
        guard let remote = t.remote else { return t.file }
        let fm = FileManager.default
        if fm.fileExists(atPath: t.kept.path) { return t.kept }
        if fm.fileExists(atPath: t.file.path) {
            if keep { try? fm.copyItem(at: t.file, to: t.kept) }
            return keep ? t.kept : t.file
        }
        guard let url = URL(string: remote) else { return nil }
        var r = URLRequest(url: url, timeoutInterval: 300)
        for (k, v) in auth { r.setValue(v, forHTTPHeaderField: k) }
        guard let (tmp, resp) = try? await URLSession.shared.download(for: r), (resp as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        let dest = keep ? t.kept : t.file
        try? fm.removeItem(at: dest)
        do { try fm.moveItem(at: tmp, to: dest) } catch { return nil }
        return dest
    }

    // MARK: covers

    private var covers: NSCache<NSString, UIImage> = {
        let c = NSCache<NSString, UIImage>()
        c.totalCostLimit = 48 << 20
        return c
    }()
    private var noCover: Set<String> = []
    /// the songs with a picture the user picked, by the name of its file
    private lazy var ownCovers = Set((try? FileManager.default.contentsOfDirectory(atPath: Store.support.appendingPathComponent("own_covers").path)) ?? [])

    /// scaled down while it is read: `side` is the most pixels it may have in one direction
    private static func picture(_ data: Data, side: Int) -> UIImage? {
        let how = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: side,
                   kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceShouldCacheImmediately: true] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let small = CGImageSourceCreateThumbnailAtIndex(source, 0, how) else { return UIImage(data: data) }
        return UIImage(cgImage: small)
    }

    private func keep(_ img: UIImage, _ key: String) {
        covers.setObject(img, forKey: key as NSString, cost: Int(img.size.width * img.scale * img.size.height * img.scale * 4))
    }

    /// the embedded picture, the server's, or (failing that) one found on last.fm
    func cover(_ t: Track, side: Int = 900) async -> UIImage? {
        let id = t.album.isEmpty ? t.id : t.artist + "\u{1}" + t.album
        if ownCovers.contains(Store.key(t.id)) {
            let key = "own\u{1}\(t.id)\u{1}\(side)"
            if let c = covers.object(forKey: key as NSString) { return c }
            if let d = try? Data(contentsOf: coverFile(t.id)), let img = Self.picture(d, side: side) {
                keep(img, key)
                return img
            }
        }
        let key = "\(id)\u{1}\(side)"
        if let c = covers.object(forKey: key as NSString) { return c }
        if noCover.contains(id) { return nil }
        let file = Store.make(Store.caches.appendingPathComponent("covers")).appendingPathComponent(Store.key(id))
        var data = try? Data(contentsOf: file)
        if data == nil {
            if let remote = t.remote, let u = URL(string: remote.replacingOccurrences(of: "/api/stream/", with: "/api/cover/")),
               let (d, r) = await Net.get(u, headers: auth), r.statusCode == 200 {
                data = d
            } else if !t.isRemote {
                for item in (try? await AVURLAsset(url: t.file).load(.commonMetadata)) ?? [] where item.commonKey == .commonKeyArtwork {
                    data = (try? await item.load(.dataValue)) ?? nil
                }
            }
            if data == nil { data = await LastFMWeb.cover(artist: t.artist, album: t.album, title: t.title) }
            if let data { try? data.write(to: file) }
        }
        guard let data, let img = Self.picture(data, side: side) else {
            noCover.insert(id)
            return nil
        }
        keep(img, key)
        return img
    }
}
