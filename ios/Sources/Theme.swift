import CoreText
import SwiftUI

/// A picture on top of the app. Positions are fractions of the screen, set by dragging on the phone.
struct Sticker: Codable, Identifiable, Equatable {
    var id = UUID()
    var file: String
    var x: Double = 0.8
    var y: Double = 0.15
    var scale: Double = 1
    var rotation: Double = 0
    var opacity: Double = 1
    /// on the now playing screen instead of the main screens
    var player = false
}

struct ThemeData: Codable, Equatable {
    var name = "default"
    var accent = [255, 146, 98]
    var background = [15, 15, 15]
    var panel = [12, 12, 12]
    var surface = [15, 15, 15]
    var text = [255, 255, 255]
    var muted = [179, 179, 179]
    var rounding: Double = 6
    /// nil = Montserrat, "" = the system font, otherwise a font's name
    var font: String? = nil
    // appearance editor (optional so themes saved earlier still load)
    var blur: Double? = nil
    var coverBackground: Bool? = nil
    var barOpacity: Double? = nil
    var playerBlur: Double? = nil
    var playerDim: Double? = nil
    var videoBlur: Double? = nil
    /// the file of an imported font, so it can be loaded again at the next launch
    var fontFile: String? = nil
    var dynamicAccent = false
    var background_image = ""
    var player_image = ""
    var dim: Double = 0.45
    var stickers: [Sticker] = []
    /// pictures from an icon pack, by the desktop app's icon names (optional so older saved themes load)
    var icons: [String: String]? = nil
}

@MainActor
final class Theme: ObservableObject {
    @Published var data: ThemeData = Store.load("theme.json", ThemeData()) { didSet { Store.save("theme.json", data) } }
    @Published var arranging = false

    static let presets: [ThemeData] = [
        ThemeData(),
        ThemeData(name: "midnight", accent: [140, 110, 255], background: [14, 14, 26], panel: [10, 10, 20], surface: [14, 14, 26], muted: [160, 160, 185]),
        ThemeData(name: "light", accent: [235, 100, 50], background: [250, 250, 250], panel: [240, 240, 240], surface: [250, 250, 250], text: [20, 20, 24], muted: [105, 105, 112]),
    ]

    static var assets: URL { Store.make(Store.support.appendingPathComponent("theme_assets")) }

    static func color(_ c: [Int]) -> Color {
        c.count >= 3 ? Color(red: Double(c[0]) / 255, green: Double(c[1]) / 255, blue: Double(c[2]) / 255) : .gray
    }

    static func image(_ file: String) -> UIImage? {
        file.isEmpty ? nil : UIImage(contentsOfFile: assets.appendingPathComponent(file).path)
    }

    var accent: Color { Self.color(data.accent) }
    var background: Color { Self.color(data.background) }
    var panel: Color { Self.color(data.panel) }
    var surface: Color { Self.color(data.surface) }
    var text: Color { Self.color(data.text) }
    var muted: Color { Self.color(data.muted) }
    var card: Color { text.opacity(0.07) }
    var rounding: CGFloat { CGFloat(data.rounding) }
    var dark: Bool {
        let b = data.background
        return (b[0] * 299 + b[1] * 587 + b[2] * 114) / 1000 < 128
    }

    var fontName: String { data.font ?? "Montserrat-Regular" }

    func font(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        fontName.isEmpty ? Font.system(size: size, weight: weight) : Font.custom(fontName, size: size).weight(weight)
    }

    /// makes a font file usable and returns its name
    static func register(_ file: String) -> String? {
        let url = assets.appendingPathComponent(file)
        guard let provider = CGDataProvider(url: url as CFURL), let font = CGFont(provider), let name = font.postScriptName as String? else { return nil }
        // fails harmlessly when it is already loaded
        CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        return name
    }

    private func useFont(_ bytes: Data, name: String, in t: inout ThemeData) -> Bool {
        let file = addPicture(bytes, name: name)
        guard let font = Self.register(file) else { return false }
        t.font = font
        t.fontFile = file
        return true
    }

    func importFont(_ url: URL) -> String {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        var t = data
        guard let bytes = try? Data(contentsOf: url), useFont(bytes, name: url.lastPathComponent, in: &t) else { return "that is not a font iOS can use (try .ttf or .otf)" }
        data = t
        return "using \(t.font ?? "")"
    }

    /// the navigation titles do not follow the environment font
    func styleTitles() {
        let bar = UINavigationBar.appearance()
        if let big = UIFont(name: fontName, size: 32), let small = UIFont(name: fontName, size: 17) {
            bar.largeTitleTextAttributes = [.font: big]
            bar.titleTextAttributes = [.font: small]
        } else {
            bar.largeTitleTextAttributes = nil
            bar.titleTextAttributes = nil
        }
    }

    init() {
        if let file = data.fontFile { _ = Self.register(file) }
        styleTitles()
    }

    func apply(_ preset: ThemeData) {
        var p = preset
        p.stickers = data.stickers
        p.icons = data.icons
        p.font = data.font
        p.fontFile = data.fontFile
        data = p
    }

    func addPicture(_ bytes: Data, name: String) -> String {
        let file = UUID().uuidString.prefix(8) + "_" + name
        try? bytes.write(to: Self.assets.appendingPathComponent(String(file)))
        return String(file)
    }

    /// Reads a .zico icon pack: the pictures under icons/, named after the button they replace.
    func importZico(_ url: URL) -> String {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let raw = try? Data(contentsOf: url) else { return "cannot read that file" }
        let files = Zip.entries(raw)
        guard files["pack.json"] != nil else { return "not an icon pack" }
        var icons: [String: String] = [:]
        for (name, bytes) in files where name.hasPrefix("icons/") && UIImage(data: bytes) != nil {
            let file = (name as NSString).lastPathComponent
            icons[(file as NSString).deletingPathExtension] = addPicture(bytes, name: file)
        }
        data.icons = icons
        return "imported \(icons.count) icons"
    }

    /// Reads a .zcfg made by the desktop app: colours, fonts, icons and pictures carry over; window layout and stickers do not.
    func importZcfg(_ url: URL) -> String {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let raw = try? Data(contentsOf: url) else { return "cannot read that file" }
        let files = Zip.entries(raw)
        guard let json = files["profile.json"], let p = (try? JSONSerialization.jsonObject(with: json)) as? [String: Any] else {
            return "not a sloppify profile"
        }
        var t = ThemeData()
        func rgb(_ k: String, _ fallback: [Int]) -> [Int] {
            let v = (p[k] as? [NSNumber])?.map(\.intValue) ?? []
            return v.count == 3 ? v : fallback
        }
        func picture(_ path: Any?) -> String {
            guard let s = path as? String, s.hasPrefix("@"), let bytes = files[String(s.dropFirst())], UIImage(data: bytes) != nil else { return "" }
            return addPicture(bytes, name: (s as NSString).lastPathComponent)
        }
        t.name = p["name"] as? String ?? "imported"
        t.accent = rgb("accent", t.accent)
        t.background = rgb("background", t.background)
        t.panel = rgb("panel", t.panel)
        t.surface = rgb("surface", t.surface)
        t.text = rgb("text", t.text)
        t.muted = rgb("muted", t.muted)
        t.rounding = (p["rounding"] as? NSNumber)?.doubleValue ?? t.rounding
        let path = p["font_path"] as? String ?? "@montserrat"
        var note = ""
        if path == "" || path == "@builtin" {
            t.font = ""
        } else if path != "@montserrat" {
            // a custom font travels inside the .zcfg
            let ok = files[String(path.dropFirst())].map { useFont($0, name: (path as NSString).lastPathComponent, in: &t) } ?? false
            if !ok { note = " (its font could not be loaded)" }
        }
        t.dynamicAccent = p["dynamic_accent"] as? Bool ?? false
        t.background_image = picture(p["bg_path"])
        let fs = p["fs"] as? [String: Any]
        t.player_image = picture(fs?["bg_path"])
        func number(_ d: [String: Any]?, _ k: String) -> Double? { (d?[k] as? NSNumber)?.doubleValue }
        t.dim = number(p, "bg_dim") ?? t.dim
        t.blur = number(p, "bg_blur").map { min(max($0, 0), 60) }
        t.coverBackground = p["bg_cover"] as? Bool
        t.playerDim = number(fs, "bg_dim")
        t.playerBlur = number(fs, "bg_blur").map { min(max($0, 0), 80) }
        t.videoBlur = number(fs, "anim_blur").map { min(max($0, 0), 60) }
        let icons = (p["icons"] as? [String: String] ?? [:]).compactMapValues { v -> String? in
            let f = picture(v)
            return f.isEmpty ? nil : f
        }
        t.icons = icons.isEmpty ? data.icons : icons
        data = t
        return "imported \(t.name)" + note
    }
}

/// Stickers sit over a screen. In arrange mode they can be dragged, pinched, rotated and removed.
struct StickerLayer: View {
    @EnvironmentObject var theme: Theme
    let player: Bool

    var body: some View {
        GeometryReader { g in
            ForEach(theme.data.stickers.filter { $0.player == player }) { s in
                StickerView(sticker: s, size: g.size)
            }
        }
        .allowsHitTesting(theme.arranging)
    }
}

private struct StickerView: View {
    @EnvironmentObject var theme: Theme
    let sticker: Sticker
    let size: CGSize
    @State private var drag = CGSize.zero
    @State private var zoom: CGFloat = 1
    @State private var turn = Angle.zero

    var body: some View {
        if let img = Theme.image(sticker.file) {
            let w = min(size.width, size.height) * 0.3 * sticker.scale * zoom
            Image(uiImage: img)
                .resizable()
                .scaledToFit()
                .frame(width: w)
                .opacity(sticker.opacity)
                .rotationEffect(.degrees(sticker.rotation) + turn)
                .overlay(alignment: .topTrailing) {
                    if theme.arranging {
                        Button {
                            theme.data.stickers.removeAll { $0.id == sticker.id }
                        } label: {
                            Image(systemName: "xmark.circle.fill").font(.title2).foregroundStyle(.white, .red)
                        }
                    }
                }
                .position(x: sticker.x * size.width + drag.width, y: sticker.y * size.height + drag.height)
                .gesture(
                    DragGesture()
                        .onChanged { drag = $0.translation }
                        .onEnded { v in
                            change { s in
                                s.x = min(max(s.x + v.translation.width / size.width, 0), 1)
                                s.y = min(max(s.y + v.translation.height / size.height, 0), 1)
                            }
                            drag = .zero
                            Haptic.tap()
                        }
                        .simultaneously(with: MagnifyGesture().onChanged { zoom = $0.magnification }.onEnded { v in
                            change { $0.scale = min(max($0.scale * v.magnification, 0.2), 4) }
                            zoom = 1
                        })
                        .simultaneously(with: RotateGesture().onChanged { turn = $0.rotation }.onEnded { v in
                            change { $0.rotation += v.rotation.degrees }
                            turn = .zero
                        })
                )
        }
    }

    private func change(_ f: (inout Sticker) -> Void) {
        if let i = theme.data.stickers.firstIndex(where: { $0.id == sticker.id }) { f(&theme.data.stickers[i]) }
    }
}
