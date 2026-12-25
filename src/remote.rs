//! Client side of the song server (see server.rs): lists the songs of another computer and downloads them
//! to a local cache when they are played. Remote songs are ordinary library tracks whose file path points
//! into the cache folder; `remote.json` remembers which url belongs to which path.
use crate::library::Track;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone)]
pub struct RemoteTrack {
    pub track: Track,
    pub url: String,
}

pub fn cache_dir() -> PathBuf {
    let d = crate::config::cache_dir().join("remote_songs");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn base(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    if u.starts_with("http://") || u.starts_with("https://") {
        u.to_string()
    } else {
        format!("http://{u}")
    }
}

/// set when the connected server is too old to send cover pictures
pub static NO_COVERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// cache path -> stream url of every server song, and the password (so covers can be asked for from any thread)
static SOURCES: Mutex<Option<(HashMap<String, String>, String)>> = Mutex::new(None);

pub fn set_sources(list: &[RemoteTrack], password: &str) {
    if let Ok(mut s) = SOURCES.lock() {
        *s = Some((list.iter().map(|r| (r.track.path.clone(), r.url.clone())).collect(), password.to_string()));
    }
}

pub fn is_remote(path: &str) -> bool {
    SOURCES.lock().ok().map_or(false, |s| s.as_ref().map_or(false, |(m, _)| m.contains_key(path)))
}

/// the cover picture of a server song (kept on disk after the first time)
pub fn cover(path: &str) -> Option<Vec<u8>> {
    let (url, password) = {
        let s = SOURCES.lock().ok()?;
        let (map, pw) = s.as_ref()?;
        (map.get(path)?.replace("/api/stream/", "/api/cover/"), pw.clone())
    };
    let file = cache_dir().join(format!("{:x}.cover", md5::compute(path.as_bytes())));
    if let Ok(b) = std::fs::read(&file) {
        return Some(b);
    }
    let r = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .build()
        .get(&url)
        .set("Authorization", &format!("Bearer {password}"))
        .timeout(Duration::from_secs(15))
        .call()
        .ok()?;
    let mut b = Vec::new();
    r.into_reader().take(16 << 20).read_to_end(&mut b).ok()?;
    if b.is_empty() {
        return None;
    }
    let _ = std::fs::write(&file, &b);
    Some(b)
}

/// asks the server for its song list
pub fn sync(url: &str, password: &str) -> Result<Vec<RemoteTrack>, String> {
    let base = base(url);
    let r = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .build()
        .get(&format!("{base}/api/library"))
        .set("Authorization", &format!("Bearer {password}"))
        .timeout(Duration::from_secs(30))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(401, _) => "wrong password".to_string(),
            e => format!("cannot reach the server ({e})"),
        })?;
    let v: Value = r.into_json().map_err(|e| e.to_string())?;
    // a server that knows about covers answers "no cover" for a song that does not exist
    let probe = ureq::get(&format!("{base}/api/cover/probe"))
        .set("Authorization", &format!("Bearer {password}"))
        .timeout(Duration::from_secs(5))
        .call();
    if let Err(ureq::Error::Status(_, resp)) = probe {
        let old = resp.into_string().map(|b| b != "no cover").unwrap_or(false);
        NO_COVERS.store(old, std::sync::atomic::Ordering::Relaxed);
    } else {
        NO_COVERS.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    let arr = v.as_array().ok_or("the server sent something unexpected")?;
    let dir = cache_dir();
    let tag = format!("{:x}", md5::compute(base.as_bytes()));
    let mut out = Vec::new();
    for it in arr {
        let (Some(id), ext) = (it["id"].as_str(), it["ext"].as_str().unwrap_or("mp3")) else { continue };
        // ids and extensions come from another computer: only plain characters are allowed in a file name
        if !id.chars().all(|c| c.is_ascii_alphanumeric()) || !ext.chars().all(|c| c.is_ascii_alphanumeric()) || ext.len() > 5 {
            continue;
        }
        let path = dir.join(format!("{}_{id}.{ext}", &tag[..8])).to_string_lossy().to_string();
        let s = |k: &str| it[k].as_str().unwrap_or("").to_string();
        let n = |k: &str| it[k].as_u64().unwrap_or(0) as u32;
        let mut track = Track {
            path,
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            album_artist: s("album_artist"),
            artist_raw: s("artist"),
            album_artist_raw: s("album_artist"),
            track_no: n("track_no"),
            year: n("year"),
            duration: n("duration"),
            mtime: 0,
            hay: String::new(),
            sort_key: String::new(),
        };
        track.finalize();
        out.push(RemoteTrack { track, url: format!("{base}/api/stream/{id}") });
    }
    Ok(out)
}

/// a playlist another computer shares
#[derive(Clone)]
pub struct RemoteList {
    pub name: String,
    /// its number on the server, for asking for the picture
    pub index: usize,
    pub has_image: bool,
    /// song ids, as at the end of their stream addresses
    pub songs: Vec<String>,
}

fn fetch(url: &str, password: &str) -> Option<Vec<u8>> {
    let r = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .build()
        .get(url)
        .set("Authorization", &format!("Bearer {password}"))
        .timeout(Duration::from_secs(30))
        .call()
        .ok()?;
    let mut b = Vec::new();
    r.into_reader().take(16 << 20).read_to_end(&mut b).ok()?;
    Some(b)
}

/// empty when the server does not share playlists (or is older)
pub fn playlists(url: &str, password: &str) -> Vec<RemoteList> {
    let Some(v) = fetch(&format!("{}/api/playlists", base(url)), password).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return Vec::new();
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .enumerate()
                .map(|(index, l)| RemoteList {
                    name: l["name"].as_str().unwrap_or("playlist").to_string(),
                    index,
                    has_image: l["image"].as_bool().unwrap_or(false),
                    songs: l["songs"].as_array().map(|s| s.iter().filter_map(|x| x.as_str().map(|x| x.to_string())).collect()).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn playlist_image(url: &str, password: &str, index: usize) -> Option<Vec<u8>> {
    fetch(&format!("{}/api/playlist_image/{index}", base(url)), password)
}

/// (extension, text) of the lyrics the server has for a song
pub fn lyrics(url: &str, password: &str, id: &str) -> Option<(&'static str, String)> {
    let v: Value = serde_json::from_slice(&fetch(&format!("{}/api/lyrics/{id}", base(url)), password)?).ok()?;
    // the extension comes from another computer: only the known ones become file names
    let ext = match v["ext"].as_str()? {
        "ttml" => "ttml",
        "lrc" => "lrc",
        "txt" => "txt",
        _ => return None,
    };
    Some((ext, v["text"].as_str()?.to_string()))
}

/// downloads one song into the cache. A dropped connection is retried and the download resumes where it
/// stopped; the file only gets its real name once it is complete, so a broken download is never played.
pub fn download(url: &str, password: &str, dest: &str) -> Result<(), String> {
    let tmp = format!("{dest}.part");
    let _ = std::fs::remove_file(&tmp);
    let mut last_err = String::new();
    for _ in 0..8 {
        let have = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        let mut req = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).build().get(url).set("Authorization", &format!("Bearer {password}")).timeout(Duration::from_secs(300));
        if have > 0 {
            req = req.set("Range", &format!("bytes={have}-"));
        }
        let r = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(401, _)) => return Err("wrong password".into()),
            Err(e) => {
                last_err = format!("{e}");
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        // 206 = the rest of the file; 200 = the server started over
        let resumed = r.status() == 206;
        let total: Option<u64> = if resumed {
            r.header("content-range").and_then(|h| h.rsplit('/').next()).and_then(|t| t.parse().ok())
        } else {
            r.header("content-length").and_then(|t| t.parse().ok())
        };
        let mut f = if resumed {
            std::fs::OpenOptions::new().append(true).open(&tmp)
        } else {
            std::fs::File::create(&tmp)
        }
        .map_err(|e| e.to_string())?;
        let mut rd = r.into_reader().take(4 << 30);
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match rd.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => f.write_all(&buf[..n]).map_err(|e| e.to_string())?,
                Err(e) => {
                    last_err = format!("{e}");
                    break;
                }
            }
        }
        drop(f);
        let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if size > 0 && total.map(|t| t == size).unwrap_or(last_err.is_empty()) {
            return std::fs::rename(&tmp, dest).map_err(|e| e.to_string());
        }
        if last_err.is_empty() {
            last_err = format!("the connection closed after {size} bytes");
        }
    }
    Err(format!("download failed ({last_err})"))
}
