import ActivityKit
import AppIntents
import Foundation

/// What the Dynamic Island and the lock screen card show.
struct PlayingAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var title: String
        var artist: String
        var lyric: String
        var playing: Bool
        var start: Date
        var end: Date
        var accent: [Int]
        /// a tiny jpeg of the cover (an activity may only carry about 4 KB)
        var thumb: Data?
    }
}

/// The app fills this in; the buttons run inside the app process.
enum RemoteButtons {
    static var handler: (@MainActor (Int) -> Void)?
}

struct PlayerButtonIntent: LiveActivityIntent, AudioPlaybackIntent {
    static var title: LocalizedStringResource = "sloppify player button"

    @Parameter(title: "button") var button: Int

    init() {}
    init(_ button: Int) { self.button = button }

    func perform() async throws -> some IntentResult {
        let b = button
        await MainActor.run { RemoteButtons.handler?(b) }
        return .result()
    }
}
