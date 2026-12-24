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
    var montserrat = true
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

    func font(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        data.montserrat ? Font.custom("Montserrat-Regular", size: size).weight(weight) : Font.system(size: size, weight: weight)
    }

    func apply(_ preset: ThemeData) {
        var p = preset
        p.stickers = data.stickers
        p.icons = data.icons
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

    /// Reads a .zcfg made by the desktop app: colours, pictures and stickers carry over; window layout does not.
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
        t.montserrat = (p["font_path"] as? String ?? "@montserrat") == "@montserrat"
        t.dynamicAccent = p["dynamic_accent"] as? Bool ?? false
        t.background_image = picture(p["bg_path"])
        let fs = p["fs"] as? [String: Any]
        t.player_image = picture(fs?["bg_path"])
        t.dim = (fs?["bg_dim"] as? NSNumber)?.doubleValue ?? t.dim
        for (list, player) in [(p["stickers"], false), (fs?["stickers"], true)] {
            for s in list as? [[String: Any]] ?? [] where (s["kind"] as? String ?? "image") == "image" {
                let file = picture(s["path"])
                if file.isEmpty { continue }
                func n(_ k: String, _ d: Double) -> Double { (s[k] as? NSNumber)?.doubleValue ?? d }
                // desktop positions make no sense on a tall screen: keep them as a starting point, on screen
                t.stickers.append(Sticker(file: file, x: min(max(n("x", 0.8), 0.1), 0.9), y: min(max(n("y", 0.15), 0.1), 0.85),
                                          scale: min(max(n("scale", 1), 0.2), 2), rotation: n("rotation", 0), opacity: n("opacity", 1), player: player))
            }
        }
        let icons = (p["icons"] as? [String: String] ?? [:]).compactMapValues { v -> String? in
            let f = picture(v)
            return f.isEmpty ? nil : f
        }
        t.icons = icons.isEmpty ? data.icons : icons
        data = t
        return "imported \(t.name)"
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
