import CryptoKit
import Foundation

struct Scrobble: Codable {
    var artist: String
    var title: String
    var album: String
    var timestamp: Int
    var duration: Int
}

struct ChartItem: Identifiable {
    var id = UUID()
    var name: String
    var sub = ""
    var detail = ""
    var image: URL?
}

struct ProfileInfo {
    var name = ""
    var scrobbles = ""
    var since = ""
    var avatar: URL?
}

/// The signed api: scrobbling, and profile data for those whose key allows it.
@MainActor
final class LastFM: ObservableObject {
    static let api = "https://ws.audioscrobbler.com/2.0/"

    @Published var user = UserDefaults.standard.string(forKey: "lfm.user") ?? "" { didSet { UserDefaults.standard.set(user, forKey: "lfm.user") } }
    @Published var key = UserDefaults.standard.string(forKey: "lfm.key") ?? "" { didSet { UserDefaults.standard.set(key, forKey: "lfm.key") } }
    @Published var secret = UserDefaults.standard.string(forKey: "lfm.secret") ?? "" { didSet { UserDefaults.standard.set(secret, forKey: "lfm.secret") } }
    @Published var session = UserDefaults.standard.string(forKey: "lfm.session") ?? "" { didSet { UserDefaults.standard.set(session, forKey: "lfm.session") } }
    @Published var scrobbling = UserDefaults.standard.object(forKey: "lfm.on") as? Bool ?? true { didSet { UserDefaults.standard.set(scrobbling, forKey: "lfm.on") } }
    @Published var message = ""
    private var token = ""
    private var pending: [Scrobble] = Store.load("pending.json", [])

    private func signed(_ p: [String: String]) -> [String: String] {
        var p = p
        let text = p.keys.sorted().map { $0 + p[$0]! }.joined() + secret
        p["api_sig"] = Insecure.MD5.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
        p["format"] = "json"
        return p
    }

    /// (quiet: for what the public page has as well, so a refusal is nothing the user has to know about)
    private func call(_ p: [String: String], post: Bool = false, quiet: Bool = false) async -> [String: Any]? {
        var r: URLRequest
        if post {
            r = URLRequest(url: URL(string: Self.api)!)
            r.httpMethod = "POST"
            r.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
            let safe = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~")
            r.httpBody = p.map { "\($0.key.addingPercentEncoding(withAllowedCharacters: safe)!)=\($0.value.addingPercentEncoding(withAllowedCharacters: safe)!)" }
                .joined(separator: "&").data(using: .utf8)
        } else {
            r = URLRequest(url: Net.url(Self.api, p))
        }
        guard let (d, _) = try? await URLSession.shared.data(for: r),
              let v = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] else {
            if !quiet { message = "no connection to last.fm" }
            return nil
        }
        if v["error"] != nil {
            if !quiet { message = v["message"] as? String ?? "last.fm error" }
            return nil
        }
        return v
    }

    /// step 1: the page to approve on
    func signInURL() async -> URL? {
        guard let v = await call(signed(["method": "auth.getToken", "api_key": key])), let t = v["token"] as? String else { return nil }
        token = t
        return Net.url("https://www.last.fm/api/auth/", ["api_key": key, "token": t])
    }

    /// step 2: after approving
    func finishSignIn() async {
        guard !token.isEmpty, let v = await call(signed(["method": "auth.getSession", "api_key": key, "token": token])),
              let s = v["session"] as? [String: Any] else { return }
        session = s["key"] as? String ?? ""
        user = s["name"] as? String ?? user
        message = "signed in as \(user)"
    }

    func nowPlaying(_ t: Track) async {
        guard scrobbling, !session.isEmpty else { return }
        var p = ["method": "track.updateNowPlaying", "api_key": key, "sk": session, "artist": t.artist, "track": t.title]
        if !t.album.isEmpty { p["album"] = t.album }
        _ = await call(signed(p), post: true)
    }

    func scrobble(_ t: Track, started: Date) async {
        guard scrobbling, !session.isEmpty else { return }
        pending.append(Scrobble(artist: t.artist, title: t.title, album: t.album, timestamp: Int(started.timeIntervalSince1970), duration: Int(t.duration)))
        Store.save("pending.json", pending)
        let batch = Array(pending.prefix(50))
        var p = ["method": "track.scrobble", "api_key": key, "sk": session]
        for (i, e) in batch.enumerated() {
            p["artist[\(i)]"] = e.artist
            p["track[\(i)]"] = e.title
            p["timestamp[\(i)]"] = String(e.timestamp)
            if !e.album.isEmpty { p["album[\(i)]"] = e.album }
        }
        if await call(signed(p), post: true) != nil {
            pending.removeFirst(min(batch.count, pending.count))
            Store.save("pending.json", pending)
        }
    }

    /// which album a song is on, as last.fm knows it
    func album(artist: String, title: String) async -> String? {
        if !key.isEmpty, let v = await call(["method": "track.getInfo", "artist": artist, "track": title, "api_key": key, "format": "json"]),
           let t = v["track"] as? [String: Any], let a = t["album"] as? [String: Any] {
            return a["title"] as? String
        }
        return await Downloader.lookup(artist: artist, title: title, seconds: 0)?.album
    }

    // MARK: profile

    enum Tab: String, CaseIterable { case recent, artists, tracks, albums }

    /// the user's public page. Every tab reads it, so it is kept for a minute.
    private var page: (user: String, html: String, at: Date)?

    private func publicPage() async -> String? {
        let name = user
        if let p = page, p.user == name, Date().timeIntervalSince(p.at) < 60 { return p.html }
        guard let html = await LastFMWeb.userPage(name) else { return nil }
        page = (user: name, html: html, at: Date())
        return html
    }

    /// The api if it answers. last.fm wants a Pro subscription for some of it now, so otherwise the public website.
    func profile() async -> ProfileInfo? {
        if !key.isEmpty, let v = await call(["method": "user.getInfo", "user": user, "api_key": key, "format": "json"], quiet: true), let u = v["user"] as? [String: Any] {
            let reg = (u["registered"] as? [String: Any])?["unixtime"] as? String
            let since = reg.flatMap(Double.init).map { Date(timeIntervalSince1970: $0).formatted(date: .abbreviated, time: .omitted) } ?? ""
            let image = (u["image"] as? [[String: Any]])?.last?["#text"] as? String
            return ProfileInfo(name: u["name"] as? String ?? user, scrobbles: u["playcount"] as? String ?? "", since: since, avatar: image.flatMap(URL.init(string:)))
        }
        return await publicPage().map { LastFMWeb.profile($0, user) }
    }

    /// `open`: from the public page, which has only a few favourites of all time and no recent songs
    func chart(_ tab: Tab) async -> (items: [ChartItem], open: Bool) {
        if !key.isEmpty {
            let method = tab == .recent ? "user.getRecentTracks" : "user.getTop\(tab.rawValue.capitalized)"
            if let v = await call(["method": method, "user": user, "api_key": key, "limit": "50", "format": "json"], quiet: true) {
                let outer = v[tab == .recent ? "recenttracks" : "top\(tab.rawValue)"] as? [String: Any]
                let list = outer?[tab == .recent ? "track" : String(tab.rawValue.dropLast())] as? [[String: Any]] ?? []
                let items = list.map { e in
                    let artist = e["artist"] as? [String: Any]
                    let now = (e["@attr"] as? [String: Any])?["nowplaying"] != nil
                    let plays = e["playcount"] as? String
                    let when = (e["date"] as? [String: Any])?["#text"] as? String
                    let image = (e["image"] as? [[String: Any]])?.last?["#text"] as? String
                    return ChartItem(name: e["name"] as? String ?? "", sub: artist?["name"] as? String ?? artist?["#text"] as? String ?? "",
                                     detail: now ? "now playing" : plays.map { "\($0) plays" } ?? when ?? "", image: image.flatMap(URL.init(string:)))
                }
                return (items, false)
            }
        }
        if tab == .recent { return ([], true) }
        return (await publicPage().map { LastFMWeb.chart($0, tab) } ?? [], true)
    }
}

/// Reads last.fm's public pages, for lookups and stats without a paid key. Markup can change, so everything is best effort.
enum LastFMWeb {
    static let headers = ["User-Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15", "Accept-Language": "en-US,en;q=0.9"]

    static func enc(_ s: String) -> String {
        let safe = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.~ ")
        return (s.trimmingCharacters(in: .whitespaces).addingPercentEncoding(withAllowedCharacters: safe) ?? "").replacingOccurrences(of: " ", with: "+")
    }

    private static func page(_ path: String) async -> String? {
        guard let u = URL(string: "https://www.last.fm" + path), let (d, r) = await Net.get(u, headers: headers), r.statusCode == 200 else { return nil }
        let html = String(decoding: d, as: UTF8.self)
        // sometimes a check that only a browser can pass comes instead of the page
        return d.count < 20_000 && html.contains("<title>Client Challenge</title>") ? nil : html
    }

    /// the first capture of a pattern
    private static func first(_ s: String, _ pattern: String) -> String? {
        guard let re = try? NSRegularExpression(pattern: pattern, options: [.dotMatchesLineSeparators]),
              let m = re.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)), m.numberOfRanges > 1,
              let r = Range(m.range(at: 1), in: s) else { return nil }
        return unescape(String(s[r]).trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private static func unescape(_ s: String) -> String {
        s.replacingOccurrences(of: "&quot;", with: "\"").replacingOccurrences(of: "&#39;", with: "'").replacingOccurrences(of: "&#039;", with: "'")
            .replacingOccurrences(of: "&lt;", with: "<").replacingOccurrences(of: "&gt;", with: ">").replacingOccurrences(of: "&amp;", with: "&")
    }

    /// last.fm has two pictures that stand for "there is no cover"
    static func isStar(_ link: String) -> Bool {
        ["2a96cbd8b46e442fc41c2b86b821562f", "4128a6eb29f94943c9d206c08e625904"].contains { link.contains($0) }
    }

    static func cover(artist: String, album: String, title: String) async -> Data? {
        if artist.isEmpty || artist == "unknown artist" { return nil }
        let path = album.isEmpty ? "/music/\(enc(artist))/_/\(enc(title))" : "/music/\(enc(artist))/\(enc(album))"
        guard let html = await page(path), let link = first(html, "property=\"og:image\"\\s+content=\"([^\"]+)\""),
              !isStar(link), !link.contains("/avatar"), !link.contains("default_"),
              let u = URL(string: link), let (d, r) = await Net.get(u), r.statusCode == 200 else { return nil }
        return d
    }

    static func search(_ q: String) async -> [ChartItem] {
        guard let html = await page("/search/tracks?q=\(enc(q))") else { return [] }
        return rows(html)
    }

    static func userPage(_ user: String) async -> String? { await page("/user/\(enc(user))") }

    static func profile(_ html: String, _ user: String) -> ProfileInfo {
        var p = ProfileInfo(name: user)
        p.scrobbles = first(html, "header-metadata-title\">\\s*Scrobbles\\s*</h4>.*?<(?:a|p)\\b[^>]*>\\s*([0-9,]+)") ?? ""
        p.since = first(html, "scrobbling since\\s+([^<]+)<") ?? ""
        p.avatar = first(html, "class=\"header-avatar[^\"]*\".*?<img[^>]*src=\"([^\"]+)\"").flatMap(URL.init(string:))
            ?? first(html, "property=\"og:image\"\\s+content=\"([^\"]+)\"").flatMap(URL.init(string:))
        return p
    }

    /// one of the "top" parts of a user's page (the longer lists behind them are only for browsers now)
    static func chart(_ html: String, _ tab: LastFM.Tab) -> [ChartItem] {
        guard let start = html.range(of: "id=\"top-\(tab.rawValue)\"") else { return [] }
        let part = html[start.upperBound...].components(separatedBy: "</section>")[0]
        if tab == .tracks { return rows(part) }
        return part.components(separatedBy: "<li").dropFirst().compactMap { item in
            guard let name = first(item, "grid-items-item-main-text.*?<a[^>]*>([^<]+)</a>") else { return nil }
            let artist = tab == .albums ? first(item, "grid-items-item-aux-text.*?<a[^>]*>([^<]+)</a>") ?? "" : ""
            let image = first(item, "<img[^>]*src=\"([^\"]+)\"").flatMap { isStar($0) ? nil : URL(string: $0) }
            return ChartItem(name: name, sub: artist, image: image)
        }
    }

    private static func rows(_ html: String) -> [ChartItem] {
        html.components(separatedBy: "<tr").dropFirst().compactMap { chunk in
            let row = chunk.components(separatedBy: "</tr>")[0]
            guard row.contains("chartlist-name"),
                  let name = first(row, "class=\"chartlist-name\".*?<a[^>]*>([^<]+)</a>") else { return nil }
            let artist = first(row, "class=\"chartlist-artist\".*?<a[^>]*>([^<]+)</a>") ?? ""
            let count = first(row, "chartlist-count-bar-value\">\\s*([0-9,]+)")
            let when = first(row, "class=\"chartlist-timestamp[^\"]*\".*?<span[^>]*>([^<]+)<")
            let image = first(row, "<img[^>]*src=\"([^\"]+)\"").flatMap { isStar($0) ? nil : URL(string: $0) }
            let now = row.contains("now-scrobbling")
            return ChartItem(name: name, sub: artist, detail: now ? "now playing" : count.map { "\($0) plays" } ?? when ?? "", image: image)
        }
    }
}
