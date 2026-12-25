//! Animated album covers (Apple Music's moving artwork) from https://artwork.m8tec.top
//!
//! The service answers `GET /api/v1/artwork/search?artist=..&album=..&title=..` with
//! `{ "url": "<hls .m3u8>", "url_tall": "<hls .m3u8>", ... }` (or 404 when the album has none).
//! The playlist is downloaded once with ffmpeg into the cache folder as a small mp4; after that it
//! is played in a loop by streaming raw frames from ffmpeg, so memory stays flat however long it is.
use eframe::egui::{self, ColorImage};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const API: &str = "https://artwork.m8tec.top/api/v1/artwork/search";
/// "this album has no animated cover" is remembered for this long, so the service is not asked again and again
const MISS_TTL_SECS: u64 = 3 * 24 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub url: Option<String>,
    pub url_tall: Option<String>,
}

impl Info {
    /// The playlist to use (the square one when there is one) and whether it is the tall variant.
    pub fn pick(&self) -> Option<(&str, bool)> {
        match (&self.url, &self.url_tall) {
            (Some(u), _) => Some((u.as_str(), false)),
            (None, Some(u)) => Some((u.as_str(), true)),
            _ => None,
        }
    }
}

/// A downloaded animated cover and the size its frames are played at.
#[derive(Clone, Debug)]
pub struct Found {
    pub file: PathBuf,
    pub size: [usize; 2],
}

fn dir() -> PathBuf {
    let d = crate::config::cache_dir().join("animcovers");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn key(artist: &str, album: &str) -> String {
    format!("{:x}", md5::compute(format!("{}|{}", artist.trim().to_lowercase(), album.trim().to_lowercase()).as_bytes()))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn info_of(v: &Value) -> Info {
    let s = |k: &str| v[k].as_str().filter(|x| !x.is_empty() && *x != "NONE").map(|x| x.to_string());
    Info { url: s("url"), url_tall: s("url_tall") }
}

fn remember(file: &Path, info: Option<&Info>) {
    let v = match info {
        Some(i) => serde_json::json!({ "found": true, "url": i.url, "url_tall": i.url_tall, "at": now() }),
        None => serde_json::json!({ "found": false, "at": now() }),
    };
    let _ = std::fs::write(file, v.to_string());
}

/// Forgets what was remembered about this album, so the service is asked again.
pub fn forget(artist: &str, album: &str) {
    let artist = artist.split(", ").next().unwrap_or(artist).trim();
    let _ = std::fs::remove_file(dir().join(format!("{}.json", key(artist, album))));
}

/// identifies an album for the per-album animated/still choice
pub fn album_id(artist: &str, album: &str) -> String {
    format!("{}\u{1}{}", artist.split(", ").next().unwrap_or(artist).trim().to_lowercase(), album.trim().to_lowercase())
}

/// Asks the service whether this album has an animated cover. Blocking: call it from a thread.
pub fn lookup(artist: &str, album: &str, title: &str) -> Option<Info> {
    let artist = artist.split(", ").next().unwrap_or(artist).trim();
    let album = album.trim();
    if artist.is_empty() || album.is_empty() {
        return None;
    }
    let meta = dir().join(format!("{}.json", key(artist, album)));
    if let Some(v) = std::fs::read_to_string(&meta).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        if v["found"].as_bool().unwrap_or(false) {
            let i = info_of(&v);
            if i.pick().is_some() {
                return Some(i);
            }
        } else if now().saturating_sub(v["at"].as_u64().unwrap_or(0)) < MISS_TTL_SECS {
            return None;
        }
    }
    let mut req = ureq::get(API)
        .timeout(Duration::from_secs(20))
        .set("User-Agent", "sloppify")
        .query("artist", artist)
        .query("album", album);
    if !title.trim().is_empty() {
        req = req.query("title", title.trim());
    }
    match req.call() {
        Ok(r) => {
            let v: Value = r.into_json().ok()?;
            let info = info_of(&v);
            if info.pick().is_none() {
                remember(&meta, None);
                return None;
            }
            remember(&meta, Some(&info));
            Some(info)
        }
        Err(ureq::Error::Status(404, _)) => {
            remember(&meta, None);
            None
        }
        // no network, the service is down or rate limiting: nothing is remembered, it is tried again later
        Err(_) => None,
    }
}

fn resolve(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let base = base.split('?').next().unwrap_or(base);
    if let Some(rest) = rel.strip_prefix('/') {
        let origin = base.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        return format!("{origin}/{rest}");
    }
    match base.rfind('/') {
        Some(i) => format!("{}/{}", &base[..i], rel),
        None => rel.to_string(),
    }
}

/// From a master playlist: the smallest stream that is at least 700 px wide (plenty for a background,
/// and light to download), or the biggest one when none is that wide.
fn choose_variant(body: &str, base: &str) -> Option<String> {
    let lines: Vec<&str> = body.lines().map(|l| l.trim()).collect();
    let mut vs: Vec<(u32, String)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with("#EXT-X-STREAM-INF") {
            continue;
        }
        let w = l
            .split("RESOLUTION=")
            .nth(1)
            .and_then(|r| r.split(|c: char| c == 'x' || c == ',').next())
            .and_then(|w| w.trim().parse::<u32>().ok())
            .unwrap_or(0);
        if let Some(u) = lines[i + 1..].iter().find(|x| !x.is_empty() && !x.starts_with('#')) {
            vs.push((w, resolve(base, u)));
        }
    }
    let mut wide: Vec<&(u32, String)> = vs.iter().filter(|v| v.0 >= 700).collect();
    wide.sort_by_key(|v| v.0);
    if let Some(v) = wide.first() {
        return Some(v.1.clone());
    }
    vs.iter().max_by_key(|v| v.0).map(|v| v.1.clone())
}

fn best_variant(url: &str) -> String {
    if !url.contains(".m3u8") {
        return url.to_string();
    }
    ureq::get(url)
        .timeout(Duration::from_secs(15))
        .set("User-Agent", "sloppify")
        .call()
        .ok()
        .and_then(|r| r.into_string().ok())
        .and_then(|body| choose_variant(&body, url))
        .unwrap_or_else(|| url.to_string())
}

/// Runs a command and waits for it, but gives up (and stops it) after `secs`.
fn run_limited(mut cmd: std::process::Command, secs: u64) -> bool {
    let Ok(mut child) = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) => {
                if t0.elapsed() > Duration::from_secs(secs) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return false,
        }
    }
}

/// Makes sure the animated cover is on disk (downloads it the first time). Blocking: call it from a thread.
pub fn ensure_file(artist: &str, album: &str, info: &Info) -> Option<Found> {
    let (url, tall) = info.pick()?;
    let artist = artist.split(", ").next().unwrap_or(artist);
    let file = dir().join(format!("{}{}.mp4", key(artist, album), if tall { "-tall" } else { "" }));
    let size = if tall { [540, 720] } else { [720, 720] };
    if file.metadata().map(|m| m.len() > 1024).unwrap_or(false) {
        return Some(Found { file, size });
    }
    let tmp = file.with_extension("part.mp4");
    let chosen = best_variant(url);
    let mut sources = vec![chosen.clone()];
    if chosen != url {
        // if the picked stream does not work, let ffmpeg choose from the master playlist itself
        sources.push(url.to_string());
    }
    for src in sources {
        let _ = std::fs::remove_file(&tmp);
        let mut cmd = crate::sys::ffmpeg();
        cmd.args(["-y", "-v", "error", "-i"])
            .arg(&src)
            .args(["-an", "-c:v", "copy", "-t", "40", "-movflags", "+faststart"])
            .arg(&tmp);
        if run_limited(cmd, 90) && tmp.metadata().map(|m| m.len() > 1024).unwrap_or(false) {
            return std::fs::rename(&tmp, &file).ok().map(|_| Found { file, size });
        }
    }
    let _ = std::fs::remove_file(&tmp);
    None
}

/// A looping animated cover being played: ffmpeg decodes it in real time and the newest frame is left in `slot`.
pub struct Video {
    child: std::process::Child,
    pub slot: Arc<Mutex<Option<ColorImage>>>,
    pub size: [usize; 2],
}

impl Drop for Video {
    fn drop(&mut self) {
        // closing ffmpeg also ends the thread that reads from it
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts playing the cover in a loop. `blur` is the strength from the settings (0 = sharp).
pub fn play(ctx: &egui::Context, f: &Found, blur: f32) -> Option<Video> {
    // a blurred background looks the same from a smaller picture, and every frame then takes far less memory
    let k = if blur > 6.0 { 2 } else if blur > 0.5 { 3 } else { 4 };
    let [w, h] = [f.size[0] * k / 4, f.size[1] * k / 4];
    let mut vf = format!("fps=24,scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}");
    if blur > 0.5 {
        vf.push_str(&format!(",gblur=sigma={:.1}", blur * 0.5 * k as f32 / 4.0));
    }
    let mut child = crate::sys::ffmpeg()
        // ffmpeg otherwise keeps frames in flight for every core of the processor
        .args(["-v", "error", "-threads", "2", "-filter_threads", "1", "-re", "-stream_loop", "-1", "-i"])
        .arg(&f.file)
        .args(["-an", "-vf"])
        .arg(vf)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let slot: Arc<Mutex<Option<ColorImage>>> = Arc::new(Mutex::new(None));
    let (slot2, ctx2) = (slot.clone(), ctx.clone());
    std::thread::spawn(move || {
        let mut buf = vec![0u8; w * h * 4];
        while out.read_exact(&mut buf).is_ok() {
            let img = ColorImage::from_rgba_unmultiplied([w, h], &buf);
            if let Ok(mut s) = slot2.lock() {
                *s = Some(img);
            }
            ctx2.request_repaint();
        }
    });
    Some(Video { child, slot, size: [w, h] })
}

/// The first few seconds as small square frames (10 per second), for the little animated preview in the tag editor.
pub fn preview(file: &Path, side: usize) -> Vec<ColorImage> {
    let vf = format!("fps=10,scale={side}:{side}:force_original_aspect_ratio=increase,crop={side}:{side}");
    let out = crate::sys::ffmpeg()
        .args(["-v", "error", "-t", "4", "-i"])
        .arg(file)
        .args(["-an", "-vf"])
        .arg(vf)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let Ok(out) = out else { return vec![] };
    out.stdout
        .chunks_exact(side * side * 4)
        .map(|c| ColorImage::from_rgba_unmultiplied([side, side], c))
        .collect()
}

/// One full-size picture from the animation (png bytes), to use as the cover that is written into the tags.
pub fn still(file: &Path) -> Option<Vec<u8>> {
    let out = crate::sys::ffmpeg()
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-an", "-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.stdout.is_empty() {
        None
    } else {
        Some(out.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_service_answer() {
        let v: Value = serde_json::from_str(r#"{"url":"https://x/a.m3u8","url_tall":null,"artist":"A","album":"B","isCached":true}"#).unwrap();
        let i = info_of(&v);
        assert_eq!(i.url.as_deref(), Some("https://x/a.m3u8"));
        assert_eq!(i.url_tall, None);
        assert_eq!(i.pick(), Some(("https://x/a.m3u8", false)));
        let only_tall: Value = serde_json::from_str(r#"{"url":"NONE","url_tall":"https://x/t.m3u8"}"#).unwrap();
        assert_eq!(info_of(&only_tall).pick(), Some(("https://x/t.m3u8", true)));
        assert!(info_of(&serde_json::from_str::<Value>("{}").unwrap()).pick().is_none());
    }

    #[test]
    fn picks_a_light_but_sharp_stream() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=1080x1080\nhigh/p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=720x720\nmid/p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=360x360\nlow/p.m3u8\n";
        assert_eq!(choose_variant(master, "https://h.example/a/master.m3u8?x=1").as_deref(), Some("https://h.example/a/mid/p.m3u8"));
        let small = "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=480x480\n/s/480.m3u8\n#EXT-X-STREAM-INF:RESOLUTION=320x320\n320.m3u8\n";
        assert_eq!(choose_variant(small, "https://h.example/a/master.m3u8").as_deref(), Some("https://h.example/s/480.m3u8"));
        assert_eq!(choose_variant("#EXTM3U\n#EXTINF:1,\nseg.ts\n", "https://h/a.m3u8"), None);
    }

    #[test]
    fn resolves_relative_playlist_addresses() {
        assert_eq!(resolve("https://h/a/b.m3u8", "c.m3u8"), "https://h/a/c.m3u8");
        assert_eq!(resolve("https://h/a/b.m3u8", "/c.m3u8"), "https://h/c.m3u8");
        assert_eq!(resolve("https://h/a/b.m3u8", "https://o/c.m3u8"), "https://o/c.m3u8");
    }
}
