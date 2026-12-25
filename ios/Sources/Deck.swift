import AVFoundation

/// Plays one file through the equalizer.
@MainActor
final class Deck {
    static let frequencies: [Float] = [60, 150, 400, 1000, 2400, 15000]
    private let engine = AVAudioEngine()
    private let node = AVAudioPlayerNode()
    private let eq = AVAudioUnitEQ(numberOfBands: 6)
    private var file: AVAudioFile?
    /// where the scheduled part of the file starts, in seconds
    private var base = 0.0
    private var pausedAt = 0.0
    private var token = 0
    private var timer: Timer?
    private(set) var playing = false
    var onTick: ((Double) -> Void)?
    var onEnd: (() -> Void)?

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
                guard let self, self.file != nil else { return }
                let was = self.playing
                self.seek(self.pausedAt > 0 && !was ? self.pausedAt : self.time)
                if was { self.play() }
            }
        }
    }

    var duration: Double {
        guard let f = file else { return 0 }
        return Double(f.length) / f.processingFormat.sampleRate
    }

    var time: Double {
        if playing, let now = node.lastRenderTime, let p = node.playerTime(forNodeTime: now) {
            let t = base + Double(p.sampleTime) / p.sampleRate
            pausedAt = min(max(t, 0), duration)
        }
        return pausedAt
    }

    func load(_ url: URL) throws {
        stop()
        let f = try AVAudioFile(forReading: url)
        file = f
        engine.stop()
        engine.connect(node, to: eq, format: f.processingFormat)
        engine.connect(eq, to: engine.mainMixerNode, format: f.processingFormat)
        schedule(0)
    }

    private func schedule(_ from: Double) {
        guard let f = file else { return }
        token += 1
        let mine = token
        let rate = f.processingFormat.sampleRate
        let start = min(max(AVAudioFramePosition(from * rate), 0), max(f.length - 1, 0))
        base = Double(start) / rate
        pausedAt = base
        node.scheduleSegment(f, startingFrame: start, frameCount: AVAudioFrameCount(max(f.length - start, 1)), at: nil, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            Task { @MainActor in
                // stopping for a seek or a new song also "finishes" the old part
                guard let self, self.token == mine, self.playing else { return }
                self.playing = false
                self.onEnd?()
            }
        }
    }

    func play() {
        guard file != nil else { return }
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
        guard file != nil else { return }
        let was = playing
        playing = false
        token += 1
        node.stop()
        schedule(to)
        if was { play() }
    }

    func stop() {
        playing = false
        token += 1
        node.stop()
        file = nil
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
