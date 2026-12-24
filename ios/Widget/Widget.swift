import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct SloppifyWidgets: WidgetBundle {
    var body: some Widget { PlayingActivity() }
}

private func coverTint(_ a: [Int]) -> Color {
    a.count == 3 ? Color(red: Double(a[0]) / 255, green: Double(a[1]) / 255, blue: Double(a[2]) / 255) : .orange
}

private struct Thumb: View {
    let data: Data?
    let side: CGFloat
    var body: some View {
        Group {
            if let data, let img = UIImage(data: data) {
                Image(uiImage: img).resizable().scaledToFill()
            } else {
                Image(systemName: "music.note").foregroundStyle(.secondary)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: side / 5))
    }
}

private struct Buttons: View {
    let playing: Bool
    var body: some View {
        HStack(spacing: 34) {
            Button(intent: PlayerButtonIntent(0)) { Image(systemName: "backward.fill") }
            Button(intent: PlayerButtonIntent(1)) { Image(systemName: playing ? "pause.fill" : "play.fill") }
            Button(intent: PlayerButtonIntent(2)) { Image(systemName: "forward.fill") }
        }
        .buttonStyle(.plain)
        .font(.title2)
    }
}

private struct Progress: View {
    let s: PlayingAttributes.ContentState
    var body: some View {
        if s.playing && s.end > s.start {
            ProgressView(timerInterval: s.start...s.end, countsDown: false, label: { EmptyView() }, currentValueLabel: { EmptyView() })
                .tint(coverTint(s.accent))
        }
    }
}

struct PlayingActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: PlayingAttributes.self) { context in
            // the system's own player sits right above, so this card is just the lyric line
            let s = context.state
            Text(s.lyric.isEmpty ? "♪" : s.lyric)
                .font(.title3.bold())
                .foregroundStyle(.white)
                .multilineTextAlignment(.center)
                .lineLimit(3)
                .contentTransition(.opacity)
                .frame(maxWidth: .infinity)
                .padding()
                .activityBackgroundTint(Color.black.opacity(0.7))
        } dynamicIsland: { context in
            let s = context.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { Thumb(data: s.thumb, side: 48) }
                DynamicIslandExpandedRegion(.center) {
                    VStack(alignment: .leading) {
                        Text(s.title).font(.headline).lineLimit(1)
                        Text(s.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(spacing: 8) {
                        if !s.lyric.isEmpty { Text(s.lyric).font(.subheadline.bold()).foregroundStyle(coverTint(s.accent)).lineLimit(2) }
                        Progress(s: s)
                        Buttons(playing: s.playing)
                    }
                }
            } compactLeading: {
                Thumb(data: s.thumb, side: 22)
            } compactTrailing: {
                Image(systemName: s.playing ? "waveform" : "pause.fill").foregroundStyle(coverTint(s.accent))
            } minimal: {
                Thumb(data: s.thumb, side: 22)
            }
        }
    }
}
