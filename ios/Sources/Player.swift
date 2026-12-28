import ActivityKit
import AVFoundation
import MediaPlayer
import SwiftUI

/// Where the song is. It moves ten times a second, so it is kept apart from the player: only the views that
/// show it are drawn again each time, not every screen that uses the player.
@MainActor
final class PlaybackClock: ObservableObject {
    @Published var time: Double = 0
}

@MainActor
final class Player: ObservableObject {
    let library: Library
    let lastfm: LastFM

    @Published var current: Track?
    @Published var queue: [Track] = []
    @Published var history: [Track] = []
    @Published var playing = false
    @Published var loading = false
    let clock = PlaybackClock()
    var time: Double {
        get { clock.time }
        set { clock.time = newValue }
    }
    @Published var duration: Double = 0
    @Published var cover: UIImage?
    @Published var coverColor: Color?
    @Published var lyrics: Lyrics?
    @Published var animated = AnimatedCover.Files()
    @Published var shuffle = false
    /// 0 off, 1 all, 2 one
    @Published var repeatMode = 0
    @Published var error = ""

    var useAnimated: Bool { UserDefaults.standard.object(forKey: "animated") as? Bool ?? true }
    /// the separate Live Activity card: off unless asked for, since iOS may stop updating it
    var useIsland: Bool { UserDefaults.standard.bool(forKey: "lyricsCard") }
    /// the sung line takes the artist's place in the system's own player
    private var lockLyrics: Bool { UserDefaults.standard.object(forKey: "lockLyrics") as? Bool ?? true }
    private var subtitle: String { lockLyrics && !shownLyric.isEmpty ? shownLyric : current?.artist ?? "" }

    /// when the music stops by itself
    @Published var sleepAt: Date?
    @Published var sleepAfterSong = false
    private var sleepTask: Task<Void, Never>?

    /// what is kept for the next launch, in ids
    private struct Session: Codable, Equatable {
        var current = ""
        var queue: [String] = []
        var source: [String] = []
        var shuffle = false
        var repeatMode = 0
    }
    private var saved = Session()
    private var savedAt = Date.distantPast
    /// the song from last time is shown, but its file is not open yet
    private var waiting = false

    private let av: Deck
    private var source: [Track] = []
    private var started = Date()
    private var listened: Double = 0
    private var scrobbled = false
    private var generation = 0
    /// the song being lined up to follow this one without a gap
    private var preparing: String?
    private var lined: (track: Track, file: URL)?

    private var gapless: Bool { UserDefaults.standard.object(forKey: "gapless") as? Bool ?? true }
    private var groupSeamless: Bool { UserDefaults.standard.object(forKey: "groupSeamless") as? Bool ?? true }
    private var activity: Activity<PlayingAttributes>?
    private var shownLyric = ""
    private var accent: [Int] = [255, 146, 98]

    init(library: Library, lastfm: LastFM) {
        self.library = library
        self.lastfm = lastfm
        av = Deck()
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, policy: .longFormAudio)
        av.onTick = { [weak self] t in self?.tick(t) }
        av.onEnd = { [weak self] in
            guard let self else { return }
            if self.sleepAfterSong {
                self.cancelSleep()
                self.setPlaying(false)
                self.seek(0)
            } else if self.repeatMode == 2 {
                self.started = Date()
                self.listened = 0
                self.scrobbled = false
                self.seek(0)
                self.av.play()
            } else {
                self.next()
            }
        }
        av.onAdvance = { [weak self] in self?.advanced() }
        av.onDropped = { [weak self] in
            self?.preparing = nil
            self?.lined = nil
        }
        NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] n in
            let raw = n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt ?? 0
            let options = n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            MainActor.assumeIsolated {
                if raw == AVAudioSession.InterruptionType.began.rawValue {
                    self?.setPlaying(false)
                } else if AVAudioSession.InterruptionOptions(rawValue: options).contains(.shouldResume), self?.waiting == false {
                    self?.setPlaying(true)
                }
            }
        }
        NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] n in
            let why = n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            MainActor.assumeIsolated {
                // headphones pulled out: stop rather than blast the speaker
                if why == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue { self?.setPlaying(false) }
            }
        }
        remoteCommands()
        RemoteButtons.handler = { [weak self] b in
            if b == 0 { self?.previous() } else if b == 1 { self?.toggle() } else { self?.next() }
        }
        restore()
        // an activity left over from last time
        Task { for a in Activity<PlayingAttributes>.activities { await a.end(nil, dismissalPolicy: .immediate) } }
    }

    // MARK: the last session

    /// shows the song and the queue from last time, without playing or downloading anything yet
    private func restore() {
        let s = Store.load("session.json", Session())
        guard let t = library.track(s.current) else { return }
        saved = s
        waiting = true
        current = t
        duration = t.duration
        time = UserDefaults.standard.double(forKey: "sessionTime")
        shuffle = s.shuffle
        repeatMode = s.repeatMode
        queue = s.queue.compactMap { library.track($0) }
        source = s.source.compactMap { library.track($0) }
        let gen = generation
        Task {
            let c = await library.cover(t)
            guard gen == generation else { return }
            cover = c
            coverColor = c?.vivid.map(Color.init(uiColor:))
        }
    }

    func remember() {
        guard let current else { return }
        savedAt = Date()
        UserDefaults.standard.set(time, forKey: "sessionTime")
        let s = Session(current: current.id, queue: queue.map(\.id), source: source.map(\.id), shuffle: shuffle, repeatMode: repeatMode)
        if s != saved {
            saved = s
            Store.save("session.json", s)
        }
    }

    // MARK: sleep timer

    func sleep(minutes: Int) {
        cancelSleep()
        let at = Date().addingTimeInterval(Double(minutes) * 60)
        sleepAt = at
        sleepTask = Task { [weak self] in
            while Date() < at {
                try? await Task.sleep(for: .seconds(1))
                if Task.isCancelled { return }
            }
            self?.setPlaying(false)
            self?.sleepAt = nil
        }
    }

    func sleepAfterThisSong() {
        cancelSleep()
        sleepAfterSong = true
    }

    func cancelSleep() {
        sleepTask?.cancel()
        sleepTask = nil
        sleepAt = nil
        sleepAfterSong = false
    }

    // MARK: queue

    func play(_ t: Track, from list: [Track]) {
        source = list
        queue = library.upNext(after: t, in: list, shuffle: shuffle)
        start(t)
    }

    func playNext(_ t: Track) { if current == nil { play(t, from: [t]) } else { queue.insert(t, at: 0) } }
    func addToQueue(_ t: Track) { if current == nil { play(t, from: [t]) } else { queue.append(t) } }

    func jump(to index: Int) {
        guard queue.indices.contains(index) else { return }
        let t = queue[index]
        queue.removeFirst(index + 1)
        start(t)
    }

    func toggleShuffle() {
        shuffle.toggle()
        if shuffle {
            var keep: [Track] = []
            // the rest of the current song's group still comes straight after it
            if let c = current, let g = library.group(of: c.id) {
                keep = Array(queue.prefix { library.groups[g].contains($0.id) })
            }
            queue = keep + library.units(Array(queue.dropFirst(keep.count))).shuffled().flatMap { $0 }
        } else if let c = current, source.contains(where: { $0.id == c.id }) {
            queue = library.upNext(after: c, in: source, shuffle: false)
        }
    }

    func next() {
        if queue.isEmpty && repeatMode > 0 {
            let blocks = library.units(source)
            queue = (shuffle ? blocks.shuffled() : blocks).flatMap { $0 }
        }
        if queue.isEmpty {
            setPlaying(false)
            seek(0)
            return
        }
        if let c = current { history.append(c) }
        start(queue.removeFirst())
    }

    func previous() {
        if time > 3 || history.isEmpty {
            seek(0)
            return
        }
        if let c = current { queue.insert(c, at: 0) }
        start(history.removeLast())
    }

    func toggle() { setPlaying(!playing) }

    func setPlaying(_ on: Bool) {
        guard let song = current else { return }
        if on && waiting {
            start(song, at: time)
            return
        }
        playing = on
        if on {
            try? AVAudioSession.sharedInstance().setActive(true)
            av.play()
        } else {
            av.pause()
        }
        remember()
        publish()
        island()
    }

    /// the exact position, for the word sweep
    var liveTime: Double { av.playing ? av.time : time }

    func applyEqualizer() { av.applyEqualizer() }

    func seek(_ to: Double) {
        time = to
        av.seek(to)
        publish()
        island()
    }

    /// clears everything that belonged to the last song
    private func reset(_ t: Track) {
        generation += 1
        waiting = false
        preparing = nil
        lined = nil
        current = t
        time = 0
        duration = t.duration
        lyrics = nil
        cover = nil
        coverColor = nil
        animated = AnimatedCover.Files()
        shownLyric = ""
        listened = 0
        scrobbled = false
        started = Date()
        playing = true
        loading = true
        error = ""
    }

    private func start(_ t: Track, at from: Double = 0) {
        av.stop()
        reset(t)
        time = from
        remember()
        let gen = generation
        publish()
        // keeps the app alive while a server song downloads in the background
        // (it must be ended when the time runs out too, or iOS kills the app)
        var bg = UIBackgroundTaskIdentifier.invalid
        let end = {
            if bg != .invalid { UIApplication.shared.endBackgroundTask(bg) }
            bg = .invalid
        }
        bg = UIApplication.shared.beginBackgroundTask(expirationHandler: end)
        Task {
            defer { end() }
            guard let file = await library.fetch(t) else {
                guard gen == generation else { return }
                loading = false
                error = "could not get \(t.title)"
                if !queue.isEmpty { next() } else { playing = false }
                return
            }
            guard gen == generation else { return }
            let trim = gapless || (groupSeamless && library.group(of: t.id) != nil)
            do {
                let cut = try await Task.detached { try Cut.make(file, trim: trim) }.value
                guard gen == generation else { return }
                av.load(cut)
            } catch {
                guard gen == generation else { return }
                loading = false
                self.error = "this file cannot be played"
                if !queue.isEmpty { next() } else { playing = false }
                return
            }
            loading = false
            duration = av.duration
            // (the slider may have been moved while the file was loading)
            if time > 0 { av.seek(time) }
            if playing {
                try? AVAudioSession.sharedInstance().setActive(true)
                av.play()
            }
            ready(t, file)
        }
    }

    /// what to show and fetch once a song is playing
    private func ready(_ t: Track, _ file: URL) {
        let gen = generation
        publish()
        island()
        if !library.stat(t.id).hidden { Task { await lastfm.nowPlaying(t) } }
        // the next server song is fetched ahead so there is no wait
        if let n = queue.first, n.isRemote { Task { _ = await library.fetch(n) } }
        Task {
            let c = await library.cover(t)
            guard gen == generation else { return }
            cover = c
            coverColor = c?.vivid.map(Color.init(uiColor:))
            publish()
            island()
        }
        Task {
            let l = await Lyrics.find(t, file: file)
            if gen == generation { lyrics = l }
        }
        if useAnimated {
            Task {
                let a = await AnimatedCover.shared.files(artist: t.artist, album: t.album, title: t.title)
                guard gen == generation else { return }
                animated = a
                publish()
            }
        }
    }

    // MARK: gapless

    /// the song that follows the current one, if the join should be seamless
    private func following(_ c: Track) -> Track? {
        if sleepAfterSong { return nil }
        if repeatMode == 0 && queue.isEmpty { return nil }
        if repeatMode != 2 && queue.isEmpty {
            let blocks = library.units(source)
            queue = (shuffle ? blocks.shuffled() : blocks).flatMap { $0 }
        }
        guard let n = repeatMode == 2 ? c : queue.first else { return nil }
        let grouped = groupSeamless && library.group(of: c.id) != nil && library.group(of: c.id) == library.group(of: n.id)
        return gapless || grouped ? n : nil
    }

    /// lines the next song up near the end, and again if the queue has changed since
    private func lineUp() {
        guard !loading, let c = current, duration > 0 else { return }
        let want = duration - time < 20 ? following(c) : nil
        if want?.id == preparing { return }
        av.dropQueued()
        lined = nil
        preparing = want?.id
        guard let n = want else { return }
        let gen = generation
        let trim = gapless || groupSeamless
        Task {
            guard let file = await library.fetch(n),
                  let cut = try? await Task.detached(operation: { try Cut.make(file, trim: trim) }).value,
                  gen == generation, preparing == n.id else { return }
            // a different sample rate cannot be joined; the song then starts the usual way
            if av.queue(cut) { lined = (n, file) }
        }
    }

    /// the lined-up song has taken over
    private func advanced() {
        guard let next = lined else { return }
        if repeatMode != 2 {
            if queue.first?.id == next.track.id { queue.removeFirst() }
            if let c = current { history.append(c) }
        }
        reset(next.track)
        loading = false
        duration = av.duration
        time = av.time
        ready(next.track, next.file)
    }

    private func tick(_ t: Double) {
        guard current != nil, !loading, t.isFinite else { return }
        if playing {
            let step = t - time
            if step > 0 && step < 1 { listened += step }
        }
        time = t
        if Date().timeIntervalSince(savedAt) > 5 { remember() }
        lineUp()
        if !scrobbled, duration >= 30, listened >= min(duration * 0.5, 240), let c = current {
            scrobbled = true
            let at = started
            library.change(c.id) {
                $0.plays += 1
                $0.last = Date()
            }
            if !library.stat(c.id).hidden { Task { await lastfm.scrobble(c, started: at) } }
        }
        if let l = lyrics, l.synced {
            let line = l.index(at: t).map { l.lines[$0].text } ?? ""
            if line != shownLyric {
                shownLyric = line
                publishLyric()
                island()
            }
        }
    }

    // MARK: lock screen, control centre, headphones

    private func remoteCommands() {
        let c = MPRemoteCommandCenter.shared()
        func on(_ command: MPRemoteCommand, _ run: @escaping @MainActor () -> Void) {
            command.addTarget { _ in
                Task { @MainActor in run() }
                return .success
            }
        }
        on(c.playCommand) { [weak self] in self?.setPlaying(true) }
        on(c.pauseCommand) { [weak self] in self?.setPlaying(false) }
        on(c.togglePlayPauseCommand) { [weak self] in self?.toggle() }
        on(c.nextTrackCommand) { [weak self] in self?.next() }
        on(c.previousTrackCommand) { [weak self] in self?.previous() }
        c.changePlaybackPositionCommand.addTarget { [weak self] e in
            guard let e = e as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            let to = e.positionTime
            Task { @MainActor in self?.seek(to) }
            return .success
        }
    }

    private func publish() {
        guard let t = current else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: t.title,
            MPMediaItemPropertyArtist: subtitle,
            MPMediaItemPropertyAlbumTitle: t.album,
            MPMediaItemPropertyPlaybackDuration: duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: time,
            MPNowPlayingInfoPropertyPlaybackRate: playing && !loading ? 1.0 : 0.0,
        ]
        if let cover { info[MPMediaItemPropertyArtwork] = NowPlayingArt.still(cover) }
        if #available(iOS 26.0, *) {
            NowPlayingArt.addAnimated(to: &info, files: animated, preview: cover, id: t.artist + t.album,
                                      mode: UserDefaults.standard.integer(forKey: "lockArt"))
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    /// only the line and the position change, so the artwork is left as it is
    private func publishLyric() {
        guard var info = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
        info[MPMediaItemPropertyArtist] = subtitle
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = time
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    // MARK: Dynamic Island

    /// after a setting changes
    func refreshNowPlaying() { publish() }

    func island() {
        guard let t = current, useIsland else {
            if let a = activity {
                activity = nil
                Task { await a.end(nil, dismissalPolicy: .immediate) }
            }
            return
        }
        let ui = coverColor.map { UIColor($0) }
        var r: CGFloat = 1, g: CGFloat = 0.57, b: CGFloat = 0.38, al: CGFloat = 1
        ui?.getRed(&r, green: &g, blue: &b, alpha: &al)
        let begin = Date().addingTimeInterval(-time)
        let state = PlayingAttributes.ContentState(
            title: String(t.title.prefix(80)), artist: String(t.artist.prefix(60)), lyric: String(shownLyric.prefix(120)), playing: playing,
            start: begin, end: begin.addingTimeInterval(max(duration, 1)), accent: [Int(r * 255), Int(g * 255), Int(b * 255)],
            thumb: cover?.thumbnail(side: 44).jpegData(compressionQuality: 0.5))
        let content = ActivityContent(state: state, staleDate: nil)
        if let a = activity, a.activityState == .active {
            Task { await a.update(content) }
        } else if playing, ActivityAuthorizationInfo().areActivitiesEnabled, UIApplication.shared.applicationState == .active {
            activity = try? Activity.request(attributes: PlayingAttributes(), content: content, pushType: nil)
        }
    }
}

/// Built outside the main actor because the system asks for artwork from its own threads.
enum NowPlayingArt {
    static func still(_ image: UIImage) -> MPMediaItemArtwork {
        MPMediaItemArtwork(boundsSize: image.size) { _ in image }
    }

    /// the middle of the picture, width / height = ratio
    private static func crop(_ image: UIImage, _ ratio: CGFloat) -> UIImage {
        let s = image.size
        let w = min(s.width, s.height * ratio), h = w / ratio
        let f = UIGraphicsImageRendererFormat()
        f.scale = image.scale
        return UIGraphicsImageRenderer(size: CGSize(width: w, height: h), format: f).image { _ in
            image.draw(at: CGPoint(x: (w - s.width) / 2, y: (h - s.height) / 2))
        }
    }

    /// Moving artwork on the lock screen: the square one, and the tall one that fills the whole screen.
    @available(iOS 26.0, *)
    static func addAnimated(to info: inout [String: Any], files: AnimatedCover.Files, preview: UIImage?, id: String, mode: Int) {
        // 0 full screen, 1 moving but small, 2 still
        guard let preview, mode != 2 else { return }
        let keys = MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys
        // a preview whose shape does not match its key makes iOS ignore the video
        func art(_ url: URL, _ suffix: String, _ ratio: CGFloat) -> MPMediaItemAnimatedArtwork {
            let preview = crop(preview, ratio)
            return MPMediaItemAnimatedArtwork(
                artworkID: id + suffix,
                previewImageRequestHandler: { _, done in done(preview) },
                videoAssetFileURLRequestHandler: { _, done in done(url) })
        }
        if let u = files.square, keys.contains(MPNowPlayingInfoProperty1x1AnimatedArtwork) {
            info[MPNowPlayingInfoProperty1x1AnimatedArtwork] = art(u, "1x1", 1)
        }
        if mode == 0, let u = files.tall, keys.contains(MPNowPlayingInfoProperty3x4AnimatedArtwork) {
            info[MPNowPlayingInfoProperty3x4AnimatedArtwork] = art(u, "3x4", 0.75)
        }
    }
}

extension UIImage {
    func thumbnail(side: CGFloat) -> UIImage {
        let f = UIGraphicsImageRendererFormat()
        f.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: f).image { _ in
            draw(in: CGRect(x: 0, y: 0, width: side, height: side))
        }
    }

    /// the liveliest colour of the picture, for "colours from the cover"
    var vivid: UIColor? {
        guard let cg = thumbnail(side: 24).cgImage else { return nil }
        var px = [UInt8](repeating: 0, count: 24 * 24 * 4)
        let drawn = px.withUnsafeMutableBytes { p -> Bool in
            guard let c = CGContext(data: p.baseAddress, width: 24, height: 24, bitsPerComponent: 8, bytesPerRow: 96,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            c.draw(cg, in: CGRect(x: 0, y: 0, width: 24, height: 24))
            return true
        }
        guard drawn else { return nil }
        var best: UIColor?
        var score: CGFloat = 0
        for i in stride(from: 0, to: px.count, by: 4) {
            let c = UIColor(red: CGFloat(px[i]) / 255, green: CGFloat(px[i + 1]) / 255, blue: CGFloat(px[i + 2]) / 255, alpha: 1)
            var h: CGFloat = 0, s: CGFloat = 0, v: CGFloat = 0, a: CGFloat = 0
            c.getHue(&h, saturation: &s, brightness: &v, alpha: &a)
            if s * v > score {
                score = s * v
                best = UIColor(hue: h, saturation: min(s, 0.85), brightness: max(v, 0.75), alpha: 1)
            }
        }
        return best
    }
}
