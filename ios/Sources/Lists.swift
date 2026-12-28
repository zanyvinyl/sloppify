import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// a song in a playlist file: where it is, what it is called, or both
struct ListEntry {
    var path = ""
    var artist = ""
    var title = ""
    var album = ""
    /// 0 when it is not known
    var seconds = 0

    var label: String {
        if title.isEmpty { return Lists.fileName(path) }
        return artist.isEmpty ? title : "\(artist) - \(title)"
    }
}

struct ListFile {
    var name: String
    var entries: [ListEntry]
}

/// what became of a playlist file: `missing` are the songs that are not in the library
struct Imported: Identifiable {
    let id = UUID()
    var names: [String]
    var found: Int
    var total: Int
    var missing: [String]
}

/// Playlist files, read the same way as in the desktop app: .m3u / .m3u8, and the .csv lists that Exportify and
/// TuneMyMusic make out of Spotify and other playlists. Those only name the songs, so they are looked up in the library.
enum Lists {
    /// `file` is the name with its extension; a .csv can have several playlists in it
    static func read(_ file: String, _ data: Data) -> [ListFile] {
        let text = decode(data)
        let stem = (file as NSString).deletingPathExtension
        let ext = (file as NSString).pathExtension.lowercased()
        let lists = ext == "csv" ? csv(text, stem.replacingOccurrences(of: "_", with: " ")) : [m3u(text, stem)]
        return lists.filter { !$0.entries.isEmpty }
    }

    /// Old .m3u files are not in UTF-8 but nearly always in the western encoding.
    /// (Line ends become plain ones: Swift takes "\r\n" for one character that is not equal to "\n".)
    static func decode(_ data: Data) -> String {
        let wide = data.starts(with: [0xFF, 0xFE]) || data.starts(with: [0xFE, 0xFF])
        let text = (wide ? String(data: data, encoding: .utf16) : nil) ?? String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1) ?? ""
        var out = String.UnicodeScalarView()
        for s in text.unicodeScalars where s.value != 13 && s.value != 0xFEFF { out.append(s) }
        return String(out)
    }

    static func fileName(_ path: String) -> String {
        let parts = path.split(whereSeparator: { $0 == "/" || $0 == "\\" })
        return parts.last.map { String($0) } ?? path
    }

    private static func stem(_ path: String) -> String {
        let name = fileName(path) as NSString
        let ext = name.pathExtension
        let real = ext.count >= 2 && ext.count <= 4 && ext.allSatisfy { $0.isLetter || $0.isNumber }
        return real ? name.deletingPathExtension : name as String
    }

    /// "Artist - Title" in its two parts
    private static func names(_ s: String) -> (artist: String, title: String) {
        let whole = s.trimmingCharacters(in: .whitespaces)
        guard let r = whole.range(of: " - ") else { return ("", whole) }
        let a = whole[..<r.lowerBound].trimmingCharacters(in: .whitespaces)
        let t = whole[r.upperBound...].trimmingCharacters(in: .whitespaces)
        return a.isEmpty || t.isEmpty ? ("", whole) : (a, t)
    }

    static func m3u(_ text: String, _ name: String) -> ListFile {
        var list = ListFile(name: name, entries: [])
        var next = ListEntry()
        func after(_ tag: String, _ line: String) -> String? {
            line.hasPrefix(tag) ? String(line.dropFirst(tag.count)).trimmingCharacters(in: .whitespaces) : nil
        }
        for raw in text.components(separatedBy: "\n") {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty { continue }
            if let info = after("#EXTINF:", line) {
                let parts = info.split(separator: ",", maxSplits: 1, omittingEmptySubsequences: false).map { String($0) }
                let length = parts[0].split(separator: " ").first.map { String($0) } ?? ""
                let n = Double(length) ?? 0
                next.seconds = n > 0 && n < 1_000_000 ? Int(n) : 0
                (next.artist, next.title) = names(parts.count > 1 ? parts[1] : "")
            } else if let n = after("#PLAYLIST:", line) {
                if !n.isEmpty { list.name = n }
            } else if let a = after("#EXTALB:", line) {
                next.album = a
            } else if !line.hasPrefix("#") {
                var e = next
                next = ListEntry()
                e.path = line
                if e.title.isEmpty {
                    // ("03 - Artist - Title")
                    let bare = stem(line).replacingOccurrences(of: "^[0-9]{1,3} - ", with: "", options: .regularExpression)
                    (e.artist, e.title) = names(bare)
                }
                list.entries.append(e)
            }
        }
        return list
    }

    /// the rows of a .csv; fields in quotes can have separators and line breaks in them
    private static func rows(_ text: String) -> [[String]] {
        let chars = Array(text)
        let head = chars.prefix { $0 != "\n" }
        var sep: Character = ","
        var most = head.filter { $0 == "," }.count
        for s in [";", "\t"] as [Character] {
            let n = head.filter { $0 == s }.count
            if n > most { (sep, most) = (s, n) }
        }
        var out: [[String]] = []
        var row: [String] = []
        var field = ""
        var quoted = false
        var i = 0
        while i < chars.count {
            let c = chars[i]
            if quoted {
                if c != "\"" {
                    field.append(c)
                } else if i + 1 < chars.count && chars[i + 1] == "\"" {
                    field.append(c)
                    i += 1
                } else {
                    quoted = false
                }
            } else if c == "\"" && field.isEmpty {
                quoted = true
            } else if c == sep || c == "\n" {
                row.append(field)
                field = ""
                if c == "\n" {
                    out.append(row)
                    row = []
                }
            } else {
                field.append(c)
            }
            i += 1
        }
        if !field.isEmpty || !row.isEmpty { out.append(row + [field]) }
        return out
    }

    static func csv(_ text: String, _ name: String) -> [ListFile] {
        let all = rows(text)
        let head = (all.first ?? []).map { letters($0) }
        func column(_ names: [String]) -> Int? {
            for n in names { if let i = head.firstIndex(of: n) { return i } }
            return nil
        }
        guard let title = column(["trackname", "title", "track", "song", "songname", "name"]) else { return [] }
        let artist = column(["artistnames", "artistname", "artist", "artists", "trackartist"])
        let album = column(["albumname", "album", "albumtitle"])
        let ms = column(["trackdurationms", "durationms"])
        let list = column(["playlistname", "playlist"])
        var out: [ListFile] = []
        for r in all.dropFirst() {
            func get(_ c: Int?) -> String {
                guard let c, r.indices.contains(c) else { return "" }
                return r[c].trimmingCharacters(in: .whitespacesAndNewlines)
            }
            let e = ListEntry(path: "", artist: get(artist), title: get(title), album: get(album), seconds: (Int(get(ms)) ?? 0) / 1000)
            if e.title.isEmpty { continue }
            let of = get(list).isEmpty ? name : get(list)
            if let i = out.firstIndex(where: { $0.name == of }) {
                out[i].entries.append(e)
            } else {
                out.append(ListFile(name: of, entries: [e]))
            }
        }
        return out
    }

    static func write(_ name: String, _ songs: [Track]) -> String {
        func line(_ s: String) -> String { s.components(separatedBy: .newlines).joined(separator: " ") }
        var out = "#EXTM3U\n#PLAYLIST:\(line(name))\n"
        for t in songs {
            out += "#EXTINF:\(Int(t.duration)),\(line(t.artist)) - \(line(t.title))\n"
            if !t.album.isEmpty { out += "#EXTALB:\(line(t.album))\n" }
            // a song of the server has no file here: its names are what other players can go by
            let path = t.isRemote ? "\(t.artist) - \(t.title)".replacingOccurrences(of: "/", with: "_") + "." + t.ext : t.id
            out += line(path.hasPrefix("#") ? "./" + path : path) + "\n"
        }
        return out
    }

    // MARK: comparing names

    static func letters(_ s: String) -> String { String(s.lowercased().filter { $0.isLetter || $0.isNumber }) }

    /// letters only, accents gone
    static func simple(_ s: String) -> String {
        var t = s.trimmingCharacters(in: .whitespaces).lowercased().replacingOccurrences(of: "&", with: " and ")
        if t.hasPrefix("the ") { t = String(t.dropFirst(4)) }
        t = t.folding(options: .diacriticInsensitive, locale: nil)
        for (a, b) in [("ø", "o"), ("ł", "l"), ("ß", "s")] { t = t.replacingOccurrences(of: a, with: b) }
        return letters(t)
    }

    /// "Song (feat. Someone)", "Song - Remastered 2011" and "Song" are the same
    static func titleKey(_ s: String) -> String {
        var t = s.lowercased()
        for noise in ["[(\\[][^)\\]]*(official|video|lyric|audio|remaster|explicit|visualizer|feat|ft\\.|with )[^)\\]]*[)\\]]",
                      " - [^-]*(remaster|single version|album version|original mix|feat|with ).*$",
                      " (feat\\.|ft\\.|featuring) .*$"] {
            t = t.replacingOccurrences(of: noise, with: "", options: .regularExpression)
        }
        let k = simple(t)
        return k.isEmpty ? s.trimmingCharacters(in: .whitespaces).lowercased() : k
    }

    private static func people(_ s: String) -> Set<String> {
        var t = s.lowercased()
        for w in [" feat. ", " ft. ", " featuring ", " & ", " x ", " and ", ";", "/"] { t = t.replacingOccurrences(of: w, with: ",") }
        return Set(t.components(separatedBy: ",").map { simple($0) }.filter { !$0.isEmpty })
    }

    private static func nobody(_ s: String) -> Bool { ["", "unknown", "unknownartist", "variousartists"].contains(letters(s)) }

    private static func sameArtist(_ a: String, _ b: String) -> Bool { simple(a) == simple(b) || !people(a).isDisjoint(with: people(b)) }

    struct Finder {
        private var files: [String: [Track]] = [:]
        private var titles: [String: [Track]] = [:]

        init(_ songs: [Track]) {
            for t in songs {
                if !t.isRemote { files[Lists.fileName(t.id).lowercased(), default: []].append(t) }
                titles[Lists.titleKey(t.title), default: []].append(t)
                // a file without tags has "Artist - Title" as its title
                let n = Lists.names(t.title)
                if Lists.nobody(t.artist) && !n.artist.isEmpty { titles[Lists.titleKey(n.title), default: []].append(t) }
            }
        }

        private func who(_ t: Track) -> String { Lists.nobody(t.artist) ? Lists.names(t.title).artist : t.artist }

        func find(_ e: ListEntry) -> Track? {
            if !e.path.isEmpty, !e.path.contains("://"), let same = files[Lists.fileName(e.path).lowercased()], same.count == 1 {
                // ("01.mp3" says nothing, so the title has to fit as well)
                let telling = Lists.stem(e.path).filter { $0.isLetter }.count > 5
                if telling || Lists.titleKey(same[0].title) == Lists.titleKey(e.title) { return same[0] }
            }
            guard !e.title.isEmpty else { return nil }
            let anyone = Lists.nobody(e.artist)
            let hits = (titles[Lists.titleKey(e.title)] ?? []).filter { anyone || Lists.sameArtist(who($0), e.artist) }
            guard let first = hits.first else { return nil }
            // with no artist to go by, a title that several people have is a guess
            if anyone && hits.contains(where: { !Lists.sameArtist(who($0), who(first)) }) { return nil }
            var best = first
            var most = -1
            for t in hits {
                var score = Lists.simple(t.title) == Lists.simple(e.title) ? 4 : 0
                if !e.album.isEmpty && Lists.simple(t.album) == Lists.simple(e.album) { score += 2 }
                if e.seconds > 0 && abs(Int(t.duration) - e.seconds) <= 3 { score += 1 }
                if score > most { (best, most) = (t, score) }
            }
            return best
        }
    }
}

extension Track {
    /// whether every word is somewhere in the title, artist or album
    func matches(_ query: String) -> Bool {
        let hay = "\(title) \(artist) \(album)"
        return query.split(separator: " ").allSatisfy { hay.localizedStandardContains(String($0)) }
    }

    /// the place in the album
    func comes(before other: Track) -> Bool {
        let a = disc ?? 1, b = other.disc ?? 1
        return a == b ? trackNo < other.trackNo : a < b
    }
}

extension Library {
    /// Who each song belongs to on the artists page: a song by several artists is listed under all of them.
    /// "A, B" may be two artists or one name with a comma ("Tyler, The Creator"), so it is only taken apart where one
    /// of the parts has songs of its own.
    static func byArtist(_ songs: [Track]) -> [String: [Track]] {
        let names: [[String]] = songs.map { t in
            let kept = t.artist.replacingOccurrences(of: "AC/DC", with: "AC\u{1}DC", options: .caseInsensitive)
            return kept.split(whereSeparator: { $0 == "/" || $0 == ";" })
                .map { $0.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "\u{1}", with: "/") }
                .filter { !$0.isEmpty }
        }
        var known = Set<String>()
        for list in names { for n in list where !n.contains(", ") { known.insert(n) } }
        var out: [String: [Track]] = [:]
        for (i, t) in songs.enumerated() {
            var seen = Set<String>()
            for n in names[i] {
                let parts = n.components(separatedBy: ", ").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                let split = parts.count > 1 && parts.contains { known.contains($0) }
                for p in split ? parts : [n] where seen.insert(p).inserted { out[p, default: []].append(t) }
            }
        }
        return out
    }

    /// A playlist with the same name gets the songs it does not have yet, so a file can be imported again.
    /// `nil` when there are no songs in the file.
    func importPlaylists(_ url: URL) async -> Imported? {
        let songs = local + remote
        let done: [(list: ListFile, hits: [String?])] = await Task.detached { () -> [(list: ListFile, hits: [String?])] in
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            // (anything larger is no playlist)
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
            guard size < 32 << 20, let data = try? Data(contentsOf: url) else { return [] }
            let finder = Lists.Finder(songs)
            return Lists.read(url.lastPathComponent, data).map { l in (list: l, hits: l.entries.map { finder.find($0)?.id }) }
        }.value
        if done.isEmpty { return nil }
        var result = Imported(names: [], found: 0, total: 0, missing: [])
        for (list, hits) in done {
            let at = playlists.firstIndex { $0.name == list.name }
            var ids = at.map { playlists[$0].tracks } ?? []
            var have = Set(ids)
            for case let id? in hits where have.insert(id).inserted { ids.append(id) }
            if let at {
                playlists[at].tracks = ids
            } else {
                playlists.append(Playlist(name: list.name.isEmpty ? "playlist" : list.name, tracks: ids))
            }
            result.names.append(list.name)
            result.total += hits.count
            for (e, hit) in zip(list.entries, hits) {
                if hit == nil { result.missing.append(e.label) } else { result.found += 1 }
            }
        }
        return result
    }

    /// `ids` are the songs of the playlist in their new order; ones that are not there at the moment keep their places
    func reorder(_ playlist: UUID, _ ids: [String]) {
        guard let i = playlists.firstIndex(where: { $0.id == playlist }) else { return }
        let moved = Set(ids)
        var next = ids.makeIterator()
        playlists[i].tracks = playlists[i].tracks.map { moved.contains($0) ? next.next() ?? $0 : $0 }
    }
}

/// a playlist on its way to a file
struct ListDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.m3uPlaylist] }
    var text: String

    init(text: String) { self.text = text }

    init(configuration: ReadConfiguration) throws {
        text = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self)
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}

/// saves a list of songs as a playlist file
struct ExportButton: View {
    @EnvironmentObject var theme: Theme
    let title: String
    let tracks: [Track]
    @State private var open = false
    @State private var document = ListDocument(text: "")

    var body: some View {
        Button {
            document = ListDocument(text: Lists.write(title, tracks))
            open = true
        } label: {
            Text("export...").font(theme.font(12)).padding(.horizontal, 8).frame(height: 30)
                .background(theme.card, in: RoundedRectangle(cornerRadius: theme.rounding))
        }
        .buttonStyle(Press())
        .fileExporter(isPresented: $open, document: document, contentType: .m3uPlaylist, defaultFilename: fileName) { r in
            if case .success = r { Haptic.done() }
        }
    }

    private var fileName: String { title.replacingOccurrences(of: "/", with: "_") + ".m3u8" }
}

/// picks a playlist file, imports it and shows what was found
struct PlaylistImporter: ViewModifier {
    @EnvironmentObject var library: Library
    @Binding var open: Bool
    @State private var imported: Imported? = nil
    @State private var nothing = false

    func body(content: Content) -> some View {
        content
            .fileImporter(isPresented: $open, allowedContentTypes: [.m3uPlaylist, .commaSeparatedText, .data]) { r in
                if case .success(let url) = r { read(url) }
            }
            .sheet(item: $imported) { ImportedView(done: $0) }
            .alert("there are no songs in that file", isPresented: $nothing) {
                Button("ok", role: .cancel) {}
            } message: {
                Text("it has to be a .m3u, .m3u8 or .csv")
            }
    }

    private func read(_ url: URL) {
        Task { @MainActor in
            imported = await library.importPlaylists(url)
            nothing = imported == nil
            if !nothing { Haptic.done() }
        }
    }
}

/// what was found of an imported playlist, and what was not
struct ImportedView: View {
    @EnvironmentObject var theme: Theme
    @Environment(\.dismiss) private var dismiss
    let done: Imported

    var body: some View {
        NavigationStack {
            List {
                Text("\(done.names.joined(separator: ", ")): \(done.found) of \(done.total) \(done.total == 1 ? "song" : "songs") found in your library.")
                    .listRowBackground(Color.clear)
                if !done.missing.isEmpty {
                    Section("not found") {
                        ForEach(Array(done.missing.enumerated()), id: \.offset) { _, name in
                            Text(name).listRowBackground(Color.clear)
                        }
                    }
                    Section {
                        Button("copy the list") {
                            UIPasteboard.general.string = done.missing.joined(separator: "\n")
                            Haptic.done()
                        }
                        Text("add those songs, then import the file again to fill the gaps.").font(theme.font(12)).foregroundStyle(theme.muted)
                    }
                    .listRowBackground(Color.clear)
                }
            }
            .scrollContentBackground(.hidden)
            .navigationTitle("playlist imported")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("close") { dismiss() } }
        }
        .foregroundStyle(theme.text)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(theme.background)
    }
}
