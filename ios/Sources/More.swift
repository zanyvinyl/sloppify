import ImageIO
import SwiftUI

// MARK: equalizer

struct EqualizerView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @AppStorage("eq.on") private var on = false
    @State private var gains = Equalizer.gains.map { Double($0) }
    private let names = ["60", "150", "400", "1k", "2.4k", "15k"]

    var body: some View {
        Form {
            Toggle("equalizer", isOn: $on).onChange(of: on) { _, _ in player.applyEqualizer() }
            Menu("presets") {
                ForEach(Equalizer.presets, id: \.0) { name, values in
                    Button(name) {
                        gains = values
                        on = true
                        save()
                        Haptic.tap()
                    }
                }
            }
            ForEach(0..<6, id: \.self) { i in
                HStack {
                    Text(names[i]).font(theme.font(13)).frame(width: 40, alignment: .leading)
                    Slider(value: Binding(get: { gains[i] }, set: { gains[i] = $0; save() }), in: -12...12, step: 0.5)
                    Text(String(format: "%+.1f", gains[i])).font(.caption.monospacedDigit()).frame(width: 44, alignment: .trailing)
                }
                .disabled(!on)
            }
        }
        .scrollContentBackground(.hidden)
        .foregroundStyle(theme.text)
        .tint(theme.accent)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(theme.background)
    }

    private func save() {
        UserDefaults.standard.set(gains, forKey: "eq.gains")
        player.applyEqualizer()
    }
}

// MARK: pictures that may move (gif)

@MainActor
enum Pictures {
    struct Film {
        var frames: [UIImage]
        /// when each frame ends, in seconds
        var ends: [Double]
    }
    private static var known: [String: Film] = [:]

    static func film(_ file: String) -> Film? {
        file.isEmpty ? nil : film(at: Theme.assets.appendingPathComponent(file))
    }

    static func film(at url: URL) -> Film? {
        if let f = known[url.path] { return f }
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        var out = Film(frames: [], ends: [])
        var total = 0.0
        let small = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 600,
                     kCGImageSourceCreateThumbnailWithTransform: true] as CFDictionary
        for i in 0..<min(CGImageSourceGetCount(source), 200) {
            guard let cg = CGImageSourceCreateThumbnailAtIndex(source, i, small) else { continue }
            let p = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any]
            let gif = p?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
            let delay = gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double ?? gif?[kCGImagePropertyGIFDelayTime] as? Double ?? 0.1
            total += delay > 0.011 ? delay : 0.1
            out.frames.append(UIImage(cgImage: cg))
            out.ends.append(total)
        }
        if out.frames.isEmpty { return nil }
        known[url.path] = out
        return out
    }
}

/// a theme picture, playing if it is a gif
struct Picture: View {
    let film: Pictures.Film
    var template = false
    var fill = false

    var body: some View {
        if film.frames.count == 1 {
            frame(film.frames[0])
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 30)) { context in
                let t = context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: film.ends.last ?? 1)
                frame(film.frames[film.ends.firstIndex { $0 > t } ?? 0])
            }
        }
    }

    private func frame(_ image: UIImage) -> some View {
        Image(uiImage: image).renderingMode(template ? .template : .original).resizable().aspectRatio(contentMode: fill ? .fill : .fit)
    }
}

// MARK: word by word lyrics

/// lays words out like text, wrapping at the edge
struct Flow: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        place(proposal.width ?? 320, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let spots = place(bounds.width, subviews).spots
        for (view, p) in zip(subviews, spots) {
            view.place(at: CGPoint(x: bounds.minX + p.x, y: bounds.minY + p.y), proposal: ProposedViewSize(width: bounds.width, height: nil))
        }
    }

    private func place(_ width: CGFloat, _ views: Subviews) -> (size: CGSize, spots: [CGPoint]) {
        var x: CGFloat = 0, y: CGFloat = 0, row: CGFloat = 0
        var spots: [CGPoint] = []
        for v in views {
            let s = v.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x + s.width > width && x > 0 {
                x = 0
                y += row
                row = 0
            }
            spots.append(CGPoint(x: x, y: y))
            x += s.width
            row = max(row, s.height)
        }
        return (CGSize(width: width, height: y + row), spots)
    }
}

/// the line being sung: each word fills from left to right while it lasts
struct SweepLine: View {
    @EnvironmentObject var player: Player
    let line: LyricLine

    /// syllables that belong to one word stay together when wrapping
    private var groups: [[Word]] {
        var out: [[Word]] = []
        var glue = false
        for w in line.words {
            if glue, !out.isEmpty { out[out.count - 1].append(w) } else { out.append([w]) }
            glue = !w.text.hasSuffix(" ")
        }
        return out
    }

    /// lit up to `done`, with a soft edge that starts off the left and leaves off the right,
    /// so a word that has not begun is dim all over
    private static func sweep(_ done: Double) -> LinearGradient {
        let edge = done * 1.15
        let dim = Color.white.opacity(0.35)
        let stops: [Gradient.Stop] = done <= 0 ? [.init(color: dim, location: 0)]
            : done >= 1 ? [.init(color: .white, location: 0)]
            : [.init(color: .white, location: max(edge - 0.15, 0)), .init(color: dim, location: min(edge, 1))]
        return LinearGradient(stops: stops, startPoint: .leading, endPoint: .trailing)
    }

    var body: some View {
        TimelineView(.animation(paused: !player.playing)) { _ in
            let now = player.liveTime
            Flow {
                ForEach(Array(groups.enumerated()), id: \.offset) { _, group in
                    HStack(spacing: 0) {
                        ForEach(group, id: \.self) { w in
                            let done = min(max((now - w.t) / max(w.end - w.t, 0.05), 0), 1)
                            Text(w.text).foregroundStyle(Self.sweep(done))
                        }
                    }
                }
            }
        }
    }
}

// MARK: song details and last.fm matching

struct EditSongView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @EnvironmentObject var lastfm: LastFM
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var title = ""
    @State private var artist = ""
    @State private var album = ""
    @State private var cover: Data?
    @State private var matches: [ChartItem] = []
    @State private var searching = false

    var body: some View {
        NavigationStack {
            Form {
                Section("details") {
                    TextField("title", text: $title)
                    TextField("artist", text: $artist)
                    TextField("album", text: $album)
                    if let cover, let img = UIImage(data: cover) {
                        Image(uiImage: img).resizable().scaledToFit().frame(maxHeight: 140)
                    }
                }
                Section("match on last.fm") {
                    Button {
                        searching = true
                        Task {
                            matches = await LastFMWeb.search("\(artist) \(title)")
                            searching = false
                        }
                    } label: {
                        HStack {
                            Text("search")
                            Spacer()
                            if searching { ProgressView() }
                        }
                    }
                    ForEach(matches) { m in
                        Button {
                            pick(m)
                        } label: {
                            VStack(alignment: .leading) {
                                Text(m.name)
                                Text(m.sub).font(theme.font(12)).foregroundStyle(theme.muted)
                            }
                        }
                    }
                }
                Text("changes show in this app and in scrobbles; the file itself is not rewritten").font(theme.font(12)).foregroundStyle(theme.muted)
            }
            .navigationTitle("edit song")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("save") {
                        library.edit(track, title: title, artist: artist, album: album, cover: cover)
                        Haptic.done()
                        dismiss()
                    }
                    .disabled(title.isEmpty)
                }
            }
        }
        .tint(theme.accent)
        .onAppear {
            title = track.title
            artist = track.artist
            album = track.album
        }
    }

    private func pick(_ m: ChartItem) {
        Haptic.tap()
        title = m.name
        artist = m.sub
        searching = true
        Task {
            if let found = await lastfm.album(artist: m.sub, title: m.name) { album = found }
            if let d = await LastFMWeb.cover(artist: m.sub, album: album, title: m.name) { cover = d }
            searching = false
        }
    }
}
