import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct ProfileView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var lastfm: LastFM
    @State private var info: ProfileInfo?
    @State private var tab = LastFM.Tab.recent
    @State private var items: [ChartItem] = []
    @State private var loading = false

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
                    Text("nothing to show (the profile may be private)").foregroundStyle(theme.muted).listRowBackground(Color.clear)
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
            items = found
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
    @AppStorage("island") private var island = true
    @AppStorage("animated") private var animated = true
    @State private var query = ""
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
            if show("theme zcfg import colors accent font background preset cover") {
                Section("theme") {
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
                    Button("background picture") { photoFor = 0; picking = true }
                    Button("player picture") { photoFor = 1; picking = true }
                    if !theme.data.background_image.isEmpty || !theme.data.player_image.isEmpty {
                        Button("remove pictures", role: .destructive) {
                            theme.data.background_image = ""
                            theme.data.player_image = ""
                        }
                    }
                    if !note.isEmpty { Text(note).foregroundStyle(theme.muted) }
                }
            }
            if show("stickers arrange add move") {
                Section("stickers") {
                    Button("add a sticker") { photoFor = 2; picking = true }
                    Button("add a sticker to the player") { photoFor = 3; picking = true }
                    Button(theme.arranging ? "done arranging" : "arrange stickers") { theme.arranging.toggle() }
                    Text("drag to move, pinch to resize, twist to rotate. player stickers are arranged on the player").font(theme.font(12)).foregroundStyle(theme.muted)
                }
            }
            if show("song server address password connect") {
                Section("song server") {
                    TextField("address, like 192.168.1.20:7878", text: $library.server)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                    SecureField("password", text: $library.password)
                    Button("connect") { Task { await library.sync() } }
                    if !library.status.isEmpty { Text(library.status).foregroundStyle(theme.muted) }
                }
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
            }
            if show("haptic vibration dynamic island live activity animated cover lock screen") {
                Section("phone") {
                    Toggle("haptics", isOn: $haptics)
                    Toggle("Dynamic Island and lyrics card", isOn: $island).onChange(of: island) { _, _ in player.island() }
                    Toggle("animated album covers", isOn: $animated)
                }
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle("settings")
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
            row("system", "")
            row("Montserrat", "Montserrat-Regular")
            if let file = theme.data.fontFile, let own = Theme.register(file) { row("\(own) (yours)", own) }
            ForEach(families, id: \.self) { row($0, UIFont.fontNames(forFamilyName: $0).first ?? $0) }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "search fonts")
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
