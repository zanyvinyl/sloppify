import AVFoundation

/// A file and the part of it to play.
struct Cut: @unchecked Sendable {
    let file: AVAudioFile
    let start: AVAudioFramePosition
    let end: AVAudioFramePosition

    /// samples this quiet (about -60 dB) count as no sound, like on the desktop
    private static let silent: Float = 0.001

    /// with `trim`, the faint silence encoders leave around a song is left out
    static func make(_ url: URL, trim: Bool) throws -> Cut {
        let f = try AVAudioFile(forReading: url)
        var start: AVAudioFramePosition = 0, end = f.length
        if trim, f.length > 0 {
            let rate = AVAudioFramePosition(f.processingFormat.sampleRate)
            if let first = sound(f, from: 0, count: min(f.length, rate * 30), last: false) { start = first }
            let tail = max(f.length - rate * 15, 0)
            if let last = sound(f, from: tail, count: f.length - tail, last: true) { end = last + 1 }
            f.framePosition = 0
        }
        return Cut(file: f, start: start, end: max(end, start + 1))
    }

    /// the first (or last) frame with any sound in this stretch
    private static func sound(_ f: AVAudioFile, from: AVAudioFramePosition, count: AVAudioFramePosition, last: Bool) -> AVAudioFramePosition? {
        guard let buffer = AVAudioPCMBuffer(pcmFormat: f.processingFormat, frameCapacity: 16384) else { return nil }
        f.framePosition = from
        var at = from
        var found: AVAudioFramePosition?
        while at < from + count {
            guard (try? f.read(into: buffer)) != nil, buffer.frameLength > 0, let data = buffer.floatChannelData else { break }
            for i in 0..<Int(buffer.frameLength) {
                for c in 0..<Int(f.processingFormat.channelCount) where abs(data[c][i]) > silent {
                    if !last { return at + AVAudioFramePosition(i) }
                    found = at + AVAudioFramePosition(i)
                }
            }
            at += AVAudioFramePosition(buffer.frameLength)
        }
        return found
    }
}

/// Plays files through the equalizer, the next one joined on without a gap.
@MainActor
final class Deck {
    static let frequencies: [Float] = [60, 150, 400, 1000, 2400, 15000]
    private let engine = AVAudioEngine()
    private let node = AVAudioPlayerNode()
    private let eq = AVAudioUnitEQ(numberOfBands: 6)
    private var current: Cut?
    /// already lined up to start the moment the current one ends
    private var queued: Cut?
    /// the node's sample count at the point the current song's part began
    private var offset: AVAudioFramePosition = 0
    private var scheduled: AVAudioFramePosition = 0
    /// where the scheduled part of the file starts, in seconds
    private var base = 0.0
    private var pausedAt = 0.0
    private var token = 0
    private var timer: Timer?
    private(set) var playing = false
    var onTick: ((Double) -> Void)?
    var onEnd: (() -> Void)?
    /// the lined-up song has started
    var onAdvance: (() -> Void)?
    /// the lined-up song was thrown away (a seek, or the output changed)
    var onDropped: (() -> Void)?

    init() {
        engine.attach(node)
        engine.attach(eq)
        for (i, b) in eq.bands.enumerated() {
            b.filterType = i == 0 ? .lowShelf : i == 5 ? .highShelf : .parametric
            b.frequency = Self.frequencies[i]
            b.bandwidth = 1.39
            b.bypass = false
        }
        applyEqualizer()
        let t = Timer(timeInterval: 0.1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.playing else { return }
                self.onTick?(self.time)
            }
        }
        RunLoop.main.add(t, forMode: .common)
        timer = t
        // the output changed (headphones, speaker): the engine stops and has to be started again
        NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.current != nil else { return }
                let was = self.playing
                self.seek(self.pausedAt > 0 && !was ? self.pausedAt : self.time)
                if was { self.play() }
            }
        }
    }

    var duration: Double {
        guard let f = current?.file else { return 0 }
        return Double(f.length) / f.processingFormat.sampleRate
    }

    var time: Double {
        if playing, let c = current, let now = node.lastRenderTime, let p = node.playerTime(forNodeTime: now) {
            let t = base + Double(p.sampleTime - offset) / c.file.processingFormat.sampleRate
            pausedAt = min(max(t, 0), duration)
        }
        return pausedAt
    }

    func load(_ cut: Cut) {
        stop()
        current = cut
        engine.stop()
        engine.connect(node, to: eq, format: cut.file.processingFormat)
        engine.connect(eq, to: engine.mainMixerNode, format: cut.file.processingFormat)
        schedule(Double(cut.start) / cut.file.processingFormat.sampleRate)
    }

    /// lines the next song up; false when its format differs and it has to be loaded afresh
    func queue(_ cut: Cut) -> Bool {
        guard let c = current, queued == nil, cut.file.processingFormat == c.file.processingFormat else { return false }
        queued = cut
        play(segment: cut, from: cut.start)
        return true
    }

    func dropQueued() {
        if queued != nil { seek(time) }
    }

    private func schedule(_ from: Double) {
        guard let c = current else { return }
        token += 1
        offset = 0
        let rate = c.file.processingFormat.sampleRate
        let start = min(max(AVAudioFramePosition(from * rate), c.start), c.end - 1)
        base = Double(start) / rate
        pausedAt = base
        scheduled = c.end - start
        play(segment: c, from: start)
    }

    private func play(segment c: Cut, from start: AVAudioFramePosition) {
        let mine = token
        node.scheduleSegment(c.file, startingFrame: start, frameCount: AVAudioFrameCount(max(c.end - start, 1)), at: nil, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            Task { @MainActor in
                // stopping for a seek or a new song also "finishes" the old part
                guard let self, self.token == mine else { return }
                self.finished()
            }
        }
    }

    private func finished() {
        if let next = queued {
            queued = nil
            offset += scheduled
            current = next
            scheduled = next.end - next.start
            base = Double(next.start) / next.file.processingFormat.sampleRate
            pausedAt = base
            onAdvance?()
        } else if playing {
            playing = false
            onEnd?()
        }
    }

    func play() {
        guard current != nil else { return }
        do { if !engine.isRunning { try engine.start() } } catch { return }
        node.play()
        playing = true
    }

    func pause() {
        _ = time
        playing = false
        node.pause()
        engine.pause()
    }

    func seek(_ to: Double) {
        guard current != nil else { return }
        let was = playing
        let dropped = queued != nil
        playing = false
        token += 1
        queued = nil
        node.stop()
        schedule(to)
        if was { play() }
        if dropped { onDropped?() }
    }

    func stop() {
        playing = false
        token += 1
        node.stop()
        current = nil
        queued = nil
        offset = 0
        base = 0
        pausedAt = 0
    }

    func applyEqualizer() {
        let gains = Equalizer.on ? Equalizer.gains : [Float](repeating: 0, count: 6)
        for (i, b) in eq.bands.enumerated() { b.gain = gains[i] }
        // turn down a little when boosting, so loud songs do not clip
        eq.globalGain = -max(gains.max() ?? 0, 0) * 0.5
    }
}

enum Equalizer {
    static var on: Bool { UserDefaults.standard.bool(forKey: "eq.on") }
    static var gains: [Float] {
        let v = (UserDefaults.standard.array(forKey: "eq.gains") as? [Double] ?? []).map { Float($0) }
        return v.count == 6 ? v : [Float](repeating: 0, count: 6)
    }

    // the desktop app's presets
    static let presets: [(String, [Double])] = [
        ("flat", [0, 0, 0, 0, 0, 0]), ("acoustic", [5, 3.5, 1, 1.5, 3, 2]), ("bass booster", [6, 4.5, 1.5, 0, 0, 0]),
        ("bass reducer", [-6, -4.5, -1.5, 0, 0, 0]), ("classical", [4, 3, -1, -1, 1.5, 3.5]), ("dance", [4.5, 6, 1, 2, 4, 1]),
        ("electronic", [4.5, 3.5, -1, 1, 2, 4.5]), ("hip-hop", [5, 4, 0, -1, 1.5, 3]), ("jazz", [3.5, 2, 1.5, -1.5, 0.5, 3]),
        ("loudness", [6, 3, -1, -1, 2, 5]), ("pop", [-1.5, 0, 3, 4, 2, -1]), ("r&b", [3, 6, -1.5, -2, 2, 3]),
        ("rock", [5, 3, -1, -1, 2, 4]), ("small speakers", [5, 4, 1.5, 0, -2, -3.5]), ("treble booster", [0, 0, 0, 1.5, 3.5, 6]),
        ("vocal booster", [-2, -2.5, 2.5, 4, 3, 0]),
    ]
}
