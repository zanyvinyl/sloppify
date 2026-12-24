import SwiftUI

/// Draws a button's icon: the picture from an icon pack when there is one, otherwise the system symbol.
struct Icon: View {
    @EnvironmentObject var theme: Theme
    let name: String
    let system: String
    var size: CGFloat = 22

    var body: some View {
        if let file = theme.data.icons?[name], let img = Theme.image(file) {
            // a one-colour icon takes the colour of the text around it, so it shows on dark and light alike
            Image(uiImage: img).renderingMode(PlainIcons.check(file, img) ? .template : .original)
                .resizable().scaledToFit().frame(width: size * 1.2, height: size * 1.2)
        } else {
            Image(systemName: system).font(.system(size: size))
        }
    }
}

struct SongInfoView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    let track: Track

    var body: some View {
        let s = library.stat(track.id)
        List {
            row("title", track.title)
            row("artist", track.artist)
            row("album", track.album)
            row("track", track.trackNo > 0 ? "\(track.trackNo)" : "")
            row("length", Scrubber.clock(track.duration))
            row("format", track.ext)
            row("where", track.isRemote ? "song server" : track.id)
            row("plays", "\(s.plays)")
            row("last played", s.last.map { $0.formatted(date: .abbreviated, time: .shortened) } ?? "never")
        }
        .scrollContentBackground(.hidden)
        .foregroundStyle(theme.text)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(theme.background)
    }

    @ViewBuilder private func row(_ name: String, _ value: String) -> some View {
        if !value.isEmpty { LabeledContent(name, value: value).listRowBackground(Color.clear) }
    }
}

/// Lyrics from scratch: type or paste the lines, play the song, tap as each line starts.
struct LyricMakerView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var text = ""
    @State private var lines: [String] = []
    @State private var times: [Double] = []
    @State private var stamping = false

    private var lrc: String {
        zip(times, lines).map { t, l in
            String(format: "[%02d:%05.2f]", Int(t) / 60, t.truncatingRemainder(dividingBy: 60)) + l
        }.joined(separator: "\n")
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                if !stamping {
                    Text("one line of lyrics per line").font(theme.font(13)).foregroundStyle(theme.muted)
                    TextEditor(text: $text).scrollContentBackground(.hidden).padding(8)
                        .background(theme.card, in: RoundedRectangle(cornerRadius: theme.rounding + 4))
                    Button("start timing") {
                        lines = text.components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                        if lines.isEmpty { return }
                        times = []
                        stamping = true
                        player.play(track, from: [track])
                        Haptic.done()
                    }
                    .buttonStyle(.borderedProminent)
                } else {
                    ScrollViewReader { proxy in
                        List(Array(lines.enumerated()), id: \.offset) { i, l in
                            HStack {
                                Text(i < times.count ? Scrubber.clock(times[i]) : "–").monospacedDigit().foregroundStyle(theme.muted)
                                Text(l).fontWeight(i == times.count ? .bold : .regular)
                            }
                            .listRowBackground(i == times.count ? theme.card : Color.clear)
                            .id(i)
                        }
                        .listStyle(.plain)
                        .onChange(of: times.count) { _, n in withAnimation { proxy.scrollTo(n, anchor: .center) } }
                    }
                    Scrubber(accent: theme.accent)
                    HStack(spacing: 24) {
                        Button("undo") {
                            if let last = times.popLast() { player.seek(max(last - 3, 0)) }
                            Haptic.tap()
                        }
                        Button { player.toggle() } label: { Image(systemName: player.playing ? "pause.fill" : "play.fill").font(.title) }
                        ShareLink("export .lrc", item: lrc)
                    }
                    if times.count < lines.count {
                        Button {
                            times.append(player.time)
                            Haptic.hold()
                        } label: {
                            Text("tap when this line starts").frame(maxWidth: .infinity, minHeight: 60)
                        }
                        .buttonStyle(.borderedProminent)
                    } else {
                        Button {
                            Lyrics.saveOwn(lrc, for: track)
                            player.lyrics = Lyrics.parse(lrc)
                            Haptic.done()
                            dismiss()
                        } label: {
                            Text("save").frame(maxWidth: .infinity, minHeight: 60)
                        }
                        .buttonStyle(.borderedProminent)
                    }
                }
            }
            .padding()
            .navigationTitle("lyrics maker")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("close") { dismiss() } }
            .background(theme.background)
        }
        .foregroundStyle(theme.text)
        .tint(theme.accent)
        .interactiveDismissDisabled(stamping)
    }
}

/// Tells single-colour icons (black on see-through, say) from colourful ones, which are left alone.
@MainActor
enum PlainIcons {
    private static var known: [String: Bool] = [:]

    static func check(_ file: String, _ image: UIImage) -> Bool {
        if let k = known[file] { return k }
        let plain = isPlain(image)
        known[file] = plain
        return plain
    }

    private static func isPlain(_ image: UIImage) -> Bool {
        let side = 32
        guard let cg = image.cgImage else { return false }
        var px = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = px.withUnsafeMutableBytes { p -> Bool in
            guard let c = CGContext(data: p.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            c.draw(cg, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        guard drawn else { return false }
        var seeThrough = 0
        var low = 255, high = 0
        for i in stride(from: 0, to: px.count, by: 4) {
            let a = Int(px[i + 3])
            if a < 40 {
                seeThrough += 1
                continue
            }
            if a < 200 { continue }
            let rgb = [Int(px[i]), Int(px[i + 1]), Int(px[i + 2])].map { min($0 * 255 / a, 255) }
            // any real colour means it is a colourful icon
            if rgb.max()! - rgb.min()! > 30 { return false }
            low = min(low, rgb[0])
            high = max(high, rgb[0])
        }
        // it needs a see-through background, and one shade (not a black and white drawing)
        return seeThrough > side * side / 20 && high - low < 90
    }
}
