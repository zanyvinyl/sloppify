import AVFoundation
import AudioToolbox
import UIKit

struct Track: Codable, Identifiable, Hashable {
    /// stays the same between launches: the path inside Music, or "server:<id>"
    var id: String
    var title = ""
    var artist = ""
    var album = ""
    var trackNo = 0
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

    @Published var local: [Track] = Store.load("library.json", [])
    @Published var remote: [Track] = Store.load("remote.json", [])
    @Published var playlists: [Playlist] = Store.load("playlists.json", []) { didSet { Store.save("playlists.json", playlists) } }
    @Published var server: String = UserDefaults.standard.string(forKey: "server") ?? ""
    @Published var password: String = UserDefaults.standard.string(forKey: "password") ?? ""
    @Published var status = ""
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
    @Published var busy = false

    var all: [Track] {
        (local + remote).sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }

    func track(_ id: String) -> Track? { local.first { $0.id == id } ?? remote.first { $0.id == id } }

    var albums: [(name: String, artist: String, tracks: [Track])] {
        Dictionary(grouping: all.filter { !$0.album.isEmpty }, by: { $0.album })
            .map { (name: $0.key, artist: $0.value[0].artist, tracks: $0.value.sorted { $0.trackNo < $1.trackNo }) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    var artists: [(name: String, tracks: [Track])] {
        Dictionary(grouping: all, by: { $0.artist })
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
            if let t = known[p] { out.append(t); continue }
            status = "reading \(i + 1) of \(files.count)"
            out.append(await Self.read(root.appendingPathComponent(p), id: p))
        }
        local = out
        status = ""
        Store.save("library.json", local)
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
            return
        }
        guard resp.statusCode == 200, let list = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else {
            status = resp.statusCode == 401 ? "wrong password" : "the server sent something unexpected"
            return
        }
        remote = list.compactMap { it in
            guard let id = it["id"] as? String, id.allSatisfy({ $0.isLetter || $0.isNumber }) else { return nil }
            let ext = (it["ext"] as? String ?? "mp3").lowercased()
            guard Self.audio.contains(ext) else { return nil }
            return Track(id: "server:" + id, title: it["title"] as? String ?? "", artist: it["artist"] as? String ?? "",
                         album: it["album"] as? String ?? "", trackNo: it["track_no"] as? Int ?? 0,
                         duration: (it["duration"] as? NSNumber)?.doubleValue ?? 0, ext: ext, remote: base + "/api/stream/" + id)
        }
        Store.save("remote.json", remote)
        status = "\(remote.count) songs on the server"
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

    private var covers = NSCache<NSString, UIImage>()
    private var noCover: Set<String> = []

    /// the embedded picture, the server's, or (failing that) one found on last.fm
    func cover(_ t: Track) async -> UIImage? {
        let id = t.album.isEmpty ? t.id : t.artist + "\u{1}" + t.album
        if let c = covers.object(forKey: id as NSString) { return c }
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
        guard let data, let img = UIImage(data: data) else {
            noCover.insert(id)
            return nil
        }
        covers.setObject(img, forKey: id as NSString)
        return img
    }
}
