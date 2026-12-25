//! Optional song server: shares the library over http so another copy of the app can list and play it.
//! Everything needs the password (`Authorization: Bearer <password>` or `?key=<password>`).
//! Only files that are in the library can be requested, by an opaque id, never by path.
use crate::library::Track;
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// what the server shares; the app refreshes it whenever the library changes
#[derive(Default)]
pub struct Shared {
    pub tracks: Vec<Track>,
    ids: HashMap<String, String>,
    /// playlists offered to other devices (empty when the host does not share them)
    pub lists: Vec<SharedList>,
}

#[derive(Clone)]
pub struct SharedList {
    pub name: String,
    pub image: String,
    /// song paths
    pub tracks: Vec<String>,
}

impl Shared {
    pub fn set(&mut self, tracks: &[Track], skip_prefix: &str) {
        self.tracks = tracks.iter().filter(|t| t.path.starts_with(skip_prefix) == false).cloned().collect();
        self.ids = self.tracks.iter().map(|t| (id_of(&t.path), t.path.clone())).collect();
    }
}

/// this computer's address on the local network (nothing is sent: connecting a udp socket only picks a route)
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        None
    } else {
        Some(ip.to_string())
    }
}

pub fn id_of(path: &str) -> String {
    format!("{:x}", md5::compute(path.as_bytes()))
}

pub struct Server {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(port: u16, password: String, shared: Arc<Mutex<Shared>>) -> Result<Server, String> {
    if password.trim().is_empty() {
        return Err("set a server password first".into());
    }
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("cannot start the server on port {port}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let (stop2, active) = (stop.clone(), Arc::new(AtomicUsize::new(0)));
    std::thread::spawn(move || {
        while !stop2.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((s, _)) => {
                    if active.load(Ordering::Relaxed) >= 16 {
                        continue;
                    }
                    active.fetch_add(1, Ordering::Relaxed);
                    let (pw, sh, act) = (password.clone(), shared.clone(), active.clone());
                    std::thread::spawn(move || {
                        let _ = handle(s, &pw, &sh);
                        act.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(120)),
            }
        }
    });
    Ok(Server { stop, port })
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

fn reply(s: &mut TcpStream, code: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(body)
}

fn same(a: &str, b: &str) -> bool {
    // compares every byte so the time taken does not reveal how much of a guess was right
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn handle(mut s: TcpStream, password: &str, shared: &Arc<Mutex<Shared>>) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut rd = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    rd.by_ref().take(8192).read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut headers: HashMap<String, String> = HashMap::new();
    for _ in 0..64 {
        let mut h = String::new();
        if rd.by_ref().take(8192).read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    if method != "GET" {
        return reply(&mut s, "405 Method Not Allowed", "text/plain", b"GET only");
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let given = headers
        .get("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .map(|s| s.to_string())
        .or_else(|| query.split('&').find_map(|kv| kv.strip_prefix("key=").map(|v| v.replace("%20", " "))))
        .unwrap_or_default();
    if !same(&given, password) {
        return reply(&mut s, "401 Unauthorized", "text/plain", b"wrong password");
    }
    if path == "/api/library" {
        let list: Vec<_> = shared
            .lock()
            .map(|sh| {
                sh.tracks
                    .iter()
                    .map(|t| {
                        json!({
                            "id": id_of(&t.path), "title": t.title, "artist": if t.artist_raw.is_empty() { &t.artist } else { &t.artist_raw }, "album": t.album,
                            "album_artist": t.album_artist, "track_no": t.track_no, "year": t.year, "duration": t.duration,
                            "ext": t.path.rsplit('.').next().unwrap_or("mp3"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        return reply(&mut s, "200 OK", "application/json", serde_json::to_string(&list).unwrap_or_default().as_bytes());
    }
    if path == "/api/playlists" {
        let list: Vec<_> = shared
            .lock()
            .map(|sh| {
                sh.lists
                    .iter()
                    .map(|l| {
                        // only songs that are shared are named, never their paths
                        let songs: Vec<String> = l.tracks.iter().map(|p| id_of(p)).filter(|i| sh.ids.contains_key(i)).collect();
                        json!({ "name": l.name, "image": !l.image.is_empty(), "songs": songs })
                    })
                    .collect()
            })
            .unwrap_or_default();
        return reply(&mut s, "200 OK", "application/json", serde_json::to_string(&list).unwrap_or_default().as_bytes());
    }
    if let Some(n) = path.strip_prefix("/api/playlist_image/") {
        let file = n.parse::<usize>().ok().and_then(|n| shared.lock().ok().and_then(|sh| sh.lists.get(n).map(|l| l.image.clone())));
        return match file.filter(|f| !f.is_empty()).and_then(|f| std::fs::read(f).ok()) {
            Some(b) => reply(&mut s, "200 OK", "application/octet-stream", &b),
            None => reply(&mut s, "404 Not Found", "text/plain", b"no picture"),
        };
    }
    if let Some(id) = path.strip_prefix("/api/lyrics/") {
        let file = shared.lock().ok().and_then(|sh| sh.ids.get(id).cloned());
        return match file.and_then(|f| crate::lyrics::local(&f)) {
            Some((ext, text)) => reply(&mut s, "200 OK", "application/json", json!({ "ext": ext, "text": text }).to_string().as_bytes()),
            None => reply(&mut s, "404 Not Found", "text/plain", b"no lyrics"),
        };
    }
    if let Some(id) = path.strip_prefix("/api/cover/") {
        let file = shared.lock().ok().and_then(|sh| sh.ids.get(id).cloned());
        let jpg = file.and_then(|f| crate::library::load_cover(&f, 640)).and_then(|(size, rgba)| {
            let img = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, rgba)?;
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
            Some(out.into_inner())
        });
        return match jpg {
            Some(b) => reply(&mut s, "200 OK", "image/jpeg", &b),
            None => reply(&mut s, "404 Not Found", "text/plain", b"no cover"),
        };
    }
    if let Some(id) = path.strip_prefix("/api/stream/") {
        let file = shared.lock().ok().and_then(|sh| sh.ids.get(id).cloned());
        let Some(file) = file else { return reply(&mut s, "404 Not Found", "text/plain", b"no such song") };
        let mut f = match std::fs::File::open(&file) {
            Ok(f) => f,
            Err(_) => return reply(&mut s, "404 Not Found", "text/plain", b"file is gone"),
        };
        let len = f.metadata()?.len();
        let (mut a, mut b) = (0u64, len.saturating_sub(1));
        let mut partial = false;
        if let Some(r) = headers.get("range").and_then(|r| r.strip_prefix("bytes=")) {
            if let Some((x, y)) = r.split_once('-') {
                if let Ok(x) = x.parse::<u64>() {
                    a = x;
                    if let Ok(y) = y.parse::<u64>() {
                        b = y.min(len.saturating_sub(1));
                    }
                    partial = true;
                }
            }
        }
        if a > b || a >= len {
            return reply(&mut s, "416 Range Not Satisfiable", "text/plain", b"bad range");
        }
        let n = b - a + 1;
        let status = if partial { "206 Partial Content" } else { "200 OK" };
        write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {n}\r\nContent-Range: bytes {a}-{b}/{len}\r\nConnection: close\r\n\r\n",
            mime(&file)
        )?;
        f.seek(SeekFrom::Start(a))?;
        std::io::copy(&mut f.take(n), &mut s)?;
        return Ok(());
    }
    reply(&mut s, "404 Not Found", "text/plain", b"not found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_compare() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }

    #[test]
    fn ids_are_stable() {
        assert_eq!(id_of("/a/b.mp3"), id_of("/a/b.mp3"));
        assert_ne!(id_of("/a/b.mp3"), id_of("/a/c.mp3"));
    }
}
