//! Local scraper for last.fm's public pages. The API's info calls (track.getInfo, track.search,
//! album.getInfo) need a paid key, so matching and covers fall back to reading the website.
//! Scrobbling and now-playing still use the API. Everything here is best effort: the markup can
//! change, so each piece is parsed from several places and a failure just means "no match".
use crate::lastfm::Match;
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:120.0) Gecko/20100101 Firefox/120.0";
const PLACEHOLDER: &str = "2a96cbd8b46e442fc41c2b86b821562f";

/// (final url after redirects, page text) or the reason it failed
fn fetch(url: &str) -> Result<(String, String), String> {
    use std::io::Read;
    let resp = ureq::get(url)
        .set("User-Agent", UA)
        .set("Accept", "text/html,application/xhtml+xml")
        .set("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("last.fm answered with error {c}"),
            e => format!("no connection to last.fm ({e})"),
        })?;
    let final_url = resp.get_url().to_string();
    let mut s = String::new();
    resp.into_reader().take(3 << 20).read_to_string(&mut s).map_err(|e| format!("could not read the page ({e})"))?;
    // links on the page are read the same way whether they are relative or absolute
    Ok((final_url, s.replace("href=\"https://www.last.fm/", "href=\"/")))
}

/// `/music/<artist>/_/<track>` anywhere in a url
fn names_from_url(u: &str) -> Option<(String, String)> {
    let rest = u.split("/music/").nth(1)?;
    let p: Vec<&str> = rest.split(['/', '?', '#']).collect();
    if p.len() >= 3 && p[1] == "_" && !p[0].is_empty() && !p[2].is_empty() {
        Some((dec(p[0]), dec(p[2])))
    } else {
        None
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
        let hex = if b[i] == b'%' && i + 2 < b.len() {
            std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        } else {
            None
        };
        match (b[i], hex) {
            (_, Some(v)) => {
                out.push(v);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// value of `name="..."` (first occurrence at or after `from`)
fn attr(html: &str, name: &str) -> Option<String> {
    let pat = format!("{name}=\"");
    let i = html.find(&pat)? + pat.len();
    let j = html[i..].find('"')?;
    Some(unescape(&html[i..i + j]))
}

fn meta(html: &str, prop: &str) -> Option<String> {
    let i = html.find(&format!("property=\"{prop}\""))?;
    let start = html[..i].rfind('<')?;
    let end = i + html[i..].find('>')?;
    attr(&html[start..end], "content")
}

/// every `/music/<artist>/_/<track>` link on the page, in order, without duplicates
fn track_links(html: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("href=\"/music/") {
        let s = &rest[i + 13..];
        let Some(j) = s.find('"') else { break };
        let href = &s[..j];
        rest = &s[j..];
        let parts: Vec<&str> = href.split('/').collect();
        if parts.len() == 3 && parts[1] == "_" {
            let (a, t) = (dec(parts[0]), dec(parts[2]));
            if !a.is_empty() && !t.is_empty() && !out.iter().any(|(x, y)| *x == a && *y == t) {
                out.push((a, t));
            }
        }
    }
    out
}

fn good_image(u: &str) -> bool {
    u.starts_with("http") && !u.contains(PLACEHOLDER) && !u.contains("/avatar") && !u.contains("default_")
}

/// the first album link `/music/<artist>/<album>` that is not a "+section" page
fn album_from(html: &str, artist: &str) -> String {
    let prefix = format!("href=\"/music/{}/", enc(artist));
    let mut rest = html;
    while let Some(i) = rest.find(&prefix) {
        let s = &rest[i + prefix.len()..];
        let Some(j) = s.find('"') else { break };
        let seg = &s[..j];
        rest = &s[j..];
        if seg.is_empty() || seg == "_" || seg.starts_with('+') || seg.contains('/') || seg.starts_with("_") {
            continue;
        }
        return dec(seg);
    }
    String::new()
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
    // exact names: the address last.fm ended up at, then the play-button attributes, then the canonical link
    let mut names = names_from_url(&final_url);
    if names.is_none() {
        if let (Some(a), Some(t)) = (attr(&html, "data-artist-name"), attr(&html, "data-track-name")) {
            names = Some((a, t));
        }
    }
    if names.is_none() {
        if let Some(c) = html.find("rel=\"canonical\"") {
            let tag_end = c + html[c..].find('>').unwrap_or(0);
            let tag_start = html[..c].rfind('<').unwrap_or(0);
            names = attr(&html[tag_start..tag_end], "href").and_then(|h| names_from_url(&h));
        }
    }
    let Some((a, t)) = names else { return Err("the page was loaded but no song was found on it (last.fm may have changed its pages, or it asked for a captcha)".into()) };
    let album = attr(&html, "data-album-name").unwrap_or_else(|| album_from(&html, &a));
    let cover = meta(&html, "og:image").filter(|u| good_image(u)).unwrap_or_default();
    Ok(Match { artist: a, title: t, album, cover })
}

pub fn search(artist: &str, title: &str) -> Vec<Match> {
    let q = if artist.trim().is_empty() { title.trim().to_string() } else { format!("{} {}", artist.trim(), title.trim()) };
    let Ok((_, html)) = fetch(&format!("https://www.last.fm/search/tracks?q={}", enc(&q))) else {
        return vec![];
    };
    track_links(&html)
        .into_iter()
        .take(10)
        .map(|(artist, title)| Match { artist, title, album: String::new(), cover: String::new() })
        .collect()
}

pub fn album_cover(artist: &str, album: &str) -> Option<String> {
    let (_, html) = fetch(&format!("https://www.last.fm/music/{}/{}", enc(artist), enc(album))).ok()?;
    meta(&html, "og:image").filter(|u| good_image(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_segments() {
        assert_eq!(enc("AC/DC & Co"), "AC%2FDC+%26+Co");
        assert_eq!(dec("AC%2FDC+%26+Co"), "AC/DC & Co");
        assert_eq!(dec("100%"), "100%");
    }

    #[test]
    fn finds_track_links() {
        let h = r#"<a href="/music/Adele/_/Hello">x</a><a href="/music/Adele/_/Hello">y</a><a href="/music/Adele/25">z</a>"#;
        assert_eq!(track_links(h), vec![("Adele".to_string(), "Hello".to_string())]);
        assert_eq!(album_from(h, "Adele"), "25");
    }
}
