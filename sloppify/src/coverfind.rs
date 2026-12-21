//! Finding different versions of an album cover (standard / deluxe / re-release ...).
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub label: String,
    pub thumb: String,
    pub full: String,
    pub source: &'static str,
}

pub fn parse_itunes(json: &str) -> Vec<Variant> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let art = r["artworkUrl100"].as_str()?;
            let album = r["collectionName"].as_str().unwrap_or("?");
            let artist = r["artistName"].as_str().unwrap_or("");
            let year = r["releaseDate"].as_str().and_then(|d| d.get(..4)).unwrap_or("");
            Some(Variant {
                label: format!("{album} - {artist} {year} (apple)").trim().to_string(),
                thumb: art.to_string(),
                // the picture can be asked for in a bigger size
                full: art.replace("100x100bb", "1000x1000bb"),
                source: "apple",
            })
        })
        .collect()
}

pub fn parse_deezer(json: &str) -> Vec<Variant> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let full = r["cover_xl"].as_str().or_else(|| r["cover_big"].as_str())?;
            let thumb = r["cover_medium"].as_str().unwrap_or(full);
            Some(Variant {
                label: format!("{} - {} (deezer)", r["title"].as_str().unwrap_or("?"), r["artist"]["name"].as_str().unwrap_or("")),
                thumb: thumb.to_string(),
                full: full.to_string(),
                source: "deezer",
            })
        })
        .collect()
}

fn get(url: &str, query: &[(&str, &str)]) -> Option<String> {
    let mut r = ureq::get(url).timeout(Duration::from_secs(10)).set("User-Agent", "sloppify/0.3");
    for (k, v) in query {
        r = r.query(k, v);
    }
    r.call().ok()?.into_string().ok()
}

/// Looks the song and album up on Apple Music and Deezer and returns every cover that comes back.
pub fn search(artist: &str, album: &str, title: &str) -> Vec<Variant> {
    let artist = artist.split(", ").next().unwrap_or(artist);
    let mut out: Vec<Variant> = Vec::new();
    let mut add = |mut v: Vec<Variant>| {
        for x in v.drain(..) {
            if !out.iter().any(|o| o.full == x.full) {
                out.push(x);
            }
        }
    };
    // the song itself finds the albums it is really on, even when the album tag is wrong
    if !title.is_empty() {
        let q = format!("{artist} {title}");
        if let Some(j) = get("https://itunes.apple.com/search", &[("term", &q), ("entity", "song"), ("limit", "12")]) {
            add(parse_itunes(&j));
        }
    }
    if !album.is_empty() && album != title {
        let q = format!("{artist} {album}");
        if let Some(j) = get("https://itunes.apple.com/search", &[("term", &q), ("entity", "album"), ("limit", "12")]) {
            add(parse_itunes(&j));
        }
        if let Some(j) = get("https://api.deezer.com/search/album", &[("q", &q), ("limit", "10")]) {
            add(parse_deezer(&j));
        }
    } else if !title.is_empty() {
        let q = format!("{artist} {title}");
        if let Some(j) = get("https://api.deezer.com/search/album", &[("q", &q), ("limit", "10")]) {
            add(parse_deezer(&j));
        }
    }
    out.truncate(20);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_apple_results_and_asks_for_big_pictures() {
        let j = r#"{"resultCount":2,"results":[
            {"collectionName":"Album","artistName":"Artist","releaseDate":"2019-03-01T08:00:00Z","artworkUrl100":"https://x/a/100x100bb.jpg"},
            {"collectionName":"Album (Deluxe)","artistName":"Artist","releaseDate":"2020-01-01T08:00:00Z","artworkUrl100":"https://x/b/100x100bb.jpg"},
            {"collectionName":"no art"}]}"#;
        let v = parse_itunes(j);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].full, "https://x/b/1000x1000bb.jpg");
        assert!(v[1].label.contains("Deluxe") && v[1].label.contains("2020"));
    }

    #[test]
    fn reads_deezer_results() {
        let j = r#"{"data":[{"title":"T","artist":{"name":"A"},"cover_medium":"https://d/m.jpg","cover_xl":"https://d/xl.jpg"},{"title":"x"}]}"#;
        let v = parse_deezer(j);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].thumb.as_str(), v[0].full.as_str()), ("https://d/m.jpg", "https://d/xl.jpg"));
        assert!(parse_deezer("garbage").is_empty());
    }
}
