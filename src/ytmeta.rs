//! Cleans up the names and tags of songs downloaded from youtube.
use crate::library::{self, TagEdit};
use lofty::prelude::*;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// Words that mark a bracketed part of a video title as being about the video, not the song.
const NOISE: [&str; 10] = ["official", "video", "audio", "lyric", "visualizer", "visualiser", "m/v", "hd", "4k", "full song"];

pub(crate) fn strip_noise(s: &str) -> String {
    let mut out = s.to_string();
    for (open, close) in [('(', ')'), ('[', ']'), ('【', '】')] {
        let mut from = 0;
        while let Some(a) = out[from..].find(open).map(|i| i + from) {
            let Some(b) = out[a..].find(close).map(|i| i + a) else { break };
            let inner = out[a + open.len_utf8()..b].to_lowercase();
            let noisy = NOISE.iter().any(|n| {
                if n.len() <= 3 {
                    inner.split_whitespace().any(|w| w == *n)
                } else {
                    inner.contains(n)
                }
            });
            if noisy {
                out.replace_range(a..b + close.len_utf8(), "");
                from = a;
            } else {
                from = b + close.len_utf8();
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// only letters and digits, lower case: for comparing names
pub(crate) fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn clean_artist(a: &str) -> String {
    let mut a = a.trim();
    for tail in [" - Topic", "VEVO", " Official", " official"] {
        a = a.strip_suffix(tail).unwrap_or(a).trim();
    }
    a.to_string()
}

fn same_artist(a: &str, b: &str) -> bool {
    let (a, b) = (key(a), key(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

/// (artist, title) from what youtube calls the uploader and the video.
pub fn split(uploader: &str, video: &str) -> (String, String) {
    let artist = clean_artist(uploader);
    let title = strip_noise(video);
    for sep in [" - ", " – ", " — ", " | "] {
        let Some((left, right)) = title.split_once(sep) else { continue };
        let (left, right) = (left.trim(), right.trim());
        if left.is_empty() || right.is_empty() {
            continue;
        }
        if same_artist(right, &artist) && !same_artist(left, &artist) {
            return (artist, left.to_string());
        }
        // "Artist - Song", also when a label or fan channel uploaded it
        return (left.to_string(), right.to_string());
    }
    (artist, title)
}

struct Found {
    title: String,
    artist: String,
    album: String,
    album_artist: Option<String>,
    track: Option<u32>,
    year: Option<u32>,
    art: String,
}

/// Asks the iTunes catalogue (no account needed). Only a close match is accepted.
fn lookup(artist: &str, title: &str, seconds: u64) -> Option<Found> {
    let v: Value = ureq::get("https://itunes.apple.com/search")
        .query("term", &format!("{artist} {title}"))
        .query("entity", "song")
        .query("limit", "8")
        .timeout(Duration::from_secs(10))
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let want = key(title);
    v["results"].as_array()?.iter().find_map(|r| {
        let (t, a) = (r["trackName"].as_str()?, r["artistName"].as_str()?);
        let length = r["trackTimeMillis"].as_u64().unwrap_or(0) / 1000;
        // the same name, the same artist and about the same length
        if key(&strip_noise(t)) != want || !same_artist(a, artist) || (seconds > 0 && length.abs_diff(seconds) > 12) {
            return None;
        }
        Some(Found {
            title: t.to_string(),
            artist: a.to_string(),
            album: r["collectionName"].as_str().unwrap_or("").trim_end_matches(" - Single").to_string(),
            album_artist: r["collectionArtistName"].as_str().map(|s| s.to_string()),
            track: r["trackNumber"].as_u64().map(|n| n as u32),
            year: r["releaseDate"].as_str().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()),
            art: r["artworkUrl100"].as_str().unwrap_or("").replace("100x100", "600x600"),
        })
    })
}

fn download(url: &str) -> Option<Vec<u8>> {
    if url.is_empty() {
        return None;
    }
    let mut b = Vec::new();
    ureq::get(url).timeout(Duration::from_secs(10)).call().ok()?.into_reader().take(8 << 20).read_to_end(&mut b).ok()?;
    Some(b)
}

fn file_safe(s: &str) -> String {
    s.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(90).collect()
}

/// Fixes the tags and the file name of one downloaded song. Returns a line for the log.
pub fn tidy(path: &str) -> String {
    let Ok(file) = lofty::read_from_path(path) else { return format!("could not read {path}") };
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let (stem_artist, stem_title) = stem.split_once(" - ").unwrap_or(("", &stem));
    let uploader = tag.and_then(|t| t.artist()).map(|s| s.to_string()).unwrap_or_else(|| stem_artist.to_string());
    let video = tag.and_then(|t| t.title()).map(|s| s.to_string()).unwrap_or_else(|| stem_title.to_string());
    let (artist, title) = split(&uploader, &video);
    let found = lookup(&artist, &title, file.properties().duration().as_secs());
    let edit = match &found {
        Some(f) => TagEdit {
            title: Some(f.title.clone()),
            artist: Some(f.artist.clone()),
            album: Some(f.album.clone()),
            album_artist: f.album_artist.clone(),
            track: f.track,
            year: f.year,
            cover: download(&f.art),
        },
        None => TagEdit { title: Some(title.clone()), artist: Some(artist.clone()), ..Default::default() },
    };
    let (artist, title) = (edit.artist.clone().unwrap_or(artist), edit.title.clone().unwrap_or(title));
    if let Err(e) = library::write_tags(path, &edit) {
        return format!("could not tag {title}: {e}");
    }
    let old = Path::new(path);
    let ext = old.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let new = old.with_file_name(format!("{} - {}.{ext}", file_safe(&artist), file_safe(&title)));
    if new != old && !new.exists() {
        let _ = std::fs::rename(old, &new);
    }
    format!("{artist} - {title}{}", if found.is_some() { " (album info found)" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn titles_are_cleaned() {
        let p = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(split("Daft Punk - Topic", "Get Lucky"), p("Daft Punk", "Get Lucky"));
        assert_eq!(split("DaftPunkVEVO", "Daft Punk - Get Lucky (Official Video)"), p("Daft Punk", "Get Lucky"));
        assert_eq!(split("Some Label", "Artist - Song (feat. X) [Official Audio]"), p("Artist", "Song (feat. X)"));
        assert_eq!(split("Artist", "Song - Artist"), p("Artist", "Song"));
    }
}
