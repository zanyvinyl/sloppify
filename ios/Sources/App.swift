import SwiftUI

@main
struct SloppifyApp: App {
    @StateObject private var library: Library
    @StateObject private var lastfm: LastFM
    @StateObject private var player: Player
    @StateObject private var theme = Theme()

    init() {
        let l = Library(), f = LastFM()
        _library = StateObject(wrappedValue: l)
        _lastfm = StateObject(wrappedValue: f)
        _player = StateObject(wrappedValue: Player(library: l, lastfm: f))
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(library)
                .environmentObject(lastfm)
                .environmentObject(player)
                .environmentObject(theme)
                .task {
                    await library.scan()
                    await library.sync()
                    while !Task.isCancelled {
                        try? await Task.sleep(for: .seconds(15))
                        await library.ping()
                    }
                }
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.willResignActiveNotification)) { _ in player.remember() }
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
                    player.island()
                    Task { await library.ping() }
                }
        }
    }
}

enum Haptic {
    static var on: Bool { UserDefaults.standard.object(forKey: "haptics") as? Bool ?? true }
    static func tap() { if on { UIImpactFeedbackGenerator(style: .light).impactOccurred() } }
    static func hold() { if on { UIImpactFeedbackGenerator(style: .rigid).impactOccurred(intensity: 1) } }
    static func done() { if on { UINotificationFeedbackGenerator().notificationOccurred(.success) } }
}

/// buttons shrink a little under the finger and give a tick
struct Press: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.9 : 1)
            .opacity(configuration.isPressed ? 0.75 : 1)
            .animation(.spring(response: 0.25, dampingFraction: 0.6), value: configuration.isPressed)
            .onChange(of: configuration.isPressed) { _, down in if down { Haptic.tap() } }
    }
}
