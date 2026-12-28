import AVFoundation
import AVKit
import SwiftUI

/// the muted, endlessly looping cover video behind the player
struct LoopingVideo: UIViewRepresentable {
    let url: URL

    final class Screen: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        let player = AVQueuePlayer()
        var looper: AVPlayerLooper?
        var url: URL?

        func show(_ u: URL) {
            if url == u {
                player.play()
                return
            }
            url = u
            player.removeAllItems()
            player.isMuted = true
            player.preventsDisplaySleepDuringVideoPlayback = false
            player.allowsExternalPlayback = false
            looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: u))
            let l = layer as! AVPlayerLayer
            l.player = player
            l.videoGravity = .resizeAspectFill
            player.play()
        }
    }

    func makeUIView(context: Context) -> Screen { Screen() }
    func updateUIView(_ v: Screen, context: Context) { v.show(url) }
}

struct NowPlayingView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var pull: CGFloat = 0
    @State private var showLyrics = false
    @State private var showQueue = false
    @State private var menu = false
    @State private var look = false

    var accent: Color { theme.data.dynamicAccent ? player.coverColor ?? theme.accent : theme.accent }

    var body: some View {
        GeometryReader { g in
            let wide = g.size.width > g.size.height
            let tall = g.size.height > g.size.width
            let video = (tall ? player.animated.tall : nil) ?? player.animated.square
            ZStack {
                background(video: video, fill: video != nil && tall && player.animated.tall != nil)
                VStack(spacing: 14) {
                    Capsule().fill(.white.opacity(0.5)).frame(width: 40, height: 5).padding(.top, 8)
                    if wide {
                        HStack(spacing: 30) {
                            art(min(g.size.height * 0.7, g.size.width * 0.4), hidden: false)
                            VStack(spacing: 12) {
                                LyricsView(clock: player.clock, accent: accent)
                                controls
                            }
                        }
                    } else if showLyrics {
                        header
                        LyricsView(clock: player.clock, accent: accent)
                        controls
                    } else {
                        Spacer()
                        art(min(g.size.width - 48, g.size.height * 0.45), hidden: video != nil && player.animated.tall != nil)
                        Spacer()
                        controls
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 8)
                StickerLayer(player: true)
                if theme.arranging {
                    Button("done arranging") { theme.arranging = false }
                        .buttonStyle(.borderedProminent)
                        .frame(maxHeight: .infinity, alignment: .top)
                        .padding(.top, 20)
                }
            }
        }
        .foregroundStyle(.white)
        .tint(accent)
        .font(theme.font(16))
        .offset(y: pull)
        .presentationBackground(.clear)
        .animation(.spring(response: 0.4, dampingFraction: 0.85), value: showLyrics)
        // drag down to close, like the rest of the system
        .gesture(
            DragGesture(minimumDistance: 25)
                .onChanged { v in if v.translation.height > 0 && !theme.arranging { pull = v.translation.height } }
                .onEnded { v in
                    if pull > 120 {
                        Haptic.tap()
                        dismiss()
                    }
                    withAnimation(.spring) { pull = 0 }
                }
        )
        .sheet(isPresented: $showQueue) { QueueView() }
        .sheet(isPresented: $look) { AppearanceView(forPlayer: true) }
        .sheet(isPresented: $menu) { if let t = player.current { TrackMenu(track: t) } }
        .statusBarHidden(true)
    }

    @ViewBuilder private func background(video: URL?, fill: Bool) -> some View {
        ZStack {
            Color.black
            if let video, phase == .active {
                Color.clear.overlay { LoopingVideo(url: video) }.clipped()
                    .blur(radius: theme.data.videoBlur ?? (fill ? 0 : 40), opaque: true)
                    .id(video)
            } else if let img = Theme.image(theme.data.player_image) {
                Color.clear.overlay { Image(uiImage: img).resizable().scaledToFill() }
                    .blur(radius: theme.data.playerBlur ?? 0, opaque: true)
                    .clipped()
            } else if let img = player.cover {
                Color.clear.overlay { Image(uiImage: img).resizable().scaledToFill() }.blur(radius: theme.data.playerBlur ?? 60, opaque: true).clipped()
            }
            LinearGradient(colors: [.black.opacity(theme.data.playerDim ?? (fill ? 0.1 : theme.data.dim)), .black.opacity(0.75)], startPoint: .center, endPoint: .bottom)
            if !fill { Color.black.opacity(0.2) }
        }
        .ignoresSafeArea()
    }

    /// the big cover; left out when the moving artwork already fills the screen
    private func art(_ side: CGFloat, hidden: Bool) -> some View {
        CoverImage(image: player.cover, side: max(side, 100))
            .shadow(radius: 20)
            .scaleEffect(player.playing ? 1 : 0.85)
            .animation(.spring(response: 0.5, dampingFraction: 0.7), value: player.playing)
            .opacity(hidden ? 0 : 1)
    }

    private var header: some View {
        HStack(spacing: 12) {
            CoverImage(image: player.cover, side: 52)
            VStack(alignment: .leading) {
                Text(player.current?.title ?? "").font(theme.font(16, .semibold)).lineLimit(1)
                Text(player.current?.artist ?? "").font(theme.font(13)).opacity(0.7).lineLimit(1)
            }
            Spacer()
        }
    }

    private var controls: some View {
        VStack(spacing: 14) {
            if !showLyrics {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(player.current?.title ?? "").font(theme.font(22, .bold)).lineLimit(1)
                        Text(player.current?.artist ?? "").font(theme.font(17)).opacity(0.75).lineLimit(1)
                    }
                    Spacer()
                    Button { menu = true } label: { Image(systemName: "ellipsis.circle.fill").font(.title) }.buttonStyle(Press())
                }
            }
            Scrubber(clock: player.clock, accent: accent)
            if !player.error.isEmpty { Text(player.error).font(theme.font(12)).foregroundStyle(.red) }
            HStack {
                button("shuffle", "shuffle", 20, player.shuffle) { player.toggleShuffle() }
                Spacer()
                button("prev", "backward.fill", 30) { player.previous() }
                Spacer()
                Button { player.toggle() } label: {
                    Icon(name: player.playing ? "pause" : "play", system: player.playing ? "pause.fill" : "play.fill", size: 34)
                        .frame(width: 76, height: 76)
                        .background(.white.opacity(0.18), in: Circle())
                        .overlay { if player.loading { ProgressView().controlSize(.large) } }
                }
                .buttonStyle(Press())
                Spacer()
                button("next", "forward.fill", 30) { player.next() }
                Spacer()
                button(player.repeatMode == 2 ? "repeat_one" : "repeat", player.repeatMode == 2 ? "repeat.1" : "repeat", 20, player.repeatMode > 0) { player.repeatMode = (player.repeatMode + 1) % 3 }
            }
            HStack {
                button("lyrics", "quote.bubble", 20, showLyrics) { showLyrics.toggle() }
                Spacer()
                RoutePicker().frame(width: 44, height: 44)
                Spacer()
                sleepMenu
                Spacer()
                button("edit", "slider.horizontal.3", 20) { look = true }
                Spacer()
                button("queue", "list.bullet", 20) { showQueue = true }
            }
            .padding(.horizontal, 30)
        }
    }

    private var sleepMenu: some View {
        let on = player.sleepAt != nil || player.sleepAfterSong
        return Menu {
            if let at = player.sleepAt { Text("stops at \(at.formatted(date: .omitted, time: .shortened))") }
            if player.sleepAfterSong { Text("stops after this song") }
            ForEach([15, 30, 45, 60, 90], id: \.self) { m in
                Button("stop in \(m) minutes") { player.sleep(minutes: m) }
            }
            Button("stop after this song") { player.sleepAfterThisSong() }
            if on { Button("turn off", role: .destructive) { player.cancelSleep() } }
        } label: {
            Image(systemName: on ? "moon.zzz.fill" : "moon.zzz").font(.system(size: 20))
                .frame(width: 44, height: 44).foregroundStyle(on ? accent : .white)
        }
        .accessibilityLabel("sleep timer")
    }

    private func button(_ name: String, _ icon: String, _ size: CGFloat, _ lit: Bool = false, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Icon(name: name, system: icon, size: size).frame(width: 44, height: 44).foregroundStyle(lit ? accent : .white)
        }
        .buttonStyle(Press())
    }
}

/// the system's "where should this play" button (AirPlay, Bluetooth)
struct RoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = .white
        return v
    }
    func updateUIView(_ v: AVRoutePickerView, context: Context) {}
}

/// a bar that grows while you hold it, with a tick when you grab and let go
struct Scrubber: View {
    @EnvironmentObject var player: Player
    @ObservedObject var clock: PlaybackClock
    let accent: Color
    @State private var drag: Double?
    @State private var origin = 0.0

    var body: some View {
        let d = max(player.duration, 1)
        let at = drag ?? clock.time
        VStack(spacing: 4) {
            GeometryReader { g in
                ZStack(alignment: .leading) {
                    Capsule().fill(.white.opacity(0.25))
                    Capsule().fill(drag == nil ? .white.opacity(0.9) : accent).frame(width: g.size.width * min(at / d, 1))
                }
                .frame(height: drag == nil ? 6 : 14)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .highPriorityGesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { v in
                            if drag == nil {
                                Haptic.hold()
                                origin = player.time
                            }
                            drag = min(max(origin + v.translation.width / g.size.width * d, 0), d)
                        }
                        .onEnded { v in
                            // a plain tap jumps to that spot
                            var to = drag ?? player.time
                            if abs(v.translation.width) < 4 { to = min(max(v.location.x / g.size.width, 0), 1) * d }
                            player.seek(to)
                            drag = nil
                            Haptic.tap()
                        }
                )
            }
            .frame(height: 30)
            .animation(.spring(response: 0.25), value: drag == nil)
            HStack {
                Text(Self.clock(at))
                Spacer()
                Text("-" + Self.clock(d - at))
            }
            .font(.caption.monospacedDigit()).opacity(0.7)
        }
    }

    static func clock(_ s: Double) -> String {
        let v = Int(max(s, 0))
        return String(format: "%d:%02d", v / 60, v % 60)
    }
}

struct LyricsView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player
    @ObservedObject var clock: PlaybackClock
    let accent: Color

    var body: some View {
        if let l = player.lyrics, !l.lines.isEmpty {
            let now = l.index(at: clock.time)
            ScrollViewReader { proxy in
                ScrollView(showsIndicators: false) {
                    LazyVStack(alignment: .leading, spacing: 18) {
                        ForEach(Array(l.lines.enumerated()), id: \.offset) { i, line in
                            text(line, active: i == now)
                                .font(theme.font(l.synced ? 28 : 20, .bold))
                                .opacity(!l.synced || i == now ? 1 : 0.35)
                                .scaleEffect(i == now || !l.synced ? 1 : 0.95, anchor: .leading)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                                .onTapGesture {
                                    if l.synced {
                                        Haptic.tap()
                                        player.seek(line.t)
                                    }
                                }
                                .id(i)
                        }
                        Text(l.source).font(theme.font(11)).opacity(0.4)
                    }
                    .padding(.vertical, 40)
                    .animation(.spring(response: 0.45, dampingFraction: 0.85), value: now)
                }
                .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.08), .init(color: .black, location: 0.9), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
                .onChange(of: now) { _, n in
                    if let n { withAnimation(.spring(response: 0.6, dampingFraction: 0.9)) { proxy.scrollTo(n, anchor: .init(x: 0, y: 0.3)) } }
                }
                .onAppear { if let now { proxy.scrollTo(now, anchor: .init(x: 0, y: 0.3)) } }
            }
        } else {
            VStack {
                Spacer()
                Text("no lyrics").opacity(0.6)
                Spacer()
            }
            .frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder private func text(_ line: LyricLine, active: Bool) -> some View {
        if active && !line.words.isEmpty { SweepLine(line: line) } else { plain(line) }
    }

    private func plain(_ line: LyricLine) -> Text {
        return Text(line.text.isEmpty ? "♪" : line.text)
    }
}

struct QueueView: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var player: Player

    var body: some View {
        NavigationStack {
            List {
                if let c = player.current {
                    Section("now playing") { row(c) }
                }
                Section("next in queue") {
                    ForEach(Array(player.queue.enumerated()), id: \.offset) { i, t in
                        row(t)
                            .contentShape(Rectangle())
                            .onTapGesture {
                                Haptic.tap()
                                player.jump(to: i)
                            }
                    }
                    .onMove {
                        player.queue.move(fromOffsets: $0, toOffset: $1)
                        Haptic.tap()
                    }
                    .onDelete { player.queue.remove(atOffsets: $0) }
                }
            }
            .scrollContentBackground(.hidden)
            .navigationTitle("queue")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { EditButton() }
        }
        .foregroundStyle(theme.text)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(theme.background)
    }

    private func row(_ t: Track) -> some View {
        HStack(spacing: 12) {
            TrackCover(track: t, side: 40)
            VStack(alignment: .leading) {
                Text(t.title).lineLimit(1)
                Text(t.artist).font(theme.font(12)).foregroundStyle(theme.muted).lineLimit(1)
            }
            Spacer()
        }
        .listRowBackground(Color.clear)
    }
}
