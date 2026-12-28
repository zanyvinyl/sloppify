use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

const API: &str = "https://ws.audioscrobbler.com/2.0/";

#[derive(Clone, Default)]
pub struct Creds {
    pub key: String,
    pub secret: String,
    pub session: String,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Match {
    pub artist: String,
    pub title: String,
    pub album: String,
    #[serde(default)]
    pub cover: String,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct MatchEntry {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub manual: bool,
    #[serde(default)]
    pub cover_url: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct ScrobbleEntry {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub timestamp: i64,
    pub duration: u32,
}

type Params = BTreeMap<String, String>;

fn p(pairs: &[(&str, &str)]) -> Params {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn sign(params: &Params, secret: &str) -> String {
    let mut s = String::new();
    for (k, v) in params {
        if k == "format" || k == "callback" {
            continue;
        }
        s.push_str(k);
        s.push_str(v);
    }
    s.push_str(secret);
    format!("{:x}", md5::compute(s.as_bytes()))
}

fn parse(res: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    let v = match res {
        Ok(r) => r.into_json::<Value>().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, r)) => {
            let v = r.into_json::<Value>().unwrap_or(Value::Null);
            return Err(v["message"].as_str().unwrap_or("request failed").to_string());
        }
        Err(e) => return Err(e.to_string()),
    };
    if v.get("error").is_some() {
        return Err(v["message"].as_str().unwrap_or("last.fm error").to_string());
    }
    Ok(v)
}

fn get(params: Params) -> Result<Value, String> {
    let mut req = ureq::get(API)
        .timeout(Duration::from_secs(15))
        .query("format", "json");
    for (k, v) in &params {
        req = req.query(k, v);
    }
    parse(req.call())
}

fn post(mut params: Params, secret: &str) -> Result<Value, String> {
    let sig = sign(&params, secret);
    params.insert("api_sig".into(), sig);
    params.insert("format".into(), "json".into());
    let pairs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    parse(
        ureq::post(API)
            .timeout(Duration::from_secs(15))
            .send_form(&pairs),
    )
}

pub fn get_token(key: &str, secret: &str) -> Result<String, String> {
    let mut m = p(&[("method", "auth.getToken"), ("api_key", key)]);
    let sig = sign(&m, secret);
    m.insert("api_sig".into(), sig);
    let v = get(m)?;
    v["token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "no token returned".to_string())
}

pub fn auth_url(key: &str, token: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={key}&token={token}")
}

pub fn get_session(key: &str, secret: &str, token: &str) -> Result<(String, String), String> {
    let mut m = p(&[
        ("method", "auth.getSession"),
        ("api_key", key),
        ("token", token),
    ]);
    let sig = sign(&m, secret);
    m.insert("api_sig".into(), sig);
    let v = get(m)?;
    let name = v["session"]["name"].as_str().unwrap_or("").to_string();
    let sk = v["session"]["key"]
        .as_str()
        .ok_or_else(|| "no session returned, did you authorize the app?".to_string())?
        .to_string();
    Ok((name, sk))
}

/// api first (when a key is set and allowed to do lookups), then the website scraper
pub fn track_info(key: &str, artist: &str, title: &str) -> Option<Match> {
    if !key.is_empty() {
        if let Some(m) = track_info_api(key, artist, title) {
            return Some(m);
        }
    }
    crate::lfmweb::track_info(artist, title)
}

fn track_info_api(key: &str, artist: &str, title: &str) -> Option<Match> {
    let v = get(p(&[
        ("method", "track.getInfo"),
        ("api_key", key),
        ("artist", artist),
        ("track", title),
        ("autocorrect", "1"),
    ]))
    .ok()?;
    let t = &v["track"];
    Some(Match {
        artist: t["artist"]["name"].as_str()?.to_string(),
        title: t["name"].as_str()?.to_string(),
        album: t["album"]["title"].as_str().unwrap_or("").to_string(),
        cover: best_image(&t["album"]["image"]),
    })
}

/// last.fm's pictures for "there is no cover" (an older and a newer one)
const PLACEHOLDERS: [&str; 2] = ["2a96cbd8b46e442fc41c2b86b821562f", "4128a6eb29f94943c9d206c08e625904"];

/// whether an address is last.fm's stand-in for a missing cover
pub fn is_star(u: &str) -> bool {
    PLACEHOLDERS.iter().any(|p| u.contains(p))
}

/// whether an address is the picture of an album, not a stand-in or somebody's profile picture
pub fn real_cover(u: &str) -> bool {
    u.starts_with("http") && !is_star(u) && !u.contains("/avatar") && !u.contains("default_") && !u.contains("/static/images/")
}

pub fn best_image(v: &Value) -> String {
    v.as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .filter_map(|i| i["#text"].as_str())
                .find(|u| u.starts_with("http") && !is_star(u))
        })
        .unwrap_or("")
        .to_string()
}

pub fn album_cover(key: &str, artist: &str, album: &str) -> Option<String> {
    if !key.is_empty() {
        if let Ok(v) = get(p(&[
            ("method", "album.getInfo"),
            ("api_key", key),
            ("artist", artist),
            ("album", album),
            ("autocorrect", "1"),
        ])) {
            let u = best_image(&v["album"]["image"]);
            if !u.is_empty() {
                return Some(u);
            }
        }
    }
    crate::lfmweb::album_cover(artist, album)
}

pub fn find_cover(key: &str, artist: &str, title: &str, album: &str) -> Option<String> {
    if !album.is_empty() {
        if let Some(u) = album_cover(key, artist, album) {
            return Some(u);
        }
    }
    track_info(key, artist, title).map(|m| m.cover).filter(|u| !u.is_empty())
}

pub fn download(url: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let dir = crate::config::cache_dir().join("remote");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("{:x}", md5::compute(url.as_bytes())));
    if let Ok(b) = std::fs::read(&file) {
        if image::guess_format(&b).is_ok() {
            return Some(b);
        }
        // an error page was saved instead of a picture: fetch it again
        let _ = std::fs::remove_file(&file);
    }
    // one more try, since a single dropped connection would leave the song without a cover
    for _ in 0..2 {
        let mut buf = Vec::new();
        let got = ureq::get(url)
            .timeout(Duration::from_secs(20))
            .call()
            .ok()
            .and_then(|r| r.into_reader().take(10 << 20).read_to_end(&mut buf).ok());
        if got.is_some() && image::guess_format(&buf).is_ok() {
            let _ = std::fs::write(&file, &buf);
            return Some(buf);
        }
    }
    None
}

#[derive(Clone, Default, Debug)]
pub struct UserInfo {
    pub name: String,
    pub realname: String,
    pub country: String,
    pub url: String,
    pub image: String,
    pub playcount: u64,
    pub registered: i64,
}

#[derive(Clone, Default, Debug)]
pub struct Recent {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub ts: i64,
    pub now: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Top {
    pub name: String,
    pub sub: String,
    pub plays: u64,
}

fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(_) => vec![v.clone()],
        _ => vec![],
    }
}

fn num(v: &Value) -> u64 {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64()).unwrap_or(0)
}

pub fn user_info(key: &str, user: &str) -> Result<UserInfo, String> {
    let v = get(p(&[("method", "user.getInfo"), ("api_key", key), ("user", user)]))?;
    let u = &v["user"];
    Ok(UserInfo {
        name: u["name"].as_str().unwrap_or(user).to_string(),
        realname: u["realname"].as_str().unwrap_or("").to_string(),
        country: u["country"].as_str().unwrap_or("").to_string(),
        url: u["url"].as_str().unwrap_or("").to_string(),
        image: best_image(&u["image"]),
        playcount: num(&u["playcount"]),
        registered: num(&u["registered"]["unixtime"]) as i64,
    })
}

pub fn recent(key: &str, user: &str, page: u32) -> Result<(Vec<Recent>, u32, u64), String> {
    let page_s = page.to_string();
    let v = get(p(&[
        ("method", "user.getRecentTracks"),
        ("api_key", key),
        ("user", user),
        ("limit", "50"),
        ("page", &page_s),
    ]))?;
    let r = &v["recenttracks"];
    let list = items(&r["track"])
        .iter()
        .map(|t| Recent {
            artist: t["artist"]["#text"].as_str().or(t["artist"]["name"].as_str()).unwrap_or("").to_string(),
            title: t["name"].as_str().unwrap_or("").to_string(),
            album: t["album"]["#text"].as_str().unwrap_or("").to_string(),
            ts: num(&t["date"]["uts"]) as i64,
            now: t["@attr"]["nowplaying"].as_str() == Some("true"),
        })
        .collect();
    Ok((list, num(&r["@attr"]["totalPages"]) as u32, num(&r["@attr"]["total"])))
}

pub fn top(key: &str, user: &str, kind: &str, period: &str) -> Result<Vec<Top>, String> {
    let method = match kind {
        "artists" => "user.getTopArtists",
        "tracks" => "user.getTopTracks",
        _ => "user.getTopAlbums",
    };
    let v = get(p(&[
        ("method", method),
        ("api_key", key),
        ("user", user),
        ("period", period),
        ("limit", "50"),
    ]))?;
    let (root, item) = match kind {
        "artists" => ("topartists", "artist"),
        "tracks" => ("toptracks", "track"),
        _ => ("topalbums", "album"),
    };
    Ok(items(&v[root][item])
        .iter()
        .map(|t| Top {
            name: t["name"].as_str().unwrap_or("").to_string(),
            sub: t["artist"]["name"].as_str().unwrap_or("").to_string(),
            plays: num(&t["playcount"]),
        })
        .collect())
}

pub fn search(key: &str, artist: &str, title: &str) -> Vec<Match> {
    let mut m = p(&[
        ("method", "track.search"),
        ("api_key", key),
        ("track", title),
        ("limit", "10"),
    ]);
    if !artist.trim().is_empty() {
        m.insert("artist".into(), artist.to_string());
    }
    let api = if key.is_empty() { Err(String::new()) } else { get(m) };
    let Ok(v) = api else { return crate::lfmweb::search(artist, title) };
    let Some(arr) = v["results"]["trackmatches"]["track"].as_array() else {
        return crate::lfmweb::search(artist, title);
    };
    let found: Vec<Match> = arr.iter()
        .filter_map(|t| {
            Some(Match {
                artist: t["artist"].as_str()?.to_string(),
                title: t["name"].as_str()?.to_string(),
                album: String::new(),
                cover: String::new(),
            })
        })
        .collect();
    if found.is_empty() { crate::lfmweb::search(artist, title) } else { found }
}

/// only the letters and digits, in lower case: for comparing names
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

pub fn strip_number(s: &str) -> &str {
    let t = s.trim_start();
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return s.trim();
    }
    let rest = &t[digits..];
    let trimmed = rest.trim_start_matches(|c: char| c == '.' || c == '-' || c == '_' || c == ')' || c == ' ');
    if trimmed.len() == rest.len() {
        return s.trim();
    }
    trimmed.trim()
}

pub fn clean(s: &str, strip_feat: bool) -> String {
    let mut noise = vec![
        "official", "video", "lyric", "audio", "remaster", "hd", "hq", "explicit", "visualizer",
        "4k", "clean", "mv", "youtube",
    ];
    if strip_feat {
        noise.extend(["feat", "ft.", "with "]);
    }
    let mut out = String::new();
    let mut buf = String::new();
    let mut open: Option<char> = None;
    for ch in s.chars() {
        match (open, ch) {
            (None, '(') | (None, '[') => {
                open = Some(ch);
                buf.clear();
            }
            (Some('('), ')') | (Some('['), ']') => {
                let l = buf.to_lowercase();
                if !noise.iter().any(|n| l.contains(n)) {
                    out.push(open.unwrap());
                    out.push_str(&buf);
                    out.push(ch);
                }
                open = None;
            }
            (Some(_), _) => buf.push(ch),
            (None, _) => out.push(ch),
        }
    }
    if let Some(o) = open {
        out.push(o);
        out.push_str(&buf);
    }
    strip_number(&out).trim().trim_end_matches('-').trim().to_string()
}

fn from_filename(path: &str) -> Option<(String, String)> {
    let stem = std::path::Path::new(path).file_stem()?.to_string_lossy().to_string();
    let stem = strip_number(&stem).to_string();
    let (a, t) = stem.split_once(" - ")?;
    Some((a.trim().to_string(), clean(t, true)))
}

/// "Daft Punk - Digital Love" by Daft Punk is called "Digital Love"
fn without_artist<'a>(title: &'a str, artist: &str) -> &'a str {
    match title.split_once(" - ") {
        Some((a, t)) if !norm(t).is_empty() && norm(a) == norm(artist) => t.trim(),
        _ => title,
    }
}

/// last.fm has a page for every misspelled song somebody ever listened to. Real ones have an album or a cover.
fn well_known(m: &Match) -> bool {
    !m.album.is_empty() || !m.cover.is_empty()
}

fn finish(m: Match, tag_album: &str) -> MatchEntry {
    MatchEntry {
        album: if m.album.is_empty() { tag_album.to_string() } else { m.album },
        artist: m.artist,
        title: m.title,
        manual: false,
        cover_url: m.cover,
    }
}

pub fn auto_match(
    key: &str,
    path: &str,
    artist: &str,
    title: &str,
    album: &str,
) -> Option<MatchEntry> {
    let unknown = artist.trim().is_empty() || artist.to_lowercase().contains("unknown");
    let ct = clean(without_artist(title, artist), true);
    let mut cands: Vec<(String, String)> = Vec::new();
    if !unknown && !ct.is_empty() {
        cands.push((artist.trim().to_string(), ct.clone()));
    }
    if !unknown && artist.contains(", ") && !ct.is_empty() {
        cands.push((artist.split(", ").next().unwrap_or("").to_string(), ct.clone()));
    }
    if let Some(c) = from_filename(path).filter(|c| !cands.contains(c)) {
        cands.push(c);
    }
    // a page nobody else listens to is only used when nothing better turns up
    let mut obscure = None;
    for (a, t) in &cands {
        match track_info(key, a, t) {
            Some(m) if well_known(&m) => return Some(finish(m, album)),
            Some(m) => obscure = obscure.or(Some(m)),
            None => {}
        }
    }
    for (a, t) in &cands {
        let best = search(key, a, t).into_iter().take(5).find(|r| similar(&r.artist, a) && similar(&r.title, t));
        if let Some(r) = best {
            // (results from the website already have everything)
            let m = if well_known(&r) { r } else { track_info(key, &r.artist, &r.title).unwrap_or(r) };
            if well_known(&m) || obscure.is_none() {
                return Some(finish(m, album));
            }
        }
    }
    if let Some(m) = obscure {
        return Some(finish(m, album));
    }
    if ct.is_empty() {
        return None;
    }
    let results = search(key, "", &ct);
    let pick = results
        .iter()
        .find(|r| !unknown && similar(&r.artist, artist))
        .or_else(|| if unknown { results.first() } else { None })
        .cloned()?;
    let m = if well_known(&pick) { pick } else { track_info(key, &pick.artist, &pick.title).unwrap_or(pick) };
    Some(finish(m, album))
}

pub fn now_playing(c: &Creds, artist: &str, title: &str, album: &str, duration: u32) -> Result<(), String> {
    let mut m = p(&[
        ("method", "track.updateNowPlaying"),
        ("api_key", &c.key),
        ("sk", &c.session),
        ("artist", artist),
        ("track", title),
    ]);
    if !album.is_empty() {
        m.insert("album".into(), album.to_string());
    }
    if duration > 0 {
        m.insert("duration".into(), duration.to_string());
    }
    post(m, &c.secret).map(|_| ())
}

/// Sends listens, 50 at a time. Also tells how many of them arrived when a later part fails.
pub fn scrobble(c: &Creds, entries: &[ScrobbleEntry]) -> (usize, Result<(), String>) {
    let mut sent = 0;
    for chunk in entries.chunks(50) {
        let mut m = p(&[
            ("method", "track.scrobble"),
            ("api_key", &c.key),
            ("sk", &c.session),
        ]);
        for (i, e) in chunk.iter().enumerate() {
            m.insert(format!("artist[{i}]"), e.artist.clone());
            m.insert(format!("track[{i}]"), e.title.clone());
            m.insert(format!("timestamp[{i}]"), e.timestamp.to_string());
            if !e.album.is_empty() {
                m.insert(format!("album[{i}]"), e.album.clone());
            }
            if e.duration > 0 {
                m.insert(format!("duration[{i}]"), e.duration.to_string());
            }
        }
        if let Err(e) = post(m, &c.secret) {
            return (sent, Err(e));
        }
        sent += chunk.len();
    }
    (sent, Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_titles() {
        assert_eq!(clean("01 - Song Name (Official Video)", true), "Song Name");
        assert_eq!(clean("Song [Remastered 2011]", false), "Song");
        assert_eq!(clean("Song (feat. Someone)", true), "Song");
        assert_eq!(clean("Song (feat. Someone)", false), "Song (feat. Someone)");
        assert_eq!(clean("Song (Live at Wembley)", true), "Song (Live at Wembley)");
    }

    #[test]
    fn artist_in_the_title() {
        assert_eq!(without_artist("Daft Punk - Digital Love", "daft punk"), "Digital Love");
        assert_eq!(without_artist("Up - Down", "Daft Punk"), "Up - Down");
        assert_eq!(without_artist("Daft Punk - ", "Daft Punk"), "Daft Punk - ");
        assert!(!real_cover("https://lastfm-img.freetls.fastly.net/i/u/ar0/4128a6eb29f94943c9d206c08e625904.jpg"));
        assert!(real_cover("https://lastfm-img.freetls.fastly.net/i/u/ar0/938222f5dd7c4af1818c353234bcd9a7.jpg"));
    }

    #[test]
    fn filename_guess() {
        let r = from_filename("/music/03. Daft Punk - Digital Love.mp3").unwrap();
        assert_eq!(r, ("Daft Punk".to_string(), "Digital Love".to_string()));
        assert!(from_filename("/music/track.mp3").is_none());
    }

    #[test]
    fn signs_like_the_docs() {
        let m = p(&[("method", "auth.getSession"), ("api_key", "k"), ("token", "t")]);
        let expect = format!("{:x}", md5::compute("api_keykmethodauth.getSessiontokentsecret"));
        assert_eq!(sign(&m, "secret"), expect);
    }
}
