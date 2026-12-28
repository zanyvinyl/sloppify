//! Local scraper for last.fm's public pages. The API's info calls (track.getInfo, track.search,
//! album.getInfo) need a paid key, so matching and covers fall back to reading the website.
//! Scrobbling and now-playing still use the API. Everything here is best effort: the markup can
//! change, so each piece is parsed from several places and a failure just means "no match".
use crate::lastfm::{norm, real_cover, Match, Top, UserInfo};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:120.0) Gecko/20100101 Firefox/120.0";

/// last.fm asked for a break (or for a captcha): nothing is requested before this moment
static RESTING: Mutex<Option<Instant>> = Mutex::new(None);
const REST: Duration = Duration::from_secs(5 * 60);

fn rest_now() -> String {
    if let Ok(mut r) = RESTING.lock() {
        *r = Some(Instant::now() + REST);
    }
    "last.fm wants to see a captcha before it answers again. trying again in a few minutes (an api key avoids this)".into()
}

/// Instead of the page there is sometimes a check that only a browser can pass. It arrives like any other page.
fn is_challenge(html: &str) -> bool {
    html.len() < 20_000 && html.contains("<title>Client Challenge</title>")
}

/// (final url after redirects, page text) or the reason it failed
fn fetch(url: &str) -> Result<(String, String), String> {
    use std::io::Read;
    if let Some(until) = RESTING.lock().ok().and_then(|r| *r) {
        if Instant::now() < until {
            return Err("last.fm asked for a break, trying again in a few minutes".into());
        }
    }
    let mut again = true;
    let resp = loop {
        let r = ureq::get(url)
            .set("User-Agent", UA)
            .set("Accept", "text/html,application/xhtml+xml")
            .set("Accept-Language", "en-US,en;q=0.9")
            .timeout(Duration::from_secs(15))
            .call();
        match r {
            Ok(r) => break r,
            Err(ureq::Error::Status(404, _)) => return Err("last.fm does not know this one".into()),
            Err(ureq::Error::Status(403 | 429, _)) => return Err(rest_now()),
            // a hiccup on their side or a dropped connection: once more
            Err(e) if again && !matches!(e, ureq::Error::Status(400..=499, _)) => {
                again = false;
                std::thread::sleep(Duration::from_millis(800));
            }
            Err(ureq::Error::Status(c, _)) => return Err(format!("last.fm answered with error {c}")),
            Err(e) => return Err(format!("no connection to last.fm ({e})")),
        }
    };
    let final_url = resp.get_url().to_string();
    let mut bytes = Vec::new();
    resp.into_reader().take(3 << 20).read_to_end(&mut bytes).map_err(|e| format!("could not read the page ({e})"))?;
    let html = String::from_utf8_lossy(&bytes);
    if is_challenge(&html) {
        return Err(rest_now());
    }
    // links on the page are read the same way whether they are relative or absolute
    Ok((final_url, html.replace("href=\"https://www.last.fm/", "href=\"/")))
}

/// The parts of a link below `/music/`, decoded: [artist], [artist, album] or [artist, "_", song]
fn music_path(link: &str) -> Option<Vec<String>> {
    let rest = link.split("/music/").nth(1)?;
    let rest = rest.split(['?', '#']).next()?;
    let parts: Vec<String> = rest.split('/').map(dec).collect();
    (!parts[0].is_empty()).then_some(parts)
}

/// artist and song when the link leads to a song
fn song_of(link: &str) -> Option<(String, String)> {
    match music_path(link)?.as_slice() {
        [artist, mid, title, ..] if mid == "_" && !title.is_empty() => Some((artist.clone(), title.clone())),
        _ => None,
    }
}

/// artist and album when the link leads to an album (and not to a "+section" of the artist's page)
fn album_of(link: &str) -> Option<(String, String)> {
    // the plus sign that marks a section is a space once it is decoded
    if link.split("/music/").nth(1)?.split('/').nth(1)?.starts_with('+') {
        return None;
    }
    match music_path(link)?.as_slice() {
        [artist, album] if album != "_" && !album.is_empty() => Some((artist.clone(), album.clone())),
        _ => None,
    }
}

/// last.fm path segment: spaces become '+', everything unusual is percent-encoded
fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |k: usize| b.get(k).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(x), Some(y)) => {
                out.push((x * 16 + y) as u8);
                i += 2;
            }
            (b'+', ..) => out.push(b' '),
            (c, ..) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `&amp;`, `&#39;`, `&#x27;` and the like. In one pass, so that "&amp;lt;" becomes "&lt;" and not "<".
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let ch = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "nbsp" => Some(' '),
            n => {
                let n = n.strip_prefix('#')?;
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => n.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// the first value of `name="..."`
fn attr(html: &str, name: &str) -> Option<String> {
    attrs(html, name).next()
}

/// every value of `name="..."`, in order
fn attrs<'a>(html: &'a str, name: &str) -> impl Iterator<Item = String> + 'a {
    let pat = format!("{name}=\"");
    let mut rest = html;
    std::iter::from_fn(move || {
        let s = &rest[rest.find(&pat)? + pat.len()..];
        let end = s.find('"')?;
        rest = &s[end + 1..];
        Some(unescape(&s[..end]))
    })
}

fn meta(html: &str, prop: &str) -> Option<String> {
    let i = html.find(&format!("property=\"{prop}\""))?;
    let start = html[..i].rfind('<')?;
    let end = i + html[i..].find('>')?;
    attr(&html[start..end], "content")
}

fn page_cover(html: &str) -> Option<String> {
    meta(html, "og:image").filter(|u| real_cover(u))
}

/// The album a song page names as its source, else the first album of the artist that is linked on it.
fn album_from(html: &str, artist: &str) -> String {
    let source = html.find("source-album-name").and_then(|i| {
        let block = &html[i..];
        attr(&block[..block.find("</a>").unwrap_or(block.len())], "href")
    });
    let by_artist = |link: String| album_of(&link).filter(|(a, _)| norm(a) == norm(artist)).map(|(_, album)| album);
    source.and_then(by_artist).or_else(|| attrs(html, "href").find_map(by_artist)).unwrap_or_default()
}

/// scrape a track page; `artist`/`title` need not be exact because last.fm redirects to the real page
pub fn track_info(artist: &str, title: &str) -> Option<Match> {
    track_info_why(artist, title).ok()
}

pub fn track_info_why(artist: &str, title: &str) -> Result<Match, String> {
    if artist.trim().is_empty() || title.trim().is_empty() {
        return Err("no artist or title to look up".into());
    }
    let (final_url, html) = fetch(&format!("https://www.last.fm/music/{}/_/{}", enc(artist), enc(title)))?;
    parse_track(&final_url, &html).ok_or_else(|| "the page was loaded but no song was found on it (last.fm may have changed its pages)".into())
}

fn parse_track(final_url: &str, html: &str) -> Option<Match> {
    // The address alone proves nothing: it is there on an error page too, and then only repeats what was asked for.
    meta(html, "og:title")?;
    // exact names: the canonical address, then the one last.fm ended up at, then the play-button attributes
    let (artist, title) = meta(html, "og:url")
        .and_then(|u| song_of(&u))
        .or_else(|| song_of(final_url))
        .or_else(|| Some((attr(html, "data-artist-name")?, attr(html, "data-track-name")?)))?;
    let album = album_from(html, &artist);
    Some(Match { artist, title, album, cover: page_cover(html).unwrap_or_default() })
}

pub fn search(artist: &str, title: &str) -> Vec<Match> {
    let q = if artist.trim().is_empty() { title.trim().to_string() } else { format!("{} {}", artist.trim(), title.trim()) };
    let Ok((_, html)) = fetch(&format!("https://www.last.fm/search/tracks?q={}", enc(&q))) else {
        return vec![];
    };
    let mut found = parse_rows(&html);
    // last.fm lists many mislabelled uploads ("Artist - Artist Song (Official audio)"): the real song goes first
    found.sort_by_key(|m| std::cmp::Reverse(score(m, artist, title)));
    found.truncate(10);
    found
}

/// The songs in a list on a page, without duplicates. Known songs come with their album and cover.
fn parse_rows(html: &str) -> Vec<Match> {
    let mut out: Vec<Match> = Vec::new();
    for row in html.split("<tr").skip(1) {
        let row = &row[..row.find("</tr>").unwrap_or(row.len())];
        let Some((artist, title)) = attrs(row, "href").find_map(|l| song_of(&l)) else { continue };
        if out.iter().any(|m| m.artist == artist && m.title == title) {
            continue;
        }
        let album = attrs(row, "href").find_map(|l| album_of(&l)).map(|(_, album)| album).unwrap_or_default();
        // the list has tiny pictures; the same address with another size is the full one
        let cover = attrs(row, "src").find(|u| u.contains("/i/u/") && real_cover(u)).map(|u| full_size(&u)).unwrap_or_default();
        out.push(Match { artist, title, album, cover });
    }
    out
}

/// `.../i/u/64s/<picture>` -> `.../i/u/ar0/<picture>`
fn full_size(url: &str) -> String {
    match url.split_once("/i/u/").and_then(|(host, rest)| Some((host, rest.split_once('/')?.1))) {
        Some((host, picture)) => format!("{host}/i/u/ar0/{picture}"),
        None => url.to_string(),
    }
}

/// how well a search result fits what was asked for
fn score(m: &Match, artist: &str, title: &str) -> i32 {
    let fit = |found: &str, want: &str| match (norm(found), norm(want)) {
        (_, w) if w.is_empty() => 0,
        (f, w) if f == w => 8,
        (f, w) if !f.is_empty() && (f.contains(&w) || w.contains(&f)) => 3,
        _ => 0,
    };
    let nobody = matches!(norm(&m.artist).as_str(), "" | "unknown" | "unknownartist" | "variousartists");
    fit(&m.artist, artist) + fit(&m.title, title) + 2 * !m.cover.is_empty() as i32 + 2 * !m.album.is_empty() as i32 - 8 * nobody as i32
}

pub fn album_cover(artist: &str, album: &str) -> Option<String> {
    let (_, html) = fetch(&format!("https://www.last.fm/music/{}/{}", enc(artist), enc(album))).ok()?;
    page_cover(&html)
}

/// what everybody can see of a user: the totals and the first few favourites of all time
#[derive(Default)]
pub struct UserPage {
    pub info: Option<UserInfo>,
    pub artists: Vec<Top>,
    pub tracks: Vec<Top>,
    pub albums: Vec<Top>,
}

pub fn user_page(user: &str) -> Result<UserPage, String> {
    let (url, html) = fetch(&format!("https://www.last.fm/user/{}", enc(user)))?;
    let mut page = parse_user(&html, user).ok_or("the page was loaded but no profile was found on it (last.fm may have changed its pages)")?;
    if let Some(i) = page.info.as_mut() {
        i.url = url;
    }
    Ok(page)
}

/// the text of the first element after `mark` that has any
fn text_after(html: &str, mark: &str) -> Option<String> {
    let rest = &html[html.find(mark)? + mark.len()..];
    let rest = &rest[rest.find('>')? + 1..];
    rest.split('<').map(|p| p.rsplit('>').next().unwrap_or("").trim()).find(|t| !t.is_empty()).map(unescape)
}

/// "20 Nov 2002" in seconds since 1970
fn date(s: &str) -> Option<i64> {
    let mut parts = s.split_whitespace();
    let d: i64 = parts.next()?.parse().ok()?;
    let month = parts.next()?.get(..3)?.to_lowercase();
    let m = "janfebmaraprmayjunjulaugsepoctnovdec".find(&month).filter(|i| i % 3 == 0)? as i64 / 3 + 1;
    let y: i64 = parts.next()?.parse().ok()?;
    // the year starts in March, so that the leap day is its last
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some((y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719468) * 86400)
}

fn parse_user(html: &str, user: &str) -> Option<UserPage> {
    let name = text_after(html, "class=\"header-title\"")?;
    let section = |id: &str| {
        let s = &html[html.find(&format!("id=\"{id}\"")).unwrap_or(html.len())..];
        &s[..s.find("</section>").unwrap_or(s.len())]
    };
    let grid = |id: &str| -> Vec<Vec<String>> {
        section(id).split("grid-items-item-main-text").skip(1).filter_map(|b| music_path(&attr(b, "href")?)).collect()
    };
    let top = |name: String, sub: String| Top { name, sub, plays: 0 };
    let total = html.find("header-metadata-title").and_then(|i| text_after(&html[i..], "header-metadata-display"));
    let since = html.split("scrobbling since").nth(1).and_then(|s| s.split('<').next());
    let info = UserInfo {
        name: if norm(&name) == norm(user) { name } else { user.to_string() },
        realname: text_after(html, "header-title-display-name").unwrap_or_default(),
        country: String::new(),
        url: String::new(),
        image: html.find("class=\"header-avatar\"").and_then(|i| attr(&html[i..], "src")).filter(|u| u.starts_with("http")).unwrap_or_default(),
        playcount: total.map(|t| t.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|t| t.parse().ok()).unwrap_or(0),
        registered: since.and_then(date).unwrap_or(0),
    };
    Some(UserPage {
        info: Some(info),
        artists: grid("top-artists").into_iter().filter_map(|p| Some(top(p.into_iter().next()?, String::new()))).collect(),
        albums: grid("top-albums").into_iter().filter(|p| p.len() > 1).map(|mut p| top(p.remove(1), p.remove(0))).collect(),
        tracks: parse_rows(section("top-tracks")).into_iter().map(|m| top(m.title, m.artist)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a profile the way last.fm shows it to visitors (December 2026), cut down to the parts that matter
    #[test]
    fn reads_a_public_profile() {
        let grid = |links: &[&str]| links.iter().map(|l| format!("<li><a href=\"/x\"></a><p class=\"grid-items-item-main-text\"\n>\n<a href=\"{l}\" title=\"x\">x</a></p></li>")).collect::<String>();
        let html = format!(
            r#"<div class="header-avatar"><span class=" avatar "><img src="https://lastfm-img.freetls.fastly.net/i/u/avatar170s/b2.png" alt="x"></span></div>
            <h1 class="header-title">
                <a href="/user/RJ" >RJ</a></h1><span class="header-title-display-name">Richard J&#39;s
            </span><span class="header-scrobble-since">• scrobbling since 20 Nov 2002
            </span><h4 class="header-metadata-title">Scrobbles</h4><div class="
                header-metadata-display
            "><p title="That&#39;s an average"
            > 152,330</p></div><h4 class="header-metadata-title">Artists</h4><div class="header-metadata-display"><p> 12</p></div>
            <section id="top-artists" class="x">{}</section><section id="top-albums" class="x">{}</section>
            <section id="top-tracks" class="x"><table><tr class="a"><td><a href="/music/Dire+Straits/_/Sultans+of+Swing">x</a></td></tr></table></section>
            <table><tr><td><a href="/music/Not/_/Yours">x</a></td></tr></table>"#,
            grid(&["/music/Dream+Theater", "/music/AC%2FDC"]),
            grid(&["/music/Snoop+Dogg/Doggystyle"]),
        );
        let p = parse_user(&html, "rj").unwrap();
        let i = p.info.unwrap();
        assert_eq!((i.name.as_str(), i.realname.as_str(), i.playcount), ("RJ", "Richard J's", 152330));
        assert_eq!(i.registered, 1037750400);
        assert!(i.image.ends_with("/b2.png"));
        let names = |l: &[Top]| l.iter().map(|t| format!("{}|{}", t.name, t.sub)).collect::<Vec<_>>();
        assert_eq!(names(&p.artists), ["Dream Theater|", "AC/DC|"]);
        assert_eq!(names(&p.albums), ["Doggystyle|Snoop Dogg"]);
        assert_eq!(names(&p.tracks), ["Sultans of Swing|Dire Straits"]);
        assert!(parse_user("<html>something else</html>", "rj").is_none());
        assert_eq!((date("1 Jan 1970"), date("29 Feb 2024"), date("soon")), (Some(0), Some(1709164800), None));
    }

    /// asks last.fm itself: `cargo test real_profile -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn a_real_profile_can_be_read() {
        let p = user_page("RJ").unwrap();
        let i = p.info.unwrap();
        println!("{i:?}\n{:?}\n{:?}\n{:?}", p.artists, p.albums, p.tracks);
        assert!(i.playcount > 100_000 && i.registered > 0 && !i.image.is_empty() && !p.artists.is_empty() && !p.albums.is_empty() && !p.tracks.is_empty());
    }

    const NO_COVER: &str = "https://lastfm-img.freetls.fastly.net/i/u/64s/4128a6eb29f94943c9d206c08e625904.jpg";

    /// a song page the way last.fm writes it (December 2026), cut down to the parts that matter
    fn page(artist: &str, title: &str, cover: &str, album: &str) -> String {
        format!(
            r#"<!doctype html><title>x</title><link rel="canonical" href="/music/{artist}/_/{title}" data-replaceable-head-tag />
            <meta property="og:title"           content="x | Last.fm" data-replaceable-head-tag>
            <meta property="og:url"             content="https://www.last.fm/music/{artist}/_/{title}" data-replaceable-head-tag />
            <meta property="og:image"           content="{cover}" data-replaceable-head-tag>
            <a href="/music/{artist}/+albums">albums</a><a href="/music/{artist}/_/Other">other</a>{album}"#
        )
    }

    fn source_album(href: &str) -> String {
        format!(r#"<h4 class="source-album-name" itemprop="name"><a href="{href}" class="link-block-target" itemprop="url" >x</a></h4>"#)
    }

    #[test]
    fn encodes_and_decodes_segments() {
        assert_eq!(enc("AC/DC & Co"), "AC%2FDC+%26+Co");
        assert_eq!(dec("AC%2FDC+%26+Co"), "AC/DC & Co");
        assert_eq!(dec("100%"), "100%");
        assert_eq!(unescape("Guns N&#39; Roses &amp; Fr&#x65;nds &amp;lt; AT&T &quot;x&quot; &"), "Guns N' Roses & Frends &lt; AT&T \"x\" &");
    }

    #[test]
    fn reads_a_song_page() {
        let cover = "https://lastfm-img.freetls.fastly.net/i/u/ar0/b0ce31385dc243dbb08ac107a2458661.jpg";
        let html = page("Simon+&amp;+Garfunkel", "Mrs.+Robinson", cover, &source_album("/music/Simon+&amp;+Garfunkel/Greatest+Hits"));
        let m = parse_track("https://www.last.fm/music/simon+%26+garfunkel/_/mrs.+robinson", &html).unwrap();
        assert_eq!((m.artist.as_str(), m.title.as_str(), m.album.as_str(), m.cover.as_str()), ("Simon & Garfunkel", "Mrs. Robinson", "Greatest Hits", cover));
        // the page writes the name differently from how it is asked for
        let html = page("P!nk", "So+What", cover, r#"<a href="/music/Other/Album">a</a><a href="/music/P!nk/Funhouse">b</a>"#);
        assert_eq!(parse_track("https://www.last.fm/music/P%21nk/_/So+What", &html).unwrap().album, "Funhouse");
        // a song without a cover has a picture of a star
        let html = page("A", "B", &full_size(NO_COVER), "");
        let m = parse_track("https://www.last.fm/music/A/_/B", &html).unwrap();
        assert_eq!((m.album.as_str(), m.cover.as_str()), ("", ""));
    }

    #[test]
    fn a_captcha_is_not_a_song() {
        let html = "<!DOCTYPE html><html lang=\"en\"><head><title>Client Challenge</title></head><body></body></html>";
        assert!(is_challenge(html));
        assert!(parse_track("https://www.last.fm/music/queen/_/bohemian+rhapsody", html).is_none());
        assert!(!is_challenge(&page("A", "B", "", "")));
    }

    #[test]
    fn search_puts_the_real_song_first() {
        let row = |album: &str, image: &str, artist: &str, title: &str| {
            format!(
                r#"<tr class="chartlist-row"><td>{album}<img src="{image}" alt="x"/></td><td class="chartlist-name"><a href="/music/{artist}/_/{title}" title="x">x</a></td>
                <td class="chartlist-artist"><a href="/music/{artist}" title="x">x</a></td></tr>"#
            )
        };
        let html = [
            row("", NO_COVER, "Daft+Punk", "Daft+Punk+Digital+Love"),
            row("", NO_COVER, "%5Bunknown%5D", "Digital+Love"),
            row("", NO_COVER, "Daft+Punk", "Daft+Punk+Digital+Love"),
            row(r#"<a href="/music/Daft+Punk/Discovery">"#, "https://lastfm-img.freetls.fastly.net/i/u/64s/938222f5dd7c4af1818c353234bcd9a7.jpg", "Daft+Punk", "Digital+Love"),
        ]
        .concat();
        let mut rows = parse_rows(&html);
        assert_eq!(rows.len(), 3, "the same song is listed once");
        assert_eq!(rows[0].cover, "");
        rows.sort_by_key(|m| std::cmp::Reverse(score(m, "daft punk", "digital love")));
        let m = &rows[0];
        assert_eq!((m.title.as_str(), m.album.as_str()), ("Digital Love", "Discovery"));
        assert_eq!(m.cover, "https://lastfm-img.freetls.fastly.net/i/u/ar0/938222f5dd7c4af1818c353234bcd9a7.jpg");
        assert_eq!(rows[2].artist, "[unknown]");
    }

    #[test]
    fn tells_links_apart() {
        assert_eq!(song_of("https://www.last.fm/music/AC%2FDC/_/T.N.T.?x=1"), Some(("AC/DC".into(), "T.N.T.".into())));
        assert_eq!(album_of("/music/Adele/25"), Some(("Adele".into(), "25".into())));
        for other in ["/music/Adele", "/music/Adele/+albums", "/music/Adele/_/Hello", "/music/", "/user/x"] {
            assert_eq!(album_of(other), None, "{other}");
        }
    }
}
