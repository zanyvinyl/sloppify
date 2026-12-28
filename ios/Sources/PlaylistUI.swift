import SwiftUI
import PhotosUI
import UIKit

/// playlist pictures live beside playlists.json
enum PlaylistArt {
    static func load(_ file: String?) -> UIImage? {
        guard let file, !file.isEmpty else { return nil }
        return UIImage(contentsOfFile: Store.support.appendingPathComponent(file).path)
    }

    /// the middle square of a chosen photo, small enough to draw quickly
    static func save(_ data: Data) -> String? {
        guard let src = UIImage(data: data), src.size.width > 0, src.size.height > 0 else { return nil }
        // a gif is kept as it is, so it goes on moving
        if data.starts(with: Array("GIF8".utf8)) {
            let file = "playlist_" + UUID().uuidString + ".gif"
            do { try data.write(to: Store.support.appendingPathComponent(file)) } catch { return nil }
            return file
        }
        let side: CGFloat = 800
        let k = side / min(src.size.width, src.size.height)
        let size = CGSize(width: src.size.width * k, height: src.size.height * k)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let out = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            src.draw(in: CGRect(x: (side - size.width) / 2, y: (side - size.height) / 2, width: size.width, height: size.height))
        }
        guard let jpeg = out.jpegData(compressionQuality: 0.9) else { return nil }
        // a new name each time, so the screen never keeps showing the old picture
        let file = "playlist_" + UUID().uuidString + ".jpg"
        do { try jpeg.write(to: Store.support.appendingPathComponent(file)) } catch { return nil }
        return file
    }
}

extension Library {
    func setImage(_ id: UUID, _ file: String?) {
        guard let i = playlists.firstIndex(where: { $0.id == id }) else { return }
        let old = playlists[i].image
        playlists[i].image = file
        forgetImage(old)
    }

    func deletePlaylist(_ id: UUID) {
        let old = playlists.first { $0.id == id }?.image
        playlists.removeAll { $0.id == id }
        forgetImage(old)
    }

    func rename(_ id: UUID, _ name: String) {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, let i = playlists.firstIndex(where: { $0.id == id }) else { return }
        playlists[i].name = name
    }

    private func forgetImage(_ file: String?) {
        guard let file, !file.isEmpty, !playlists.contains(where: { $0.image == file }) else { return }
        try? FileManager.default.removeItem(at: Store.support.appendingPathComponent(file))
    }
}

/// the picture, or the first letter on a colour, like the desktop app
struct PlaylistTile: View {
    @EnvironmentObject var theme: Theme
    let name: String
    let image: UIImage?
    let side: CGFloat
    var file: String? = nil

    /// the frames, when the picture is a gif (downloaded ones have no extension, so the content decides)
    private var film: Pictures.Film? {
        guard image != nil, let file, !file.isEmpty,
              let f = Pictures.film(at: Store.support.appendingPathComponent(file)), f.frames.count > 1 else { return nil }
        return f
    }

    private var tint: Color {
        let sum = name.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) % 360 }
        return Color(hue: Double(sum) / 360, saturation: 0.45, brightness: 0.55)
    }

    var body: some View {
        ZStack {
            if let film {
                Picture(film: film, fill: true)
            } else if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                tint
                Text(String(name.prefix(1)).uppercased()).font(theme.font(side * 0.45, .semibold)).foregroundStyle(.white.opacity(0.75))
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: theme.rounding))
    }
}

enum SongSort: String, CaseIterable {
    case original = "default", title, artist, album, duration, recent = "recently added"

    func apply(_ tracks: [Track]) -> [Track] {
        func text(_ a: String, _ b: String) -> Bool { a.localizedCaseInsensitiveCompare(b) == .orderedAscending }
        switch self {
        case .original: return tracks
        case .title: return tracks.sorted { text($0.title, $1.title) }
        case .artist: return tracks.sorted { text($0.artist, $1.artist) }
        case .album: return tracks.sorted { $0.album == $1.album ? $0.comes(before: $1) : text($0.album, $1.album) }
        case .duration: return tracks.sorted { $0.duration < $1.duration }
        case .recent:
            let added = Dictionary(tracks.map { t -> (String, Date) in
                let a = try? FileManager.default.attributesOfItem(atPath: t.file.path)
                return (t.id, a?[.creationDate] as? Date ?? .distantPast)
            }, uniquingKeysWith: { a, _ in a })
            return tracks.sorted { (added[$0.id] ?? .distantPast) > (added[$1.id] ?? .distantPast) }
        }
    }
}

/// a song list with the desktop app's header: picture, name, buttons, search and sort
struct TrackList: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @EnvironmentObject var library: Library
    @Environment(\.dismiss) private var dismiss
    let title: String
    let tracks: [Track]
    var playlist: UUID? = nil
    /// has a button to save it as a file (playlists always do)
    var exports = false

    @State private var query = ""
    @State private var sort = SongSort.original
    @State private var picture: UIImage?
    @State private var colour: Color?
    @State private var picking = false
    @State private var photo: PhotosPickerItem?
    @State private var renaming = false
    @State private var newName = ""
    @State private var deleting = false
    @State private var ordering = false

    private var list: Playlist? { library.playlists.first { $0.id == playlist } }
    private var accent: Color { colour ?? theme.accent }

    private var visible: [Track] {
        let found = query.isEmpty ? tracks : tracks.filter { $0.matches(query) }
        return sort.apply(found)
    }

    var body: some View {
        let shown = visible
        List {
            header(shown)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            ForEach(shown) { TrackRow(track: $0, list: shown, playlist: playlist) }
                .onMove(perform: ordering ? { move(shown, $0, $1) } : nil)
        }
        .environment(\.editMode, Binding.constant(ordering ? EditMode.active : EditMode.inactive))
        // the order of a search or a sorted list is not the playlist's own
        .onChange(of: query) { _, _ in ordering = false }
        .onChange(of: sort) { _, _ in ordering = false }
        .listStyle(.plain)
        .navigationTitle(playlist == nil ? title : "")
        .navigationBarTitleDisplayMode(playlist == nil ? .automatic : .inline)
        .scrollContentBackground(.hidden)
        .background(alignment: .top) {
            // the picture's colour washes down from the top
            if let colour {
                LinearGradient(colors: [colour.opacity(0.45), .clear], startPoint: .top, endPoint: .bottom)
                    .frame(height: 320)
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
            }
        }
        .background(Backdrop(image: theme.data.background_image))
        .task(id: list?.image) {
            picture = PlaylistArt.load(list?.image)
            colour = theme.data.dynamicAccent ? picture?.vivid.map { Color($0) } : nil
        }
        .photosPicker(isPresented: $picking, selection: $photo, matching: .images)
        .onChange(of: photo) { _, item in
            guard let item, let playlist else { return }
            photo = nil
            Task { @MainActor in
                if let data = try? await item.loadTransferable(type: Data.self), let file = PlaylistArt.save(data) {
                    library.setImage(playlist, file)
                    Haptic.done()
                }
            }
        }
        .alert("playlist name", isPresented: $renaming) {
            TextField("name", text: $newName)
            Button("save") { if let playlist { library.rename(playlist, newName) } }
            Button("cancel", role: .cancel) {}
        }
        .confirmationDialog("delete \(title)?", isPresented: $deleting, titleVisibility: .visible) {
            Button("delete playlist", role: .destructive) {
                if let playlist { library.deletePlaylist(playlist) }
                dismiss()
            }
        }
    }

    private func move(_ shown: [Track], _ from: IndexSet, _ to: Int) {
        guard let playlist else { return }
        var ids = shown.map(\.id)
        ids.move(fromOffsets: from, toOffset: to)
        library.reorder(playlist, ids)
        Haptic.tap()
    }

    private func header(_ shown: [Track]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if playlist != nil {
                HStack(spacing: 14) {
                    PlaylistTile(name: title, image: picture, side: 112, file: list?.image)
                        .onTapGesture { picking = true }
                    VStack(alignment: .leading, spacing: 6) {
                        Text(title).font(theme.font(22, .bold)).lineLimit(2)
                            .onTapGesture { newName = title; renaming = true }
                        Text("playlist · \(shown.count) \(shown.count == 1 ? "song" : "songs")")
                            .font(theme.font(13)).foregroundStyle(theme.muted)
                        HStack(spacing: 8) {
                            small("set image...") { picking = true }
                            if list?.image != nil {
                                small("remove image") { if let playlist { library.setImage(playlist, nil) } }
                            }
                        }
                    }
                }
            }
            HStack(spacing: 8) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass").foregroundStyle(theme.muted)
                    TextField("search", text: $query).autocorrectionDisabled().textInputAutocapitalization(.never)
                }
                .padding(.horizontal, 10).frame(height: 36)
                .background(theme.card, in: RoundedRectangle(cornerRadius: theme.rounding + 4))
                Menu {
                    Picker("sort", selection: $sort) {
                        ForEach(SongSort.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }
                } label: {
                    Text("sort: \(sort.rawValue)").font(theme.font(13)).lineLimit(1)
                        .padding(.horizontal, 10).frame(height: 36)
                        .background(theme.card, in: RoundedRectangle(cornerRadius: theme.rounding + 4))
                }
            }
            HStack(spacing: 14) {
                round("play", "play.fill", glyph: theme.background, fill: accent) {
                    if let f = shown.first { player.play(f, from: shown) }
                }
                round("shuffle", "shuffle", glyph: accent, fill: accent.opacity(0.22)) {
                    if let f = shown.randomElement() {
                        player.shuffle = true
                        player.play(f, from: shown)
                    }
                }
                Spacer()
                if playlist != nil && query.isEmpty && sort == .original && shown.count > 1 {
                    small(ordering ? "done" : "reorder") { withAnimation { ordering.toggle() } }
                }
                if playlist != nil || exports { ExportButton(title: title, tracks: tracks) }
                if playlist != nil {
                    // delete sits alone at the far end, away from the play buttons
                    Button { deleting = true } label: {
                        Icon(name: "trash", system: "trash", size: 18).foregroundStyle(theme.muted).frame(width: 44, height: 44)
                    }
                    .buttonStyle(Press())
                    .accessibilityLabel("delete playlist")
                }
            }
        }
        .padding(.vertical, 6)
    }

    private func round(_ name: String, _ system: String, glyph: Color, fill: Color, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Icon(name: name, system: system, size: 20).foregroundStyle(glyph)
                .frame(width: 52, height: 52).background(fill, in: Circle())
        }
        .buttonStyle(Press())
        .accessibilityLabel(name)
    }

    private func small(_ text: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(text).font(theme.font(12)).padding(.horizontal, 8).frame(height: 30)
                .background(theme.card, in: RoundedRectangle(cornerRadius: theme.rounding))
        }
        .buttonStyle(Press())
    }
}
