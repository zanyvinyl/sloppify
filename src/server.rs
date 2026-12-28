//! Optional song server: shares the library over http so another copy of the app can list and play it.
//! Everything needs the password (`Authorization: Bearer <password>` or `?key=<password>`).
//! Only files that are in the library can be requested, by an opaque id, never by path.
use crate::library::Song;
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// what a song is called to the outside: the md5 of its path
type Id = [u8; 16];

/// what the server shares; the app refreshes it whenever the library changes
#[derive(Default)]
pub struct Shared {
    tracks: Vec<(Id, Song)>,
    /// where a song is in `tracks`
    places: HashMap<Id, usize>,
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
    pub fn set(&mut self, tracks: &[Song], skip_prefix: &str) {
        self.tracks = tracks.iter().filter(|t| !t.path.starts_with(skip_prefix)).map(|t| (md5::compute(&t.path).0, t.clone())).collect();
        self.places = self.tracks.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();
    }

    /// the file behind an id from a request
    fn file(&self, id: &str) -> Option<String> {
        // (anything that is not hex is no id; `from_str_radix` would also take a plus sign)
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let id = u128::from_str_radix(id, 16).ok()?.to_be_bytes();
        self.places.get(&id).map(|&i| self.tracks[i].1.path.clone())
    }
}

fn file_of(shared: &Mutex<Shared>, id: &str) -> Option<String> {
    shared.lock().ok()?.file(id)
}

/// a song in `/api/library`
#[derive(serde::Serialize)]
struct Entry<'a> {
    id: String,
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    album_artist: &'a str,
    track_no: u32,
    disc_no: u32,
    year: u32,
    duration: u32,
    ext: &'a str,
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

pub struct Server {
    stop: Arc<AtomicBool>,
    pub port: u16,
    listening: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The thread sits waiting for a connection: one wakes it up. Afterwards the port is free again, so
        // that a restart on the same port works.
        let here = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        if TcpStream::connect_timeout(&here, Duration::from_millis(500)).is_ok() {
            if let Some(t) = self.listening.take() {
                let _ = t.join();
            }
        }
    }
}

/// one connection being served; also counted down when serving it goes wrong badly
struct Busy(Arc<AtomicUsize>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// how many wrong passwords an address may send before it has to wait
const TRIES: u32 = 5;
/// how long it then waits after each further one
const WAIT: Duration = Duration::from_secs(30);
/// how many addresses are remembered at most
const REMEMBER: usize = 4096;

/// Wrong passwords by address, so that nobody can go through a list of them.
#[derive(Default)]
struct Guard(Mutex<HashMap<IpAddr, (u32, Instant)>>);

impl Guard {
    /// whether this address has to wait before its password is looked at
    fn blocked(&self, ip: IpAddr, now: Instant) -> bool {
        self.0.lock().is_ok_and(|m| m.get(&ip).is_some_and(|(n, last)| *n >= TRIES && now.duration_since(*last) < WAIT))
    }

    fn wrong(&self, ip: IpAddr, now: Instant) {
        let Ok(mut m) = self.0.lock() else { return };
        if m.len() >= REMEMBER && !m.contains_key(&ip) {
            m.retain(|_, (_, last)| now.duration_since(*last) < WAIT);
            if m.len() >= REMEMBER {
                return;
            }
        }
        let e = m.entry(ip).or_insert((0, now));
        *e = (e.0.saturating_add(1), now);
    }

    fn right(&self, ip: IpAddr) {
        if let Ok(mut m) = self.0.lock() {
            m.remove(&ip);
        }
    }
}

/// `%41` and the like in an address
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |k: usize| b.get(k).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(x), Some(y)) => {
                out.push((x * 16 + y) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn start(port: u16, password: String, shared: Arc<Mutex<Shared>>) -> Result<Server, String> {
    if password.trim().is_empty() {
        return Err("set a server password first".into());
    }
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("cannot start the server on port {port}: {e}"))?;
    // (0 lets the system pick a free one)
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    // spaces around a header are not part of it, so they cannot be part of the password either
    let password = password.trim().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let (stop2, active, guard) = (stop.clone(), Arc::new(AtomicUsize::new(0)), Arc::new(Guard::default()));
    let listening = std::thread::spawn(move || loop {
        let got = listener.accept();
        if stop2.load(Ordering::Relaxed) {
            return;
        }
        match got {
            Ok((s, from)) => {
                if active.load(Ordering::Relaxed) >= 16 {
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let (pw, sh, guard, busy) = (password.clone(), shared.clone(), guard.clone(), Busy(active.clone()));
                let _ = std::thread::Builder::new().spawn(move || {
                    let _busy = busy;
                    let _ = handle(s, from.ip(), &pw, &sh, &guard);
                });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(120)),
        }
    });
    Ok(Server { stop, port, listening: Some(listening) })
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

fn handle(mut s: TcpStream, from: IpAddr, password: &str, shared: &Arc<Mutex<Shared>>, guard: &Guard) -> std::io::Result<()> {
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
        .or_else(|| query.split('&').find_map(|kv| kv.strip_prefix("key=").map(percent_decode)))
        .unwrap_or_default();
    if guard.blocked(from, Instant::now()) {
        return reply(&mut s, "429 Too Many Requests", "text/plain", b"too many wrong passwords, wait a moment");
    }
    if !same(given.trim(), password) {
        guard.wrong(from, Instant::now());
        return reply(&mut s, "401 Unauthorized", "text/plain", b"wrong password");
    }
    guard.right(from);
    if path == "/api/library" {
        // (the songs are shared, so this only holds up the app for a moment)
        let songs = shared.lock().map(|sh| sh.tracks.clone()).unwrap_or_default();
        let list: Vec<Entry> = songs
            .iter()
            .map(|(id, t)| Entry {
                id: format!("{:x}", md5::Digest(*id)),
                title: &t.title,
                artist: if t.artist_raw.is_empty() { &t.artist } else { &t.artist_raw },
                album: &t.album,
                album_artist: &t.album_artist,
                track_no: t.track_no,
                disc_no: t.disc_no,
                year: t.year,
                duration: t.duration,
                ext: t.path.rsplit('.').next().unwrap_or("mp3"),
            })
            .collect();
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
                        let songs: Vec<String> = l.tracks.iter().map(|p| md5::compute(p)).filter(|i| sh.places.contains_key(&i.0)).map(|i| format!("{i:x}")).collect();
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
        let file = file_of(shared, id);
        return match file.and_then(|f| crate::lyrics::local(&f)) {
            Some((ext, text)) => reply(&mut s, "200 OK", "application/json", json!({ "ext": ext, "text": text }).to_string().as_bytes()),
            None => reply(&mut s, "404 Not Found", "text/plain", b"no lyrics"),
        };
    }
    if let Some(id) = path.strip_prefix("/api/cover/") {
        let file = file_of(shared, id);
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
        let file = file_of(shared, id);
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
            "HTTP/1.1 {status}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {n}\r\n{}Connection: close\r\n\r\n",
            mime(&file),
            if partial { format!("Content-Range: bytes {a}-{b}/{len}\r\n") } else { String::new() }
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
    fn guessing_passwords_is_slow() {
        let (g, now) = (Guard::default(), Instant::now());
        let [a, b] = ["10.0.0.1", "10.0.0.2"].map(|i| i.parse::<IpAddr>().unwrap());
        for _ in 0..TRIES {
            assert!(!g.blocked(a, now));
            g.wrong(a, now);
        }
        assert!(g.blocked(a, now) && !g.blocked(b, now), "others are not held up");
        let later = now + WAIT;
        assert!(!g.blocked(a, later), "one more try after the wait");
        g.wrong(a, later);
        assert!(g.blocked(a, later));
        g.right(a);
        assert!(!g.blocked(a, later), "the right password clears it");

        let shared = Arc::new(Mutex::new(Shared::default()));
        let srv = start(0, "secret".into(), shared).unwrap();
        for _ in 0..TRIES {
            assert_eq!(get(srv.port, "/api/library?key=nope", &[]).unwrap_err(), 401);
        }
        assert_eq!(get(srv.port, "/api/library?key=secret", &[]).unwrap_err(), 429, "also when the next guess is right");
    }

    #[test]
    fn passwords_in_addresses_are_decoded() {
        assert_eq!(percent_decode("a%20b%26c%C3%A9+%"), "a b&cé+%");
        assert_eq!(percent_decode("100%zz"), "100%zz");
    }

    fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Result<ureq::Response, u16> {
        let mut r = ureq::get(&format!("http://127.0.0.1:{port}{path}"));
        for (k, v) in headers {
            r = r.set(k, v);
        }
        r.call().map_err(|e| match e {
            ureq::Error::Status(c, _) => c,
            e => panic!("{e}"),
        })
    }

    #[test]
    fn serves_the_library_and_only_that() {
        let file = std::env::temp_dir().join(format!("sloppify-server-{}.mp3", std::process::id()));
        // large enough that it does not fit into the network buffers
        let body: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &body).unwrap();
        let path = file.to_string_lossy().to_string();
        let song = |path: &str| Song::new(crate::library::Track { path: path.into(), title: "T".into(), ..Default::default() });
        let shared = Arc::new(Mutex::new(Shared::default()));
        shared.lock().unwrap().set(&[song(&path), song("/cache/other.mp3")], "/cache/");
        shared.lock().unwrap().lists = vec![SharedList { name: "mix".into(), image: String::new(), tracks: vec![path.clone(), "/cache/other.mp3".into()] }];
        let mut srv = start(0, " p&ss wörd ".into(), shared.clone()).unwrap();
        let port = srv.port;

        assert_eq!(get(port, "/api/library", &[]).unwrap_err(), 401);
        assert_eq!(get(port, "/api/library?key=nope", &[]).unwrap_err(), 401);
        let key = "?key=p%26ss%20w%C3%B6rd";
        let list: serde_json::Value = serde_json::from_reader(get(port, &format!("/api/library{key}"), &[]).unwrap().into_reader()).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1, "cached copies of other people's songs are not passed on");
        let id = list[0]["id"].as_str().unwrap().to_string();
        assert_eq!((id.as_str(), list[0]["ext"].as_str()), (format!("{:x}", md5::compute(&path)).as_str(), Some("mp3")));
        let lists: serde_json::Value = serde_json::from_reader(get(port, &format!("/api/playlists{key}"), &[]).unwrap().into_reader()).unwrap();
        assert_eq!(lists[0]["songs"], json!([id]));

        let read = |r: ureq::Response| {
            let mut v = Vec::new();
            r.into_reader().read_to_end(&mut v).unwrap();
            v
        };
        let whole = get(port, &format!("/api/stream/{id}{key}"), &[]).unwrap();
        assert_eq!((whole.status(), whole.header("content-range")), (200, None));
        assert!(read(whole) == body);
        let part = get(port, &format!("/api/stream/{id}{key}"), &[("range", "bytes=2999990-")]).unwrap();
        assert_eq!((part.status(), part.header("content-range")), (206, Some("bytes 2999990-2999999/3000000")));
        assert!(read(part) == body[2999990..]);
        for bad in ["/api/stream/../../secret", "/api/stream/+0000000000000000000000000000000", "/api/cover/zz", "/nope"] {
            assert_eq!(get(port, &format!("{bad}{key}"), &[]).unwrap_err(), 404, "{bad}");
        }

        // turning it off and on again gets the same port back
        for _ in 0..5 {
            drop(srv);
            srv = start(port, "other".into(), shared.clone()).expect("the port is free again");
            assert!(get(port, "/api/library?key=other", &[]).is_ok());
        }
        drop(srv);
        let _ = std::fs::remove_file(&file);
    }
}
