//! Client side of the song server (see server.rs): lists the songs of another computer and downloads them
//! to a local cache when they are played. Remote songs are ordinary library tracks whose file path points
//! into the cache folder; `remote.json` remembers which url belongs to which path.
use crate::library::{Song, Track};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone)]
pub struct RemoteTrack {
    pub track: Song,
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

/// Where a server song can be asked for, and the file its cover is kept in (the songs of an album share one).
struct Source {
    url: String,
    cover: String,
}

/// cache path -> source of every server song, and the password (so covers can be asked for from any thread)
static SOURCES: Mutex<Option<(HashMap<String, Source>, String)>> = Mutex::new(None);

pub fn set_sources(list: &[RemoteTrack], password: &str) {
    let source = |r: &RemoteTrack| {
        // the name of a song starts with the mark of its server: two servers can have different covers for an album
        let name = r.track.path.rsplit(['/', '\\']).next().unwrap_or_default();
        let server = name.split('_').next().unwrap_or_default();
        Source { url: r.url.clone(), cover: format!("{:x}.cover", md5::compute(format!("{server} {}", r.track.art_key()))) }
    };
    let map = list.iter().map(|r| (r.track.path.clone(), source(r))).collect();
    if let Ok(mut s) = SOURCES.lock() {
        *s = Some((map, password.to_string()));
    }
}

pub fn is_remote(path: &str) -> bool {
    SOURCES.lock().ok().map_or(false, |s| s.as_ref().map_or(false, |(m, _)| m.contains_key(path)))
}

/// the cover picture of a server song (kept on disk after the first time)
pub fn cover(path: &str) -> Option<Vec<u8>> {
    let dir = cache_dir();
    // (older versions kept one for every song)
    std::fs::read(dir.join(format!("{:x}.cover", md5::compute(path.as_bytes())))).ok().or_else(|| album_cover(&dir, path, true).ok().flatten())
}

/// The cover of the album a server song is on. Ok(None): there is none (or, without `read`, it is here already).
/// Err: the server did not answer.
fn album_cover(dir: &Path, path: &str, read: bool) -> Result<Option<Vec<u8>>, ()> {
    let (url, file, password) = {
        let s = SOURCES.lock().map_err(|_| ())?;
        let Some((source, pw)) = s.as_ref().and_then(|(map, pw)| Some((map.get(path)?, pw))) else { return Ok(None) };
        (source.url.replace("/api/stream/", "/api/cover/"), dir.join(&source.cover), pw.clone())
    };
    if file.is_file() {
        return Ok(if read { std::fs::read(&file).ok() } else { None });
    }
    let r = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .build()
        .get(&url)
        .set("Authorization", &format!("Bearer {password}"))
        .timeout(Duration::from_secs(15))
        .call();
    let r = match r {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(_) => return Err(()),
    };
    let mut b = Vec::new();
    r.into_reader().take(16 << 20).read_to_end(&mut b).map_err(|_| ())?;
    if image::guess_format(&b).is_err() {
        return Ok(None);
    }
    // it gets its real name once it is complete, as two threads may be after the same one
    static N: AtomicUsize = AtomicUsize::new(0);
    let tmp = file.with_extension(format!("part{}", N.fetch_add(1, Relaxed)));
    if std::fs::write(&tmp, &b).is_err() || std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(Some(b))
}

/// Counts the times covers were asked for: a newer time stops the older ones.
static ROUND: AtomicUsize = AtomicUsize::new(0);
static COVERS_DONE: AtomicUsize = AtomicUsize::new(0);
static COVERS_ALL: AtomicUsize = AtomicUsize::new(0);

/// How many albums were looked at and how many there are, while their covers are downloaded.
pub fn cover_progress() -> Option<(usize, usize)> {
    Some((COVERS_DONE.load(Relaxed), COVERS_ALL.load(Relaxed))).filter(|p| p.1 > 0)
}

pub fn stop_covers() {
    ROUND.fetch_add(1, Relaxed);
    COVERS_ALL.store(0, Relaxed);
}

/// Downloads the covers of all albums that are not here yet. `albums` has a few songs of each, as not every song
/// has to have the picture. Returns how many are new, or None when it was stopped or the server went away.
pub fn all_covers(dir: &Path, albums: &[Vec<String>], step: impl Fn() + Sync) -> Option<usize> {
    let round = ROUND.fetch_add(1, Relaxed) + 1;
    COVERS_DONE.store(0, Relaxed);
    COVERS_ALL.store(albums.len(), Relaxed);
    let (next, new, failed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let going = || ROUND.load(Relaxed) == round && failed.load(Relaxed) < 6;
    // (a few at a time: the server may be a small computer)
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while going() {
                    let Some(songs) = albums.get(next.fetch_add(1, Relaxed)) else { break };
                    for song in songs {
                        match album_cover(dir, song, false) {
                            Ok(None) => {
                                failed.store(0, Relaxed);
                                continue;
                            }
                            Ok(Some(_)) => {
                                failed.store(0, Relaxed);
                                new.fetch_add(1, Relaxed);
                            }
                            // several in a row: the server is gone
                            Err(()) => drop(failed.fetch_add(1, Relaxed)),
                        }
                        break;
                    }
                    if ROUND.load(Relaxed) == round {
                        COVERS_DONE.fetch_add(1, Relaxed);
                        step();
                    }
                }
            });
        }
    });
    let whole = going();
    if ROUND.load(Relaxed) == round {
        COVERS_ALL.store(0, Relaxed);
    }
    whole.then(|| new.into_inner())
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
            ureq::Error::Status(429, _) => "too many wrong passwords: wait half a minute and try again".to_string(),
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
            disc_no: n("disc_no"),
            year: n("year"),
            duration: n("duration"),
            ..Default::default()
        };
        track.finalize();
        out.push(RemoteTrack { track: track.into(), url: format!("{base}/api/stream/{id}") });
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
        let mut broke = false;
        let have = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        let mut req = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).build().get(url).set("Authorization", &format!("Bearer {password}")).timeout(Duration::from_secs(300));
        if have > 0 {
            req = req.set("Range", &format!("bytes={have}-"));
        }
        let r = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(401, _)) => return Err("wrong password".into()),
            // asking again does not bring back a song that is not there
            Err(ureq::Error::Status(404, _)) => return Err("the server does not have it any more".into()),
            // what is here cannot be continued (the file changed over there): start over
            Err(ureq::Error::Status(416, _)) => {
                last_err = "the file on the server changed".into();
                let _ = std::fs::remove_file(&tmp);
                continue;
            }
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
                    broke = true;
                    break;
                }
            }
        }
        drop(f);
        let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if size > 0 && total.map(|t| t == size).unwrap_or(!broke) {
            return std::fs::rename(&tmp, dest).map_err(|e| e.to_string());
        }
        if last_err.is_empty() {
            last_err = format!("the connection closed after {size} bytes");
        }
    }
    Err(format!("download failed ({last_err})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server;
    use std::sync::Arc;

    #[test]
    fn downloads_the_covers_of_all_albums() {
        let dir = std::env::temp_dir().join(format!("sloppify-covers-{}", std::process::id()));
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        // five albums of two songs; the last album has no picture
        let mut songs = Vec::new();
        for a in 0..5u8 {
            let album = dir.join(format!("a{a}"));
            std::fs::create_dir_all(&album).unwrap();
            if a < 4 {
                image::RgbImage::from_pixel(8, 8, image::Rgb([a * 50, 9, 9])).save(album.join("cover.png")).unwrap();
            }
            for n in 0..2 {
                let file = album.join(format!("{n}.mp3"));
                std::fs::write(&file, b"no tags").unwrap();
                songs.push(Song::new(Track { path: file.to_string_lossy().into(), title: format!("{n}"), artist: "A".into(), album: format!("album {a}"), ..Default::default() }));
            }
        }
        let shared = Arc::new(Mutex::new(server::Shared::default()));
        shared.lock().unwrap().set(&songs, "/none/");
        let srv = server::start(0, "pw".into(), shared).unwrap();
        let list: Vec<RemoteTrack> = songs
            .iter()
            .map(|t| {
                let id = format!("{:x}", md5::compute(&t.path));
                let mut far = Track::clone(t);
                far.path = format!("/far/12345678_{id}.mp3");
                RemoteTrack { track: Song::new(far), url: format!("http://127.0.0.1:{}/api/stream/{id}", srv.port) }
            })
            .collect();
        set_sources(&list, "pw");
        let albums: Vec<Vec<String>> = list.chunks(2).map(|c| c.iter().map(|r| r.track.path.clone()).collect()).collect();
        let files = || std::fs::read_dir(&cache).unwrap().count();

        let steps = AtomicUsize::new(0);
        assert_eq!(all_covers(&cache, &albums, || drop(steps.fetch_add(1, Relaxed))), Some(4));
        assert_eq!((files(), steps.into_inner(), cover_progress()), (4, 5, None));
        // both songs of an album use the same picture, and what is here is not asked for again
        let of = |i: usize| album_cover(&cache, &list[i].track.path, true).unwrap().unwrap();
        assert_eq!(of(2), of(3));
        assert_ne!(of(2), of(4));
        assert_eq!(all_covers(&cache, &albums, || ()), Some(0));

        // a wrong password is not "no cover"
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        set_sources(&list, "wrong");
        assert_eq!(all_covers(&cache, &[albums.clone(), albums].concat(), || ()), None);
        assert_eq!(files(), 0);
        drop(srv);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
