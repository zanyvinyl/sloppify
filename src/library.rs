use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use walkdir::WalkDir;

const EXTS: [&str; 6] = ["mp3", "flac", "ogg", "wav", "m4a", "aac"];

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    #[serde(default)]
    pub artist_raw: String,
    #[serde(default)]
    pub album_artist_raw: String,
    pub track_no: u32,
    pub year: u32,
    pub duration: u32,
    pub mtime: u64,
    #[serde(skip)]
    pub hay: String,
    #[serde(skip)]
    pub sort_key: String,
}

pub fn fix_artist(s: &str, enabled: bool, keep: &[String]) -> String {
    let s = s.trim();
    if !enabled || !s.contains('/') {
        return s.to_string();
    }
    let mut tmp = s.to_string();
    for k in keep.iter().filter(|k| k.contains('/')) {
        let ph = k.replace('/', "\u{1}");
        for v in [k.clone(), k.to_lowercase(), k.to_uppercase()] {
            tmp = tmp.replace(&v, &v.replace('/', "\u{1}"));
        }
        let _ = ph;
    }
    let joined = tmp
        .split('/')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    joined.replace('\u{1}', "/")
}

impl Track {
    pub fn apply_fix(&mut self, enabled: bool, keep: &[String]) {
        if self.artist_raw.is_empty() {
            self.artist_raw = self.artist.clone();
        }
        if self.album_artist_raw.is_empty() {
            self.album_artist_raw = self.album_artist.clone();
        }
        self.artist = fix_artist(&self.artist_raw, enabled, keep);
        self.album_artist = fix_artist(&self.album_artist_raw, enabled, keep);
        self.finalize();
    }

    pub fn first_artist(&self) -> String {
        self.artist.split(", ").next().unwrap_or("").to_string()
    }

    pub fn finalize(&mut self) {
        self.hay = format!("{} {} {}", self.title, self.artist, self.album).to_lowercase();
        self.sort_key = format!(
            "{}\u{1}{}\u{1}{:04}\u{1}{}",
            self.shown_album_artist().to_lowercase(),
            self.album.to_lowercase(),
            self.track_no,
            self.title.to_lowercase()
        );
    }

    pub fn shown_album_artist(&self) -> &str {
        if self.album_artist.is_empty() {
            self.artist.split(", ").next().unwrap_or(&self.artist)
        } else {
            &self.album_artist
        }
    }

    /// key of the small cover picture. Songs without an album do not share one picture.
    pub fn art_key(&self) -> String {
        if self.album.is_empty() {
            format!("album:{}\u{1f}{}", self.album_key(), self.path)
        } else {
            format!("album:{}", self.album_key())
        }
    }

    pub fn album_key(&self) -> String {
        format!("{}\u{1f}{}", self.shown_album_artist(), self.album)
    }
}

fn mtime(path: &std::path::Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_track(path: &std::path::Path, mt: u64) -> Option<Track> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut t = Track {
        path: path.to_string_lossy().to_string(),
        title: stem,
        artist: "Unknown Artist".into(),
        album: String::new(),
        mtime: mt,
        ..Default::default()
    };
    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        t.duration = tagged.properties().duration().as_secs() as u32;
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(v) = tag.title() {
                if !v.trim().is_empty() {
                    t.title = v.trim().to_string();
                }
            }
            if let Some(v) = tag.artist() {
                if !v.trim().is_empty() {
                    t.artist = v.trim().to_string();
                }
            }
            if let Some(v) = tag.album() {
                t.album = v.trim().to_string();
            }
            if let Some(v) = tag.get_string(&ItemKey::AlbumArtist) {
                t.album_artist = v.trim().to_string();
            }
            t.track_no = tag.track().unwrap_or(0);
            t.year = tag.year().unwrap_or(0);
        }
    }
    t.artist_raw = t.artist.clone();
    t.album_artist_raw = t.album_artist.clone();
    t.finalize();
    Some(t)
}

pub fn read_one(path: &str) -> Option<Track> {
    let p = std::path::Path::new(path);
    let ok = p
        .extension()
        .map(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        .unwrap_or(false);
    if !ok || !p.is_file() {
        return None;
    }
    read_track(p, mtime(p))
}

pub fn scan(
    dirs: &[String],
    extra: &[String],
    cache: &HashMap<String, Track>,
    mut progress: impl FnMut(usize),
) -> Vec<Track> {
    let mut out = Vec::new();
    for d in dirs {
        for entry in WalkDir::new(d).follow_links(true).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let ok = entry
                .path()
                .extension()
                .map(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
                .unwrap_or(false);
            if !ok {
                continue;
            }
            let mt = mtime(entry.path());
            let key = entry.path().to_string_lossy().to_string();
            let track = match cache.get(&key) {
                Some(c) if c.mtime == mt => {
                    let mut c = c.clone();
                    c.finalize();
                    Some(c)
                }
                _ => read_track(entry.path(), mt),
            };
            if let Some(t) = track {
                out.push(t);
                if out.len() % 50 == 0 {
                    progress(out.len());
                }
            }
        }
    }
    for f in extra {
        if let Some(t) = cache.get(f).cloned().or_else(|| read_one(f)) {
            out.push(t);
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

pub fn square_rgba(img: image::DynamicImage, max: u32) -> ([usize; 2], Vec<u8>) {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h).max(1);
    let img = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let img = if side > max {
        img.resize_exact(max, max, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    ([rgba.width() as usize, rgba.height() as usize], rgba.into_raw())
}

pub fn decode_square(bytes: &[u8], max: u32) -> Option<([usize; 2], Vec<u8>)> {
    image::load_from_memory(bytes).ok().map(|i| square_rgba(i, max))
}

pub fn load_image_file(path: &str, max: u32) -> Option<([usize; 2], Vec<u8>)> {
    decode_square(&std::fs::read(path).ok()?, max)
}

pub fn load_cover(path: &str, max: u32) -> Option<([usize; 2], Vec<u8>)> {
    use lofty::picture::PictureType;
    // every embedded picture of every tag is tried (front covers first): the first one is not always
    // readable, and one undecodable picture must not hide the others or the folder image
    // (the type is read from the content: a file with the wrong extension still has its cover)
    // relaxed: one broken tag field must not lose the picture
    let relaxed = lofty::config::ParseOptions::new().parsing_mode(lofty::config::ParsingMode::Relaxed);
    let tagged = Probe::open(path).ok().and_then(|p| p.options(relaxed).guess_file_type().ok()).and_then(|p| p.read().ok());
    if let Some(tagged) = tagged {
        let mut pics: Vec<(bool, Vec<u8>)> = Vec::new();
        for tag in tagged.tags() {
            for p in tag.pictures() {
                pics.push((p.pic_type() == PictureType::CoverFront, p.data().to_vec()));
            }
        }
        pics.sort_by_key(|(front, _)| !*front);
        for (_, data) in pics {
            if let Some(r) = decode_square(&data, max) {
                return Some(r);
            }
        }
    }
    let dir = std::path::Path::new(path).parent()?;
    for name in ["cover", "folder", "front", "album", "artwork", "Cover", "Folder", "Front", "Album", "Artwork"] {
        for ext in ["jpg", "jpeg", "png", "webp"] {
            if let Ok(b) = std::fs::read(dir.join(format!("{name}.{ext}"))) {
                if let Some(r) = decode_square(&b, max) {
                    return Some(r);
                }
            }
        }
    }
    // songs of another computer: ask it for the picture
    if !crate::remote::is_remote(path) {
        // a folder with exactly one picture, whatever it is called
        let images: Vec<_> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                ["jpg", "jpeg", "png", "webp", "bmp", "gif"].contains(&ext.as_str())
            })
            .take(2)
            .collect();
        return match images.as_slice() {
            [one] => std::fs::read(one).ok().and_then(|b| decode_square(&b, max)),
            _ => None,
        };
    }
    crate::remote::cover(path).and_then(|b| decode_square(&b, max))
}

pub fn embedded_lyrics(path: &str) -> Option<String> {
    let tagged = Probe::open(path).and_then(|p| p.read()).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.get_string(&ItemKey::Lyrics).map(|s| s.to_string())
}

#[derive(Default, Clone)]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track: Option<u32>,
    pub year: Option<u32>,
    pub cover: Option<Vec<u8>>,
}

pub fn write_tags(path: &str, e: &TagEdit) -> Result<(), String> {
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::Tag;
    let mut tagged = Probe::open(path)
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    if tagged.primary_tag().is_none() {
        let tt = tagged.primary_tag_type();
        tagged.insert_tag(Tag::new(tt));
    }
    let tag = tagged.primary_tag_mut().ok_or("this file cannot hold tags")?;
    if let Some(v) = &e.title {
        if v.is_empty() { tag.remove_title() } else { tag.set_title(v.clone()) }
    }
    if let Some(v) = &e.artist {
        if v.is_empty() { tag.remove_artist() } else { tag.set_artist(v.clone()) }
    }
    if let Some(v) = &e.album {
        if v.is_empty() { tag.remove_album() } else { tag.set_album(v.clone()) }
    }
    if let Some(v) = &e.album_artist {
        if v.is_empty() {
            tag.remove_key(&ItemKey::AlbumArtist);
        } else {
            tag.insert_text(ItemKey::AlbumArtist, v.clone());
        }
    }
    if let Some(n) = e.track {
        if n == 0 { tag.remove_track() } else { tag.set_track(n) }
    }
    if let Some(n) = e.year {
        if n == 0 { tag.remove_year() } else { tag.set_year(n) }
    }
    if let Some(bytes) = &e.cover {
        let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { MimeType::Png } else { MimeType::Jpeg };
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(Picture::new_unchecked(PictureType::CoverFront, Some(mime), None, bytes.clone()));
    }
    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_slash_artists() {
        let keep = vec!["AC/DC".to_string()];
        assert_eq!(fix_artist("Artist1/Artist2", true, &keep), "Artist1, Artist2");
        assert_eq!(fix_artist("Artist1 / Artist2/ Artist3", true, &keep), "Artist1, Artist2, Artist3");
        assert_eq!(fix_artist("AC/DC", true, &keep), "AC/DC");
        assert_eq!(fix_artist("Foo/Bar", false, &keep), "Foo/Bar");
    }

    #[test]
    fn tag_editor_roundtrip_with_cover() {
        let dir = std::env::temp_dir().join("sloppify_tag_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("t.wav");
        {
            let spec = (1u16, 44100u32);
            let mut data = Vec::new();
            let n = 44100u32;
            data.extend_from_slice(b"RIFF");
            data.extend_from_slice(&(36 + n * 2).to_le_bytes());
            data.extend_from_slice(b"WAVEfmt ");
            data.extend_from_slice(&16u32.to_le_bytes());
            data.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(&spec.0.to_le_bytes());
            data.extend_from_slice(&spec.1.to_le_bytes());
            data.extend_from_slice(&(spec.1 * 2).to_le_bytes());
            data.extend_from_slice(&2u16.to_le_bytes());
            data.extend_from_slice(&16u16.to_le_bytes());
            data.extend_from_slice(b"data");
            data.extend_from_slice(&(n * 2).to_le_bytes());
            data.extend(std::iter::repeat(0u8).take((n * 2) as usize));
            std::fs::write(&path, data).unwrap();
        }
        let mut jpg = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(64, 32, image::Rgb([200, 30, 30]))
            .write_to(&mut jpg, image::ImageFormat::Jpeg)
            .unwrap();
        let edit = TagEdit {
            title: Some("My Song".into()),
            artist: Some("A/B".into()),
            album: Some("My Album".into()),
            track: Some(3),
            year: Some(2020),
            cover: Some(jpg.into_inner()),
            ..Default::default()
        };
        write_tags(path.to_str().unwrap(), &edit).unwrap();
        let mut t = read_one(path.to_str().unwrap()).unwrap();
        t.apply_fix(true, &[]);
        assert_eq!(t.title, "My Song");
        assert_eq!(t.artist, "A, B");
        assert_eq!(t.artist_raw, "A/B");
        assert_eq!(t.album, "My Album");
        assert_eq!(t.track_no, 3);
        let (size, _) = load_cover(path.to_str().unwrap(), 256).expect("cover was embedded");
        assert_eq!(size, [32, 32]);
        write_tags(path.to_str().unwrap(), &TagEdit { album: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(read_one(path.to_str().unwrap()).unwrap().album, "");
    }

    #[test]
    fn featured_artists_do_not_split_albums() {
        let mut a = Track { title: "1".into(), artist: "Kanye West".into(), album: "Graduation".into(), ..Default::default() };
        let mut b = Track { title: "2".into(), artist: "Kanye West/Pharrell".into(), album: "Graduation".into(), ..Default::default() };
        a.apply_fix(true, &[]);
        b.apply_fix(true, &[]);
        assert_eq!(a.album_key(), b.album_key());
    }

    #[test]
    fn never_invents_an_album() {
        let mut t = Track { title: "Some Song".into(), artist: "A".into(), ..Default::default() };
        t.apply_fix(true, &[]);
        assert_eq!(t.album, "");
    }
}
