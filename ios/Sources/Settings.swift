import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct ProfileView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var lastfm: LastFM
    @EnvironmentObject var library: Library
    @State private var info: ProfileInfo?
    @State private var tab = LastFM.Tab.recent
    @State private var items: [ChartItem] = []
    @State private var loading = false
    /// where the list comes from, if it is not all that last.fm knows
    @State private var note = ""

    var body: some View {
        List {
            if lastfm.user.isEmpty {
                Text("add your last.fm username in settings to see your history and stats").foregroundStyle(theme.muted)
                    .listRowBackground(Color.clear)
            } else {
                HStack(spacing: 14) {
                    AsyncImage(url: info?.avatar) { $0.resizable().scaledToFill() } placeholder: { theme.card }
                        .frame(width: 72, height: 72).clipShape(Circle())
                    VStack(alignment: .leading, spacing: 3) {
                        Text(info?.name ?? lastfm.user).font(theme.font(22, .bold))
                        if let info, !info.scrobbles.isEmpty { Text("\(info.scrobbles) scrobbles").foregroundStyle(theme.muted) }
                        if let info, !info.since.isEmpty { Text("since \(info.since)").font(theme.font(12)).foregroundStyle(theme.muted) }
                    }
                }
                .listRowBackground(Color.clear)
                Picker("", selection: $tab) {
                    ForEach(LastFM.Tab.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .sensoryFeedback(.selection, trigger: tab)
                .listRowBackground(Color.clear)
                if loading {
                    ProgressView().frame(maxWidth: .infinity).listRowBackground(Color.clear)
                } else if items.isEmpty {
                    Text(tab == .recent ? "nothing played yet" : "nothing to show (the profile may be private)").foregroundStyle(theme.muted).listRowBackground(Color.clear)
                }
                if !loading, !items.isEmpty, !note.isEmpty {
                    Text(note).font(theme.font(12)).foregroundStyle(theme.muted).listRowBackground(Color.clear)
                }
                ForEach(items) { e in
                    HStack(spacing: 12) {
                        AsyncImage(url: e.image) { $0.resizable().scaledToFill() } placeholder: { theme.card }
                            .frame(width: 42, height: 42).clipShape(RoundedRectangle(cornerRadius: theme.rounding))
                        VStack(alignment: .leading) {
                            Text(e.name).lineLimit(1)
                            if !e.sub.isEmpty { Text(e.sub).font(theme.font(12)).foregroundStyle(theme.muted).lineLimit(1) }
                        }
                        Spacer()
                        Text(e.detail).font(theme.font(12)).foregroundStyle(theme.muted)
                    }
                    .listRowBackground(Color.clear)
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("profile")
        .refreshable { await load() }
        .task(id: lastfm.user + tab.rawValue) { await load() }
    }

    private func load() async {
        guard !lastfm.user.isEmpty else { return }
        loading = items.isEmpty
        if info == nil || info?.name.lowercased() != lastfm.user.lowercased() { info = await lastfm.profile() }
        let found = await lastfm.chart(tab)
        if !Task.isCancelled {
            if found.open && tab == .recent {
                items = library.lastPlayed.map { ChartItem(name: $0.track.title, sub: $0.track.artist, detail: $0.at.formatted(date: .abbreviated, time: .shortened)) }
                note = "last.fm did not send your latest songs, so these are the ones played in this app"
            } else {
                items = found.items
                note = found.open ? "from your public last.fm page: the favourites of all time, without play counts" : ""
            }
            loading = false
        }
    }
}

struct SettingsView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @EnvironmentObject var lastfm: LastFM
    @EnvironmentObject var player: Player
    @Environment(\.openURL) private var openURL
    @AppStorage("haptics") private var haptics = true
    @AppStorage("lyricsCard") private var island = false
    @AppStorage("lockLyrics") private var lockLyrics = true
    @AppStorage("animated") private var animated = true
    @AppStorage("gapless") private var gapless = true
    @AppStorage("groupSeamless") private var groupSeamless = true
    @State private var query = ""
    @State private var look = false
    @State private var equalizer = false
    @AppStorage("lockArt") private var lockArt = 0
    @State private var importing = false
    @State private var photo: PhotosPickerItem?
    @State private var photoFor = 0
    @State private var picking = false
    @State private var note = ""
    /// what the file picker is for: 0 theme, 1 icon pack, 2 font
    @State private var kind = 0

    /// search shows only the sections whose words match
    private func show(_ words: String) -> Bool {
        query.isEmpty || words.localizedCaseInsensitiveContains(query)
    }

    var body: some View {
        Form {
            if show("equalizer sound eq bass") {
                Section("sound") {
                    Button { equalizer = true } label: { Label("equalizer", systemImage: "slider.vertical.3") }
                }
                .listRowBackground(theme.card)
            }
            if show("theme appearance editor blur dim zcfg import colors accent font background preset cover") {
                Section("theme") {
                    Button {
                        Haptic.tap()
                        look = true
                    } label: {
                        Label("appearance editor (blur, darkness…)", systemImage: "slider.horizontal.3")
                    }
                    Picker("preset", selection: Binding(get: { theme.data.name }, set: { n in
                        if let p = Theme.presets.first(where: { $0.name == n }) {
                            theme.apply(p)
                            Haptic.tap()
                        }
                    })) {
                        ForEach(Theme.presets, id: \.name) { Text($0.name).tag($0.name) }
                        if !Theme.presets.contains(where: { $0.name == theme.data.name }) { Text(theme.data.name).tag(theme.data.name) }
                    }
                    Button("import a .zcfg") { kind = 0; importing = true }
                    Button("import a .zico icon pack") { kind = 1; importing = true }
                    if theme.data.icons != nil { Button("default icons", role: .destructive) { theme.data.icons = nil } }
                    color("accent", \.accent)
                    color("background", \.background)
                    color("bars", \.panel)
                    color("text", \.text)
                    color("secondary text", \.muted)
                    Toggle("colours from the album cover", isOn: $theme.data.dynamicAccent)
                    NavigationLink {
                        FontPickerView()
                    } label: {
                        LabeledContent("font", value: theme.fontName.isEmpty ? "system" : theme.fontName)
                    }
                    Button("import a font file") { kind = 2; importing = true }
                    Button("picture behind the main screens") { photoFor = 0; picking = true }
                    Button("picture behind the now playing screen") { photoFor = 1; picking = true }
                    if !theme.data.background_image.isEmpty || !theme.data.player_image.isEmpty {
                        Button("remove pictures", role: .destructive) {
                            theme.data.background_image = ""
                            theme.data.player_image = ""
                        }
                    }
                    if !note.isEmpty { Text(note).foregroundStyle(theme.muted) }
                }
                .listRowBackground(theme.card)
            }
            if show("stickers arrange add move") {
                Section("stickers") {
                    Button("add a sticker") { photoFor = 2; picking = true }
                    Button("add a sticker to the player") { photoFor = 3; picking = true }
                    Button(theme.arranging ? "done arranging" : "arrange stickers") { theme.arranging.toggle() }
                    Text("drag to move, pinch to resize, twist to rotate. player stickers are arranged on the player").font(theme.font(12)).foregroundStyle(theme.muted)
                }
                .listRowBackground(theme.card)
            }
            if show("song server address password connect") {
                Section("song server") {
                    TextField("address, like 192.168.1.20:8765", text: $library.server)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                    SecureField("password", text: $library.password)
                    Button("connect") {
                        library.disconnected = false
                        Task { await library.sync() }
                    }
                    if library.online { Button("disconnect", role: .destructive) { library.disconnect() } }
                    if !library.status.isEmpty { Text(library.status).foregroundStyle(theme.muted) }
                }
                .listRowBackground(theme.card)
            }
            if show("last.fm scrobble username api key secret sign in profile") {
                Section("last.fm") {
                    plain("username (enough for your profile)", $lastfm.user)
                    plain("api key (for scrobbling)", $lastfm.key)
                    SecureField("api secret", text: $lastfm.secret)
                    Button("1. approve on last.fm") { Task { if let u = await lastfm.signInURL() { openURL(u) } } }
                        .disabled(lastfm.key.isEmpty || lastfm.secret.isEmpty)
                    Button("2. finish signing in") { Task { await lastfm.finishSignIn() } }
                    Toggle("scrobble", isOn: $lastfm.scrobbling)
                    if !lastfm.message.isEmpty { Text(lastfm.message).foregroundStyle(theme.muted) }
                }
                .listRowBackground(theme.card)
            }
            if show("gapless gap groups haptic vibration dynamic island live activity animated cover lock screen") {
                Section("phone") {
                    Toggle("gapless playback", isOn: $gapless)
                    Toggle("no gap inside groups", isOn: $groupSeamless)
                    Toggle("haptics", isOn: $haptics)
                    Toggle("lyrics in the lock screen player", isOn: $lockLyrics).onChange(of: lockLyrics) { _, _ in player.refreshNowPlaying() }
                    Toggle("separate card and island (can freeze)", isOn: $island).onChange(of: island) { _, _ in player.island() }
                    Toggle("animated album covers", isOn: $animated)
                    Picker("lock screen cover", selection: $lockArt) {
                        Text("moving, full screen").tag(0)
                        Text("moving, small").tag(1)
                        Text("still").tag(2)
                    }
                    .onChange(of: lockArt) { _, _ in player.refreshNowPlaying() }
                }
                .listRowBackground(theme.card)
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle("settings")
        .sheet(isPresented: $look) { AppearanceView(forPlayer: false) }
        .sheet(isPresented: $equalizer) { EqualizerView() }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "search settings")
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data]) { r in
            if case .success(let u) = r {
                note = kind == 1 ? theme.importZico(u) : kind == 2 ? theme.importFont(u) : theme.importZcfg(u)
                Haptic.done()
            }
        }
        .photosPicker(isPresented: $picking, selection: $photo, matching: .images)
        .onChange(of: photo) { _, item in
            guard let item else { return }
            let kind = photoFor
            Task {
                if let bytes = try? await item.loadTransferable(type: Data.self), UIImage(data: bytes) != nil {
                    let file = theme.addPicture(bytes, name: "picture")
                    if kind == 0 {
                        theme.data.background_image = file
                    } else if kind == 1 {
                        theme.data.player_image = file
                    } else {
                        theme.data.stickers.append(Sticker(file: file, x: 0.5, y: 0.4, player: kind == 3))
                        theme.arranging = true
                    }
                    Haptic.done()
                }
                photo = nil
            }
        }
    }

    private func plain(_ label: String, _ value: Binding<String>) -> some View {
        TextField(label, text: value).textInputAutocapitalization(.never).autocorrectionDisabled()
    }

    private func color(_ label: String, _ key: WritableKeyPath<ThemeData, [Int]>) -> some View {
        ColorPicker(label, selection: Binding(
            get: { Theme.color(theme.data[keyPath: key]) },
            set: { c in
                var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
                UIColor(c).getRed(&r, green: &g, blue: &b, alpha: &a)
                theme.data[keyPath: key] = [r, g, b].map { Int(min(max($0, 0), 1) * 255) }
            }), supportsOpacity: false)
    }
}

struct FontPickerView: View {
    @EnvironmentObject var theme: Theme
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    var body: some View {
        let families = UIFont.familyNames.sorted().filter { query.isEmpty || $0.localizedCaseInsensitiveContains(query) }
        List {
            row("system", "").listRowBackground(Color.clear)
            row("Montserrat", "Montserrat-Regular")
            if let file = theme.data.fontFile, let own = Theme.register(file) { row("\(own) (yours)", own) }
            ForEach(families, id: \.self) { row($0, UIFont.fontNames(forFamilyName: $0).first ?? $0) }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "search fonts")
        .scrollContentBackground(.hidden)
        .background(Backdrop(image: theme.data.background_image))
        .navigationTitle("font")
    }

    private func row(_ label: String, _ name: String) -> some View {
        Button {
            theme.data.font = name
            Haptic.tap()
            dismiss()
        } label: {
            HStack {
                Text(label).font(name.isEmpty ? .system(size: 17) : .custom(name, size: 17))
                Spacer()
                if theme.fontName == name { Image(systemName: "checkmark") }
            }
        }
    }
}

/// A half-height sheet, so the screen behind it shows every change as the slider moves.
struct AppearanceView: View {
    @EnvironmentObject var theme: Theme
    let forPlayer: Bool

    var body: some View {
        Form {
            if forPlayer {
                Section("player") {
                    slider("background blur", \.playerBlur, 60, 0...80)
                    slider("moving cover blur", \.videoBlur, 0, 0...60)
                    slider("darkness", \.playerDim, theme.data.dim, 0...0.9)
                }
            } else {
                Section("background") {
                    Toggle("use the album cover", isOn: Binding(get: { theme.data.coverBackground ?? false }, set: { theme.data.coverBackground = $0 }))
                    slider("blur", \.blur, 0, 0...60)
                    LabeledContent("darkness") { Slider(value: $theme.data.dim, in: 0...0.9) }
                    Text("blur and darkness show on a background picture or the album cover").font(theme.font(12)).foregroundStyle(theme.muted)
                }
                Section("shape") {
                    slider("bottom bar", \.barOpacity, 0.92, 0...1)
                    LabeledContent("roundness") { Slider(value: $theme.data.rounding, in: 0...20) }
                }
            }
            Button("reset these") {
                if forPlayer {
                    theme.data.playerBlur = nil
                    theme.data.videoBlur = nil
                    theme.data.playerDim = nil
                } else {
                    theme.data.blur = nil
                    theme.data.coverBackground = nil
                    theme.data.barOpacity = nil
                    theme.data.dim = 0.45
                    theme.data.rounding = 6
                }
                Haptic.done()
            }
        }
        .scrollContentBackground(.hidden)
        .foregroundStyle(theme.text)
        .tint(theme.accent)
        .presentationDetents([.fraction(0.4), .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(.thinMaterial)
        .presentationBackgroundInteraction(.enabled(upThrough: .fraction(0.4)))
    }

    private func slider(_ label: String, _ key: WritableKeyPath<ThemeData, Double?>, _ fallback: Double, _ range: ClosedRange<Double>) -> some View {
        LabeledContent(label) {
            Slider(value: Binding(get: { theme.data[keyPath: key] ?? fallback }, set: { theme.data[keyPath: key] = $0 }), in: range)
        }
    }
}
