import SwiftUI
import PhotosUI
import UniformTypeIdentifiers

enum Tab: String, CaseIterable {
    case library, search, playlists, profile, settings
    var icon: String {
        switch self {
        case .library: "square.stack.fill"
        case .search: "magnifyingglass"
        case .playlists: "music.note.list"
        case .profile: "person.crop.circle"
        case .settings: "gearshape.fill"
        }
    }
}

struct RootView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @State private var tab = Tab.library
    @State private var showPlayer = false
    @State private var typing = false

    var body: some View {
        // the bar takes its own space under the pages: an inset did not reach the lists inside them
        VStack(spacing: 0) {
        ZStack {
            // every tab stays alive so scroll positions and searches are kept
            ForEach(Tab.allCases, id: \.self) { t in
                NavigationStack {
                    screen(t)
                        .scrollContentBackground(.hidden)
                        .background(Backdrop(image: theme.data.background_image))
                }
                // titles only pick up a new font when their bar is rebuilt
                .id(t == .settings ? "" : theme.fontName)
                .opacity(tab == t ? 1 : 0)
                .offset(y: tab == t ? 0 : 12)
                .allowsHitTesting(tab == t)
                .accessibilityHidden(tab != t)
            }
        }
        .animation(.easeOut(duration: 0.22), value: tab)
        .onChange(of: theme.fontName) { _, _ in theme.styleTitles() }
        if !typing { bottom.padding(.top, 4) }
        }
        .background(Backdrop(image: theme.data.background_image))
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in typing = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in typing = false }
        .overlay { StickerLayer(player: false).ignoresSafeArea() }
        .tint(theme.accent)
        .foregroundStyle(theme.text)
        .font(theme.font(16))
        .preferredColorScheme(theme.dark ? .dark : .light)
        .fullScreenCover(isPresented: $showPlayer) { NowPlayingView() }
    }

    @ViewBuilder private func screen(_ t: Tab) -> some View {
        switch t {
        case .library: LibraryView()
        case .search: SearchView()
        case .playlists: PlaylistsView()
        case .profile: ProfileView()
        case .settings: SettingsView()
        }
    }

    private var bottom: some View {
        VStack(spacing: 6) {
            if theme.arranging {
                Button("done arranging") {
                    theme.arranging = false
                    Haptic.done()
                }
                .buttonStyle(.borderedProminent)
            }
            if player.current != nil {
                MiniPlayer { showPlayer = true }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            HStack {
                ForEach(Tab.allCases, id: \.self) { t in
                    Button {
                        tab = t
                    } label: {
                        VStack(spacing: 3) {
                            Image(systemName: t.icon).font(.system(size: 20))
                            Text(t.rawValue).font(theme.font(10))
                        }
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .foregroundStyle(tab == t ? theme.accent : theme.muted)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(Press())
                }
            }
            .padding(.top, 6)
            .background(theme.panel.opacity(theme.data.barOpacity ?? 0.92), ignoresSafeAreaEdges: .bottom)
        }
        .animation(.spring(response: 0.35, dampingFraction: 0.85), value: player.current != nil)
    }
}

struct Backdrop: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    let image: String
    var body: some View {
        ZStack {
            theme.background
            if let img = (theme.data.coverBackground == true ? player.cover : nil) ?? Theme.image(image) {
                Color.clear.overlay { Image(uiImage: img).resizable().scaledToFill() }
                    .blur(radius: theme.data.blur ?? 0, opaque: true)
                    .clipped()
                theme.background.opacity(theme.data.dim)
            }
        }
        .ignoresSafeArea()
    }
}

struct MiniPlayer: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    let open: () -> Void
    @State private var slide: CGFloat = 0

    var body: some View {
        HStack(spacing: 10) {
            CoverImage(image: player.cover, side: 44)
            VStack(alignment: .leading, spacing: 2) {
                Text(player.current?.title ?? "").font(theme.font(15, .semibold)).lineLimit(1)
                Text(player.loading ? "loading…" : player.current?.artist ?? "").font(theme.font(12)).foregroundStyle(theme.muted).lineLimit(1)
            }
            Spacer()
            Button { player.toggle() } label: { Icon(name: player.playing ? "pause" : "play", system: player.playing ? "pause.fill" : "play.fill").frame(width: 44, height: 44) }
                .buttonStyle(Press())
            Button { player.next() } label: { Icon(name: "next", system: "forward.fill", size: 20).frame(width: 44, height: 44) }
                .buttonStyle(Press())
        }
        .padding(8)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: theme.rounding + 6))
        .overlay(alignment: .bottomLeading) {
            ProgressLine(clock: player.clock, duration: player.duration, color: player.coverColor ?? theme.accent)
                .padding(.horizontal, 10)
        }
        .padding(.horizontal, 8)
        .offset(x: slide)
        .contentShape(Rectangle())
        .onTapGesture {
            Haptic.tap()
            open()
        }
        // swipe up opens it, swipe sideways changes song
        .gesture(
            DragGesture(minimumDistance: 20)
                .onChanged { v in if abs(v.translation.width) > abs(v.translation.height) { slide = v.translation.width / 3 } }
                .onEnded { v in
                    if v.translation.height < -30 && abs(v.translation.width) < 60 {
                        open()
                    } else if v.translation.width < -80 {
                        Haptic.tap()
                        player.next()
                    } else if v.translation.width > 80 {
                        Haptic.tap()
                        player.previous()
                    }
                    withAnimation(.spring) { slide = 0 }
                }
        )
    }
}

/// the thin line under the small player
private struct ProgressLine: View {
    @ObservedObject var clock: PlaybackClock
    let duration: Double
    let color: Color

    var body: some View {
        GeometryReader { g in
            Capsule().fill(color)
                .frame(width: g.size.width * min(clock.time / max(duration, 1), 1), height: 2)
                .frame(maxHeight: .infinity, alignment: .bottom)
        }
    }
}

struct CoverImage: View {
    @EnvironmentObject var theme: Theme
    let image: UIImage?
    let side: CGFloat
    var body: some View {
        ZStack {
            theme.card
            if let image {
                Image(uiImage: image).resizable().scaledToFill().transition(.opacity)
            } else {
                Image(systemName: "music.note").foregroundStyle(theme.muted)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: theme.rounding))
        .animation(.easeOut(duration: 0.25), value: image)
    }
}

struct TrackCover: View {
    @EnvironmentObject var library: Library
    let track: Track
    var side: CGFloat = 48
    @State var image: UIImage? // not private: the init is used from other files
    var body: some View {
        CoverImage(image: image, side: side).task(id: track.id) { image = await library.cover(track, side: side <= 64 ? 200 : 900) }
    }
}

/// Tap plays; holding brings the song's menu up from the bottom.
struct TrackRow: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @EnvironmentObject var player: Player
    let track: Track
    let list: [Track]
    var playlist: UUID? = nil
    @State private var menu = false
    @State private var pressed = false

    var body: some View {
        HStack(spacing: 12) {
            if let g = library.group(of: track.id) {
                // the little line that marks grouped songs
                Capsule().fill(library.groupColor(g)).frame(width: 3, height: 40).padding(.trailing, -6)
            }
            TrackCover(track: track)
            VStack(alignment: .leading, spacing: 2) {
                Text(track.title).font(theme.font(16, .medium)).lineLimit(1)
                    .foregroundStyle(player.current?.id == track.id ? theme.accent : theme.text)
                HStack(spacing: 4) {
                    if track.isRemote { Image(systemName: library.isDownloaded(track) ? "arrow.down.circle.fill" : "network").font(.caption2) }
                    Text(track.artist).lineLimit(1)
                }
                .font(theme.font(13)).foregroundStyle(theme.muted)
            }
            Spacer()
            Button {
                Haptic.tap()
                menu = true
            } label: {
                Image(systemName: "ellipsis").frame(width: 36, height: 44).foregroundStyle(theme.muted)
            }
            .buttonStyle(.borderless)
        }
        .contentShape(Rectangle())
        .scaleEffect(pressed ? 0.97 : 1)
        .animation(.spring(response: 0.25), value: pressed)
        .onTapGesture {
            Haptic.tap()
            player.play(track, from: list)
        }
        .onLongPressGesture(minimumDuration: 0.35) {
            Haptic.hold()
            menu = true
        } onPressingChanged: { pressed = $0 }
        .swipeActions(edge: .leading) {
            Button("play next") {
                player.playNext(track)
                Haptic.done()
            }
            .tint(theme.accent)
        }
        .listRowBackground(Color.clear)
        .sheet(isPresented: $menu) { TrackMenu(track: track, playlist: playlist) }
    }
}

struct MenuRow: View {
    let title: String
    let icon: String
    var role: ButtonRole? = nil
    let action: () -> Void
    var body: some View {
        Button(role: role) {
            Haptic.tap()
            action()
        } label: {
            Label(title, systemImage: icon).frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
        }
    }
}

struct TrackMenu: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @EnvironmentObject var library: Library
    @Environment(\.dismiss) var dismiss
    let track: Track
    var playlist: UUID? = nil
    @State var importing = false // not private: the init is used from other files
    @State var info = false
    @State var maker = false
    @State var editing = false
    @State var equalizer = false
    @State var grouping = false

    var body: some View {
        List {
            HStack(spacing: 12) {
                TrackCover(track: track, side: 56)
                VStack(alignment: .leading) {
                    Text(track.title).font(theme.font(17, .semibold))
                    Text([track.artist, track.album].filter { !$0.isEmpty }.joined(separator: " · ")).font(theme.font(13)).foregroundStyle(theme.muted)
                }
            }
            MenuRow(title: "play next", icon: "text.line.first.and.arrowtriangle.forward") { player.playNext(track); dismiss() }
            MenuRow(title: "add to queue", icon: "text.append") { player.addToQueue(track); dismiss() }
            Menu {
                ForEach(library.playlists) { p in
                    Button(p.name) {
                        if let i = library.playlists.firstIndex(where: { $0.id == p.id }), !library.playlists[i].tracks.contains(track.id) {
                            library.playlists[i].tracks.append(track.id)
                        }
                        Haptic.done()
                        dismiss()
                    }
                }
                Button("new playlist") {
                    library.playlists.append(Playlist(name: "playlist \(library.playlists.count + 1)", tracks: [track.id]))
                    Haptic.done()
                    dismiss()
                }
            } label: {
                Label("add to playlist", systemImage: "plus").frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
            }
            if let playlist {
                MenuRow(title: "remove from this playlist", icon: "minus.circle") {
                    if let i = library.playlists.firstIndex(where: { $0.id == playlist }) { library.playlists[i].tracks.removeAll { $0 == track.id } }
                    dismiss()
                }
            }
            MenuRow(title: library.group(of: track.id) == nil ? "group with other songs" : "edit group", icon: "link") { grouping = true }
            if let g = library.group(of: track.id) {
                MenuRow(title: "take out of group", icon: "minus.circle") { library.removeFromGroup(track.id) }
                Menu {
                    ForEach(Array(Library.groupPalette.enumerated()), id: \.offset) { i, c in
                        Button(c.name) { library.setGroupColor(g, i) }
                    }
                    Button("automatic color") { library.setGroupColor(g, nil) }
                } label: {
                    Label {
                        Text("group line color")
                    } icon: {
                        Circle().fill(library.groupColor(g)).frame(width: 16, height: 16)
                    }
                    .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                }
            }
            MenuRow(title: library.stat(track.id).liked ? "unlike" : "like", icon: library.stat(track.id).liked ? "heart.fill" : "heart") {
                library.change(track.id) { $0.liked.toggle() }
            }
            MenuRow(title: library.stat(track.id).hidden ? "private: on (not scrobbled)" : "private: off", icon: "eye.slash") {
                library.change(track.id) { $0.hidden.toggle() }
            }
            MenuRow(title: "song info", icon: "info.circle") { info = true }
            MenuRow(title: "edit details / match", icon: "pencil") { editing = true }
            MenuRow(title: "equalizer", icon: "slider.vertical.3") { equalizer = true }
            MenuRow(title: "make lyrics", icon: "pencil.and.list.clipboard") { maker = true }
            MenuRow(title: "use my own lyrics file", icon: "quote.bubble") { importing = true }
            if track.isRemote {
                MenuRow(title: "download for offline", icon: "arrow.down.circle") {
                    Task { await library.download(song: track) }
                    dismiss()
                }
            } else {
                ShareLink(item: track.file) { Label("share file", systemImage: "square.and.arrow.up") }
            }
            MenuRow(title: track.isRemote ? "remove download" : "delete from phone", icon: "trash", role: .destructive) {
                library.delete(track)
                dismiss()
            }
        }
        .scrollContentBackground(.hidden)
        .foregroundStyle(theme.text)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(theme.background)
        .sheet(isPresented: $info) { SongInfoView(track: track) }
        .sheet(isPresented: $grouping) { GroupPicker(track: track) }
        .sheet(isPresented: $editing) { EditSongView(track: track) }
        .sheet(isPresented: $equalizer) { EqualizerView() }
        .fullScreenCover(isPresented: $maker) { LyricMakerView(track: track) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data]) { r in
            if case .success(let u) = r {
                Lyrics.importFile(u, for: track)
                Haptic.done()
                dismiss()
            }
        }
    }
}

struct LibraryView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @State private var section = 0
    @State private var importing = false
    @State private var folder = false
    @State private var youtube = false

    var body: some View {
        VStack(spacing: 0) {
            Picker("", selection: $section) {
                Text("songs").tag(0)
                Text("albums").tag(1)
                Text("artists").tag(2)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal)
            .sensoryFeedback(.selection, trigger: section)
            if !library.status.isEmpty { Text(library.status).font(theme.font(12)).foregroundStyle(theme.muted).padding(.top, 4) }
            content
        }
        .navigationTitle("sloppify")
        .navigationDestination(isPresented: $youtube) { DownloadView() }
        .toolbar {
            Menu {
                Button("add song files") { folder = false; importing = true }
                Button("add a folder") { folder = true; importing = true }
                Button("youtube downloader") { youtube = true }
                Button("refresh") { Task { await library.scan(); await library.sync() } }
            } label: {
                Image(systemName: "plus")
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: folder ? [.folder] : [.audio], allowsMultipleSelection: !folder) { r in
            if case .success(let urls) = r { Task { await library.importFiles(urls) } }
        }
    }

    @ViewBuilder private var content: some View {
        let all = library.all
        if all.isEmpty {
            ContentUnavailableView("no songs yet", systemImage: "music.note", description: Text("tap + to add files, or set up your song server in settings"))
        } else if section == 0 {
            List(all) { TrackRow(track: $0, list: all) }
                .listStyle(.plain)
                .refreshable {
                    await library.scan()
                    await library.sync()
                }
        } else if section == 1 {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 14)], spacing: 16) {
                    ForEach(library.albums, id: \.name) { a in
                        NavigationLink {
                            TrackList(title: a.name, tracks: a.tracks)
                        } label: {
                            AlbumTile(name: a.name, artist: a.artist, track: a.tracks[0])
                        }
                        .buttonStyle(Press())
                    }
                }
                .padding()
            }
        } else {
            List(library.artists, id: \.name) { a in
                NavigationLink {
                    TrackList(title: a.name, tracks: a.tracks)
                } label: {
                    HStack(spacing: 12) {
                        TrackCover(track: a.tracks[0]).clipShape(Circle())
                        Text(a.name)
                    }
                }
                .listRowBackground(Color.clear)
            }
            .listStyle(.plain)
        }
    }
}

struct AlbumTile: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    let name: String
    let artist: String
    let track: Track
    @State private var image: UIImage?
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Color.clear.aspectRatio(1, contentMode: .fit)
                .overlay {
                    if let image { Image(uiImage: image).resizable().scaledToFill() } else { theme.card }
                }
                .clipShape(RoundedRectangle(cornerRadius: theme.rounding + 2))
            Text(name).font(theme.font(14, .semibold)).lineLimit(1)
            Text(artist).font(theme.font(12)).foregroundStyle(theme.muted).lineLimit(1)
        }
        .task(id: track.id) { image = await library.cover(track, side: 540) }
    }
}

struct SearchView: View {
    @EnvironmentObject var library: Library
    @State private var query = ""

    var body: some View {
        let q = query.trimmingCharacters(in: .whitespaces)
        let hits = q.isEmpty ? [] : library.all.filter { $0.matches(q) }
        List(hits) { TrackRow(track: $0, list: hits) }
            .listStyle(.plain)
            .scrollDismissesKeyboard(.immediately)
            .overlay {
                if hits.isEmpty { ContentUnavailableView(q.isEmpty ? "search your songs" : "nothing found", systemImage: "magnifyingglass") }
            }
            .navigationTitle("search")
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "songs, artists, albums")
    }
}

struct PlaylistsView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @State private var naming = false
    @State private var name = ""
    @State private var renaming: UUID?
    @State private var picking = false
    @State private var picturing: UUID?
    @State private var importing = false
    @State private var photo: PhotosPickerItem?

    var body: some View {
        List {
            NavigationLink { TrackList(title: "liked", tracks: library.liked, exports: true) } label: { Label("liked", systemImage: "heart.fill") }
                .listRowBackground(Color.clear)
            NavigationLink { TrackList(title: "most played", tracks: library.mostPlayed) } label: { Label("most played", systemImage: "chart.bar.fill") }
                .listRowBackground(Color.clear)
            NavigationLink { DownloadView() } label: { Label("youtube downloader", systemImage: "arrow.down.circle") }
                .listRowBackground(Color.clear)
            ForEach(library.playlists) { p in
                NavigationLink {
                    PlaylistDetail(id: p.id)
                } label: {
                    HStack(spacing: 10) {
                        PlaylistTile(name: p.name, image: PlaylistArt.load(p.image), side: 36, file: p.image)
                        Text(p.name)
                        Spacer()
                        Text("\(p.tracks.count)").foregroundStyle(theme.muted)
                    }
                }
                .contextMenu {
                    Button("rename") { renaming = p.id; name = p.name; naming = true }
                    Button("set image...") { picturing = p.id; picking = true }
                    if p.image != nil { Button("remove image") { library.setImage(p.id, nil) } }
                    Divider()
                    Button("delete playlist", role: .destructive) { library.deletePlaylist(p.id) }
                }
                .listRowBackground(Color.clear)
            }
            .onDelete { rows in rows.map { library.playlists[$0].id }.forEach { library.deletePlaylist($0) } }
            if !library.serverLists.isEmpty {
                Section("on the server") {
                    ForEach(library.serverLists) { l in
                        Button {
                            Haptic.tap()
                            Task { await library.download(l) }
                        } label: {
                            HStack {
                                Label(l.name, systemImage: "arrow.down.circle")
                                Spacer()
                                Text("\(l.songs.count)").foregroundStyle(theme.muted)
                            }
                        }
                        .disabled(library.busy)
                        .listRowBackground(Color.clear)
                    }
                    if !library.status.isEmpty { Text(library.status).font(theme.font(12)).foregroundStyle(theme.muted).listRowBackground(Color.clear) }
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("playlists")
        .photosPicker(isPresented: $picking, selection: $photo, matching: .images)
        .onChange(of: photo) { _, item in
            guard let item, let id = picturing else { return }
            photo = nil
            Task { @MainActor in
                if let data = try? await item.loadTransferable(type: Data.self), let file = PlaylistArt.save(data) {
                    library.setImage(id, file)
                    Haptic.done()
                }
            }
        }
        .task { if !library.server.isEmpty { await library.loadServerLists() } }
        .refreshable { await library.loadServerLists() }
        .toolbar {
            Menu {
                Button("new playlist") { renaming = nil; name = ""; naming = true }
                Button("import a playlist file") { importing = true }
            } label: {
                Image(systemName: "plus")
            }
        }
        .modifier(PlaylistImporter(open: $importing))
        .alert("playlist name", isPresented: $naming) {
            TextField("name", text: $name)
            Button("save") {
                let n = name.isEmpty ? "playlist" : name
                if let renaming, let i = library.playlists.firstIndex(where: { $0.id == renaming }) {
                    library.playlists[i].name = n
                } else {
                    library.playlists.append(Playlist(name: n))
                }
            }
            Button("cancel", role: .cancel) {}
        }
    }
}

struct PlaylistDetail: View {
    @EnvironmentObject var library: Library
    let id: UUID
    var body: some View {
        let p = library.playlists.first { $0.id == id }
        TrackList(title: p?.name ?? "", tracks: (p?.tracks ?? []).compactMap { library.track($0) }, playlist: id)
    }
}
