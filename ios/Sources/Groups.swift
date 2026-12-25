import SwiftUI

/// Song groups, like the desktop app: grouped songs always play together, in their order.
extension Library {
    static let groupPalette: [(name: String, color: Color)] = [
        ("red", rgb(239, 83, 80)), ("orange", rgb(255, 167, 38)), ("yellow", rgb(255, 238, 88)),
        ("green", rgb(102, 187, 106)), ("teal", rgb(38, 198, 218)), ("blue", rgb(66, 165, 245)),
        ("purple", rgb(126, 87, 194)), ("pink", rgb(236, 64, 122)), ("white", rgb(255, 255, 255)), ("grey", rgb(158, 158, 158)),
    ]

    private static func rgb(_ r: Double, _ g: Double, _ b: Double) -> Color {
        Color(red: r / 255, green: g / 255, blue: b / 255)
    }

    func group(of id: String) -> Int? { groups.firstIndex { $0.contains(id) } }

    /// makes `ids` one group, taking them out of any group they were in; fewer than two just ungroups
    func makeGroup(_ ids: [String], replacing old: [String] = []) {
        let gone = Set(ids + old)
        // the picked colour stays with the group being edited
        let colour = old.first.flatMap { groupColors[$0] }
        for k in gone { groupColors[k] = nil }
        var next = groups.map { $0.filter { !gone.contains($0) } }.filter { $0.count > 1 }
        if ids.count > 1 {
            next.append(ids)
            if let colour { groupColors[ids[0]] = colour }
        }
        groups = next
    }

    func removeFromGroup(_ id: String) {
        guard let g = group(of: id) else { return }
        let old = groups[g]
        makeGroup(old.filter { $0 != id }, replacing: old)
    }

    func groupColor(_ g: Int) -> Color {
        if let first = groups[g].first, let i = groupColors[first], Library.groupPalette.indices.contains(i) {
            return Library.groupPalette[i].color
        }
        return Color(hue: (Double(g) * 0.17).truncatingRemainder(dividingBy: 1), saturation: 0.6, brightness: 0.9)
    }

    func setGroupColor(_ g: Int, _ palette: Int?) {
        if let first = groups[g].first { groupColors[first] = palette }
    }

    /// the songs split into blocks that must stay together: a whole group, or one song
    func units(_ tracks: [Track]) -> [[Track]] {
        let present = Dictionary(tracks.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var done = Set<Int>()
        var out: [[Track]] = []
        for t in tracks {
            guard let g = group(of: t.id) else {
                out.append([t])
                continue
            }
            if done.insert(g).inserted { out.append(groups[g].compactMap { present[$0] }) }
        }
        return out
    }

    /// what follows `current` when a list is started (or shuffled) at it
    func upNext(after current: Track, in list: [Track], shuffle: Bool) -> [Track] {
        var blocks = units(list)
        guard let at = blocks.firstIndex(where: { $0.contains { $0.id == current.id } }) else {
            let other = blocks.filter { !$0.contains { $0.id == current.id } }
            return (shuffle ? other.shuffled() : other).flatMap { $0 }
        }
        let own = Array(blocks[at].drop { $0.id != current.id }.dropFirst())
        if shuffle {
            blocks.remove(at: at)
            return own + blocks.shuffled().flatMap { $0 }
        }
        return own + blocks[(at + 1)...].flatMap { $0 }
    }
}

/// pick the songs of a group; the numbers show the order they will play in
struct GroupPicker: View {
    @EnvironmentObject var theme: Theme
    @EnvironmentObject var library: Library
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var picked: [String] = []
    @State private var before: [String] = []
    @State private var query = ""

    private var shown: [Track] {
        // the chosen songs first, in order, then everything else
        let chosen = picked.compactMap { library.track($0) }
        let rest = library.all.filter { !picked.contains($0.id) }
        return (chosen + rest).filter {
            query.isEmpty || "\($0.title) \($0.artist) \($0.album)".localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(shown) { t in
                    Button {
                        Haptic.tap()
                        if let i = picked.firstIndex(of: t.id) { picked.remove(at: i) } else { picked.append(t.id) }
                    } label: {
                        HStack(spacing: 12) {
                            TrackCover(track: t, side: 40)
                            VStack(alignment: .leading) {
                                Text(t.title).font(theme.font(15, .medium)).lineLimit(1)
                                Text(t.artist).font(theme.font(12)).foregroundStyle(theme.muted).lineLimit(1)
                            }
                            Spacer()
                            if let i = picked.firstIndex(of: t.id) {
                                Text("\(i + 1)").font(theme.font(13, .bold)).foregroundStyle(theme.background)
                                    .frame(width: 24, height: 24).background(theme.accent, in: Circle())
                            } else {
                                Image(systemName: "circle").foregroundStyle(theme.muted)
                            }
                        }
                    }
                    .listRowBackground(Color.clear)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "search")
            .navigationTitle("group songs")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("save") {
                        library.makeGroup(picked, replacing: before)
                        Haptic.done()
                        dismiss()
                    }
                }
            }
        }
        .foregroundStyle(theme.text)
        .presentationBackground(theme.background)
        .onAppear {
            guard picked.isEmpty else { return }
            if let g = library.group(of: track.id) {
                before = library.groups[g]
                // songs since deleted would leave holes in the numbering
                picked = before.filter { library.track($0) != nil }
            } else {
                picked = [track.id]
            }
        }
    }
}
