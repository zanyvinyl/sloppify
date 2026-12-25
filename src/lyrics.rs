use crate::config;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Word {
    pub t: f32,
    pub end: f32,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Line {
    pub t: f32,
    pub end: f32,
    pub text: String,
    pub words: Vec<Word>,
}

#[derive(Clone, Default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub word_synced: bool,
    pub source: String,
}

fn parse_clock(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("ms") {
        return v.trim().parse::<f32>().ok().map(|x| x / 1000.0);
    }
    if let Some(v) = s.strip_suffix('s') {
        return v.trim().parse::<f32>().ok();
    }
    if let Some(v) = s.strip_suffix('h') {
        return v.trim().parse::<f32>().ok().map(|x| x * 3600.0);
    }
    if let Some(v) = s.strip_suffix('m') {
        return v.trim().parse::<f32>().ok().map(|x| x * 60.0);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let mut total = 0.0;
    for p in &parts {
        total = total * 60.0 + p.trim().parse::<f32>().ok()?;
    }
    Some(total)
}

pub fn parse_lrc(text: &str) -> Lyrics {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines: Vec<Line> = Vec::new();
    let mut synced = false;
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        let mut meta = false;
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            match parse_clock(&rest[1..end]) {
                Some(t) if rest[1..end].contains(':') => times.push(t),
                _ => {
                    meta = true;
                    break;
                }
            }
            rest = rest[end + 1..].trim_start();
        }
        if meta {
            continue;
        }
        let clean: String = {
            let mut o = String::new();
            let mut skip = false;
            for c in rest.chars() {
                match c {
                    '<' => skip = true,
                    '>' if skip => skip = false,
                    _ if !skip => o.push(c),
                    _ => {}
                }
            }
            o
        };
        if times.is_empty() {
            lines.push(Line { text: clean, ..Default::default() });
        } else {
            synced = true;
            for t in times {
                lines.push(Line { t, text: clean.clone(), ..Default::default() });
            }
        }
    }
    if synced {
        lines.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        for i in 0..lines.len() {
            lines[i].end = lines.get(i + 1).map(|n| n.t).unwrap_or(lines[i].t + 5.0);
        }
    }
    Lyrics { lines, synced, word_synced: false, source: String::new() }
}

fn collect_words(node: roxmltree::Node, words: &mut Vec<Word>) {
    for child in node.children() {
        if child.is_element() && child.tag_name().name() == "span" {
            match child.attribute("begin").and_then(parse_clock) {
                Some(wt) => {
                    let we = child.attribute("end").and_then(parse_clock).unwrap_or(wt + 0.3);
                    let txt: String = child.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
                    let txt = txt.replace('\n', " ");
                    if !txt.trim().is_empty() {
                        words.push(Word { t: wt, end: we, text: txt });
                    }
                }
                None => collect_words(child, words),
            }
        } else if child.is_text() {
            let t = child.text().unwrap_or("");
            if !t.is_empty() && t.chars().all(char::is_whitespace) {
                if let Some(last) = words.last_mut() {
                    if !last.text.ends_with(' ') {
                        last.text.push(' ');
                    }
                }
            }
        }
    }
}

pub fn parse_ttml(text: &str) -> Option<Lyrics> {
    let text = text.trim_start_matches('\u{feff}');
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, opts).ok()?;
    let mut lines = Vec::new();
    let mut any_words = false;
    for p in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "p") {
        let mut words: Vec<Word> = Vec::new();
        collect_words(p, &mut words);
        // some files only time the words, not the line around them
        let Some(t) = p.attribute("begin").and_then(parse_clock).or_else(|| words.first().map(|w| w.t)) else { continue };
        let end = p.attribute("end").and_then(parse_clock).or_else(|| words.last().map(|w| w.end)).unwrap_or(t + 5.0);
        // the standard also allows word times that count from the start of their line
        if t > 0.5 && !words.is_empty() && words.iter().all(|w| w.t < t - 0.5 && w.end <= end - t + 0.5) {
            for w in &mut words {
                w.t += t;
                w.end += t;
            }
        }
        let text_all: String = if words.is_empty() {
            p.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>().trim().to_string()
        } else {
            any_words = true;
            words.iter().map(|w| w.text.as_str()).collect::<String>().trim().to_string()
        };
        if text_all.is_empty() && words.is_empty() {
            continue;
        }
        lines.push(Line { t, end, text: text_all, words });
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    Some(Lyrics { lines, synced: true, word_synced: any_words, source: String::new() })
}

pub fn parse_any(text: &str) -> Lyrics {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with('<') {
        if let Some(l) = parse_ttml(text) {
            return l;
        }
    }
    parse_lrc(text)
}

fn cache_path(path: &str, ext: &str) -> std::path::PathBuf {
    let d = config::dir().join("lyrics");
    let _ = std::fs::create_dir_all(&d);
    d.join(format!("{:x}.{ext}", md5::compute(path.as_bytes())))
}

pub fn forget(path: &str) {
    let _ = std::fs::remove_file(cache_path(path, "lrc"));
    let _ = std::fs::remove_file(cache_path(path, "ttml"));
    let _ = std::fs::remove_file(cache_path(path, "nottml"));
    let _ = std::fs::remove_file(cache_path(path, "nolrc"));
}

pub fn import_file(song: &str, src: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    let ext = if text.trim_start().starts_with('<') { "ttml" } else { "lrc" };
    forget(song);
    // a file the user picked themselves is never replaced by an automatic download
    let _ = std::fs::write(cache_path(song, "nottml"), "manual");
    std::fs::write(cache_path(song, ext), text).map_err(|e| e.to_string())
}

fn clock(t: f32) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Writes timed lines as Apple style word-by-word TTML.
pub fn to_ttml(lines: &[Line]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" itunes:timing=\"Word\">\n<body>\n<div>\n",
    );
    for l in lines {
        out.push_str(&format!("<p begin=\"{}\" end=\"{}\">", clock(l.t), clock(l.end)));
        if l.words.is_empty() {
            out.push_str(&escape(&l.text));
        }
        for w in &l.words {
            out.push_str(&format!("<span begin=\"{}\" end=\"{}\">{}</span>", clock(w.t), clock(w.end), escape(w.text.trim_end())));
            if w.text.ends_with(' ') {
                out.push(' ');
            }
        }
        out.push_str("</p>\n");
    }
    out.push_str("</div>\n</body>\n</tt>\n");
    out
}

/// Line-by-line LRC (the format has no standard way to time single words).
pub fn to_lrc(lines: &[Line]) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let stamp = |t: f32| {
            let cs = (t.max(0.0) * 100.0).round() as u64;
            format!("[{:02}:{:02}.{:02}]", cs / 6000, cs / 100 % 60, cs % 100)
        };
        out.push_str(&format!("{}{}\n", stamp(l.t), l.text.trim()));
        // an empty line clears the text during a longer pause
        if lines.get(i + 1).map(|n| n.t - l.end > 3.0).unwrap_or(true) {
            out.push_str(&format!("{}\n", stamp(l.end)));
        }
    }
    out
}

/// Where the lyrics maker keeps unfinished work for a song.
pub fn draft_path(song: &str) -> std::path::PathBuf {
    cache_path(song, "draft.ttml")
}

/// Makes these lyrics the ones shown for a song.
pub fn save_for(song: &str, ttml: &str) -> Result<(), String> {
    forget(song);
    let _ = std::fs::write(cache_path(song, "nottml"), "manual");
    std::fs::write(cache_path(song, "ttml"), ttml).map_err(|e| e.to_string())
}

/// How long to wait before asking again for a song that had no TTML.
const TTML_RETRY_SECS: u64 = 7 * 24 * 3600;

fn ttml_lookup_allowed(path: &str) -> bool {
    let marker = cache_path(path, "nottml");
    match std::fs::metadata(&marker) {
        Err(_) => true,
        Ok(m) => {
            if std::fs::read_to_string(&marker).map(|t| t == "manual").unwrap_or(false) {
                return false;
            }
            m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map(|age| age.as_secs() > TTML_RETRY_SECS)
                .unwrap_or(true)
        }
    }
}

/// The service answers with json `{"ttml": "<tt ...>"}`; a bare xml body is accepted too.
fn extract_ttml(body: &str) -> Option<String> {
    let t = body.trim_start();
    let xml = if t.starts_with('<') {
        t.to_string()
    } else {
        let v: Value = serde_json::from_str(body).ok()?;
        v["ttml"].as_str().or_else(|| v["lyrics"].as_str())?.to_string()
    };
    // only use it if it really parses into timed lines
    parse_ttml(&xml)?;
    Some(xml)
}

fn request_ttml(artist: &str, title: &str, album: &str, duration: u32) -> Result<Option<String>, ()> {
    let mut req = ureq::get("https://lyrics-api.boidu.dev/getLyrics")
        .set("User-Agent", "sloppify/0.3")
        .timeout(Duration::from_secs(12))
        .query("a", artist)
        .query("s", title);
    if !album.is_empty() {
        req = req.query("al", album);
    }
    if duration > 0 {
        req = req.query("d", &duration.to_string());
    }
    match req.call() {
        Ok(r) => Ok(r.into_string().ok().and_then(|b| extract_ttml(&b))),
        Err(ureq::Error::Status(429, _)) => Err(()),
        Err(ureq::Error::Status(code, _)) if code < 500 => Ok(None),
        Err(_) => Err(()),
    }
}

fn has_words(xml: &str) -> bool {
    parse_ttml(xml).map(|l| l.word_synced).unwrap_or(false)
}

/// Word-synced (Apple Music style) lyrics from the community BetterLyrics service.
/// `Err` means the service could not be asked, so the song is tried again next time.
fn fetch_ttml(artist: &str, title: &str, album: &str, duration: u32) -> Result<Option<String>, ()> {
    let first = request_ttml(artist, title, album, duration)?;
    if first.as_deref().map(has_words).unwrap_or(false) || (album.is_empty() && duration == 0) {
        return Ok(first);
    }
    // a different album or length tag can match a release that only has line timing
    match request_ttml(artist, title, "", 0) {
        Ok(Some(x)) if has_words(&x) => Ok(Some(x)),
        _ => Ok(first),
    }
}

fn from_value(v: &Value) -> Option<String> {
    for k in ["syncedLyrics", "plainLyrics"] {
        if let Some(s) = v[k].as_str() {
            if !s.trim().is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn fetch_online(artist: &str, title: &str, album: &str, duration: u32) -> Result<Option<String>, ()> {
    let mut req = ureq::get("https://lrclib.net/api/get")
        .set("User-Agent", "sloppify/0.1")
        .timeout(Duration::from_secs(10))
        .query("artist_name", artist)
        .query("track_name", title);
    if !album.is_empty() {
        req = req.query("album_name", album);
    }
    if duration > 0 {
        req = req.query("duration", &duration.to_string());
    }
    let mut net_err = false;
    match req.call() {
        Ok(r) => {
            if let Ok(v) = r.into_json::<Value>() {
                if let Some(s) = from_value(&v) {
                    return Ok(Some(s));
                }
            }
        }
        Err(ureq::Error::Status(_, _)) => {}
        Err(_) => net_err = true,
    }
    let r = match ureq::get("https://lrclib.net/api/search")
        .set("User-Agent", "sloppify/0.1")
        .timeout(Duration::from_secs(10))
        .query("track_name", title)
        .query("artist_name", artist)
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(_, _)) => return Ok(None),
        Err(_) => return Err(()),
    };
    let Ok(v) = r.into_json::<Value>() else { return Err(()) };
    let Some(arr) = v.as_array() else { return if net_err { Err(()) } else { Ok(None) } };
    for item in arr {
        if item["syncedLyrics"].as_str().map(|s| !s.trim().is_empty()).unwrap_or(false) {
            return Ok(from_value(item));
        }
    }
    Ok(arr.iter().find_map(from_value))
}

/// a real "lrclib has nothing" answer is remembered for 3 days so replays don't hit the network
fn lrc_miss_fresh(path: &str) -> bool {
    std::fs::metadata(cache_path(path, "nolrc"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|e| e < Duration::from_secs(3 * 86400))
        .unwrap_or(false)
}

fn labeled(mut l: Lyrics, src: &str) -> Lyrics {
    l.source = src.into();
    l
}

/// Lyrics already on this computer for a song (next to the file, or saved by the app), as (extension, text).
/// Nothing is looked up online.
pub fn local(path: &str) -> Option<(&'static str, String)> {
    let p = std::path::Path::new(path);
    let files = [
        ("ttml", p.with_extension("ttml")),
        ("lrc", p.with_extension("lrc")),
        ("ttml", cache_path(path, "ttml")),
        ("lrc", cache_path(path, "lrc")),
        ("txt", p.with_extension("txt")),
    ];
    files.into_iter().find_map(|(ext, f)| std::fs::read_to_string(f).ok().map(|t| (ext, t)))
}

pub fn get(
    path: &str,
    artist: &str,
    title: &str,
    album: &str,
    duration: u32,
    online: bool,
    embedded: Option<String>,
) -> Option<Lyrics> {
    let p = std::path::Path::new(path);
    for ext in ["ttml", "lrc"] {
        if let Ok(s) = std::fs::read_to_string(p.with_extension(ext)) {
            return Some(labeled(parse_any(&s), &format!("local .{ext}")));
        }
    }
    if let Ok(s) = std::fs::read_to_string(cache_path(path, "ttml")) {
        return Some(labeled(parse_any(&s), "saved ttml"));
    }
    // a lyrics file the user picked by hand always wins
    let manual = std::fs::read_to_string(cache_path(path, "nottml")).map(|t| t == "manual").unwrap_or(false);
    if manual {
        if let Ok(s) = std::fs::read_to_string(cache_path(path, "lrc")) {
            return Some(labeled(parse_any(&s), "saved"));
        }
    }
    let mut fallback: Option<Lyrics> = None;
    if let Some(s) = embedded {
        let l = labeled(parse_any(&s), "embedded tag");
        if l.synced {
            return Some(l);
        }
        fallback = Some(l);
    }
    // word-synced TTML beats everything that is downloaded, including lyrics saved earlier from lrclib
    if online && ttml_lookup_allowed(path) {
        match fetch_ttml(artist, title, album, duration) {
            Ok(Some(x)) => {
                let _ = std::fs::write(cache_path(path, "ttml"), &x);
                let _ = std::fs::remove_file(cache_path(path, "nottml"));
                return Some(labeled(parse_any(&x), "betterlyrics"));
            }
            Ok(None) => {
                let _ = std::fs::write(cache_path(path, "nottml"), "miss");
            }
            Err(()) => {}
        }
    }
    if let Ok(s) = std::fs::read_to_string(cache_path(path, "lrc")) {
        return Some(labeled(parse_any(&s), "saved"));
    }
    if online && !lrc_miss_fresh(path) {
        match fetch_online(artist, title, album, duration) {
            Ok(Some(s)) => {
                let _ = std::fs::write(cache_path(path, "lrc"), &s);
                let _ = std::fs::remove_file(cache_path(path, "nolrc"));
                return Some(labeled(parse_lrc(&s), "lrclib"));
            }
            Ok(None) => {
                let _ = std::fs::write(cache_path(path, "nolrc"), "miss");
            }
            Err(()) => {}
        }
    }
    if fallback.is_none() {
        if let Ok(s) = std::fs::read_to_string(p.with_extension("txt")) {
            fallback = Some(labeled(parse_lrc(&s), "local .txt"));
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ttml_from_json_or_xml() {
        let x = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="0:01.000" end="0:03.000">hello</p></div></body></tt>"#;
        assert!(extract_ttml(x).is_some());
        let j = serde_json::json!({ "ttml": x }).to_string();
        assert!(extract_ttml(&j).is_some());
        assert!(extract_ttml(r#"{"error":"not found"}"#).is_none());
        assert!(extract_ttml("<html>nope</html>").is_none());
    }

    #[test]
    fn made_lyrics_round_trip() {
        let line = Line {
            t: 1.0,
            end: 2.0,
            text: "a<b & c".into(),
            words: vec![Word { t: 1.0, end: 1.5, text: "a<b ".into() }, Word { t: 1.5, end: 2.0, text: "& c".into() }],
        };
        let l = parse_ttml(&to_ttml(&[line])).unwrap();
        assert!(l.word_synced);
        assert_eq!(l.lines[0].text, "a<b & c");
        assert!((l.lines[0].words[1].t - 1.5).abs() < 0.01);
    }

    #[test]
    fn parses_synced() {
        let l = parse_lrc("[ar:someone]\n[00:12.50]hello\n[00:05.00][00:30.00]again\n");
        assert!(l.synced);
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[0].text, "again");
        assert!((l.lines[1].t - 12.5).abs() < 0.01);
    }

    #[test]
    fn parses_plain() {
        let l = parse_lrc("one\ntwo");
        assert!(!l.synced);
        assert_eq!(l.lines.len(), 2);
    }

    #[test]
    fn parses_apple_style_ttml() {
        let x = "\u{feff}<?xml version=\"1.0\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\"><body><div>
            <p begin=\"0:01.5\" end=\"0:04\" itunes:key=\"L1\"><span begin=\"0:01.5\" end=\"0:02\">Hel</span><span begin=\"0:02\" end=\"0:02.5\">lo</span> <span ttm:role=\"x-bg\"><span begin=\"0:02.5\" end=\"0:03\">(oh)</span></span></p>
            <p begin=\"00:00:10.250\" end=\"00:00:12.000\"><span begin=\"00:00:10.250\" end=\"00:00:11\">Next</span></p></div></body></tt>";
        let l = parse_ttml(x).unwrap();
        assert!(l.word_synced);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].words.len(), 3);
        assert_eq!(l.lines[0].words[0].text, "Hel");
        assert_eq!(l.lines[0].words[1].text, "lo ");
        assert!((l.lines[1].t - 10.25).abs() < 0.01);
    }

    #[test]
    fn parses_word_ttml() {
        let x = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hello</span> <span begin="00:01.500" end="00:02.000">world</span></p>
            <p begin="5.5s" end="7s">Plain line</p></div></body></tt>"#;
        let l = parse_ttml(x).unwrap();
        assert!(l.word_synced);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].words.len(), 2);
        assert_eq!(l.lines[0].text, "Hello world");
        assert!((l.lines[1].t - 5.5).abs() < 0.01);
    }
}
