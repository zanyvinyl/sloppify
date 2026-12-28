use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use walkdir::WalkDir;

const EXTS: [&str; 6] = ["mp3", "flac", "ogg", "wav", "m4a", "aac"];

/// Goes up when more is read from the files than before: songs kept from an older version are then read once more.
const READS: u32 = 1;

/// A song as the library, the queue, the server and the background threads hold it: one copy, shared.
pub type Song = Arc<Track>;

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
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
    /// which disc of the album it is on (0: the file does not say)
    #[serde(default)]
    pub disc_no: u32,
    pub year: u32,
    pub duration: u32,
    pub mtime: u64,
    /// what was read from the file, see `READS`
    #[serde(default)]
    pub reads: u32,
    #[serde(skip)]
    pub hay: String,
    #[serde(skip)]
    pub sort_key: String,
}

pub fn fix_artist(s: &str, enabled: bool, keep: &[String]) -> String {
    split_artist(s, enabled, keep).join(", ")
}

/// The artists in a tag like "Artist1/Artist2", except for names in `keep` that have a slash themselves.
fn split_artist(s: &str, enabled: bool, keep: &[String]) -> Vec<String> {
    let s = s.trim();
    if !enabled || !s.contains('/') {
        return vec![s.to_string()];
    }
    let mut tmp = s.to_string();
    for k in keep.iter().filter(|k| k.contains('/')) {
        for v in [k.clone(), k.to_lowercase(), k.to_uppercase()] {
            tmp = tmp.replace(&v, &v.replace('/', "\u{1}"));
        }
    }
    tmp.split('/').map(|p| p.trim().replace('\u{1}', "/")).filter(|p| !p.is_empty()).collect()
}

/// Whether every word is somewhere in the title, artist or album. Both have to be in lower case.
pub fn has_words(hay: &str, words: &[&str]) -> bool {
    words.iter().all(|w| hay.contains(w))
}

/// Who each song belongs to on the artists page: a song by several artists is listed under all of them.
/// "A, B" may be two artists or one name with a comma ("Tyler, The Creator"), so it is only taken apart where one of
/// the parts has songs of its own.
pub fn artists_of(tracks: &[Song], enabled: bool, keep: &[String]) -> Vec<Vec<String>> {
    if !enabled {
        return tracks.iter().map(|t| vec![t.artist.clone()]).collect();
    }
    let mut all: Vec<Vec<String>> = tracks
        .iter()
        .map(|t| {
            let raw = if t.artist_raw.is_empty() { &t.artist } else { &t.artist_raw };
            let parts = split_artist(raw, true, keep);
            parts.iter().flat_map(|p| p.split(';')).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
        })
        .collect();
    let known: std::collections::HashSet<String> = all.iter().flatten().filter(|n| !n.contains(", ")).cloned().collect();
    for names in all.iter_mut() {
        let mut out: Vec<String> = Vec::with_capacity(names.len());
        for n in names.drain(..) {
            let parts: Vec<&str> = n.split(", ").map(str::trim).filter(|p| !p.is_empty()).collect();
            let whole = parts.len() < 2 || keep.iter().any(|k| k.eq_ignore_ascii_case(&n)) || !parts.iter().any(|p| known.contains(*p));
            if whole {
                out.push(n);
            } else {
                out.extend(parts.into_iter().map(String::from));
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|n| seen.insert(n.clone()));
        *names = out;
    }
    all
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

    /// whether `apply_fix` would change nothing
    fn is_fixed(&self, enabled: bool, keep: &[String]) -> bool {
        let same = |raw: &str, shown: &str| if raw.is_empty() { shown.is_empty() } else { fix_artist(raw, enabled, keep) == shown };
        !self.hay.is_empty() && same(&self.artist_raw, &self.artist) && same(&self.album_artist_raw, &self.album_artist)
    }

    /// the disc it is on: songs that do not say are on the first one, with those that say so
    pub fn disc(&self) -> u32 {
        self.disc_no.max(1)
    }

    pub fn first_artist(&self) -> String {
        self.artist.split(", ").next().unwrap_or("").to_string()
    }

    pub fn finalize(&mut self) {
        self.hay = format!("{} {} {}", self.title, self.artist, self.album).to_lowercase();
        self.sort_key = format!(
            "{}\u{1}{}\u{1}{:03}{:04}\u{1}{}",
            self.shown_album_artist().to_lowercase(),
            self.album.to_lowercase(),
            self.disc(),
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

/// Brings songs in line with the artist settings. Only songs that really change are copied.
pub fn fix_all(tracks: &mut [Song], enabled: bool, keep: &[String]) {
    for t in tracks.iter_mut().filter(|t| !t.is_fixed(enabled, keep)) {
        Arc::make_mut(t).apply_fix(enabled, keep);
    }
}

/// The number a text starts with: "3/12" is track 3, "2004-05-01" is the year 2004. 0 when there is none.
pub fn leading_number(s: &str) -> u32 {
    let s = s.trim_start();
    s[..s.bytes().take_while(u8::is_ascii_digit).count()].parse().unwrap_or(0)
}

fn seconds(m: std::io::Result<std::fs::Metadata>) -> u64 {
    m.and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn mtime(path: &Path) -> u64 {
    seconds(std::fs::metadata(path))
}

fn is_song(path: &Path) -> bool {
    path.extension().map(|e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x))).unwrap_or(false)
}

/// Reads the tags without the pictures in them, which can be many megabytes per file.
fn read_tags(path: &Path) -> Option<lofty::file::TaggedFile> {
    let no_pictures = lofty::config::ParseOptions::new().read_cover_art(false);
    let by_name = Probe::open(path).ok()?.options(no_pictures).read().ok();
    // a file with the wrong extension is recognised by its content
    by_name.or_else(|| Probe::open(path).ok()?.options(no_pictures).guess_file_type().ok()?.read().ok())
}

fn read_track(path: &Path, mt: u64) -> Track {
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
        reads: READS,
        ..Default::default()
    };
    if let Some(tagged) = read_tags(path) {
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
            t.disc_no = tag.disk().unwrap_or(0);
            t.year = tag.year().unwrap_or(0);
        }
    }
    t.artist_raw = t.artist.clone();
    t.album_artist_raw = t.album_artist.clone();
    t.finalize();
    t
}

pub fn read_one(path: &str) -> Option<Track> {
    let p = Path::new(path);
    (is_song(p) && p.is_file()).then(|| read_track(p, mtime(p)))
}

/// Reads the tags of many files, a few at a time: most of it is waiting for the disk.
fn read_many(files: &[(PathBuf, u64)], mut done: impl FnMut(Track)) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel();
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 6).min(files.len());
    std::thread::scope(|s| {
        for _ in 0..workers {
            let (tx, next) = (tx.clone(), &next);
            s.spawn(move || {
                while let Some((path, mt)) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    // one damaged file must not end the whole scan
                    let read = std::panic::catch_unwind(|| read_track(path, *mt));
                    if let Ok(t) = read {
                        let _ = tx.send(t);
                    }
                }
            });
        }
        drop(tx);
        rx.into_iter().for_each(&mut done);
    });
}

pub fn scan(
    dirs: &[String],
    extra: &[String],
    cache: &HashMap<String, Song>,
    mut progress: impl FnMut(usize),
) -> Vec<Song> {
    let mut out: Vec<Song> = Vec::new();
    let mut unread: Vec<(PathBuf, u64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // songs that did not change since the last scan are taken over as they are
    let mut add = |path: &Path, mt: u64| {
        let key = path.to_string_lossy();
        // (a folder inside another music folder is walked twice)
        if !seen.insert(key.to_string()) {
            return;
        }
        match cache.get(key.as_ref()) {
            Some(c) if c.mtime == mt && c.reads == READS => {
                out.push(c.clone());
                if out.len() % 500 == 0 {
                    progress(out.len());
                }
            }
            _ => unread.push((path.to_path_buf(), mt)),
        }
    };
    for d in dirs {
        for entry in WalkDir::new(d).follow_links(true).into_iter().filter_map(|e| e.ok()) {
            if entry.file_type().is_file() && is_song(entry.path()) {
                // (Windows already sent this along with the folder's contents)
                add(entry.path(), seconds(entry.metadata().map_err(Into::into)));
            }
        }
    }
    for f in extra.iter().map(Path::new) {
        if is_song(f) && f.is_file() {
            add(f, mtime(f));
        }
    }
    read_many(&unread, |t| {
        out.push(Arc::new(t));
        if out.len() % 50 == 0 {
            progress(out.len());
        }
    });
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

pub fn square_rgba(img: image::DynamicImage, max: u32) -> ([usize; 2], Vec<u8>) {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h).max(1);
    let img = if w == h { img } else { img.crop_imm((w - side) / 2, (h - side) / 2, side, side) };
    // most of the way down with the quick method: big covers are many times larger than what is shown
    let img = if side > max * 3 { img.thumbnail_exact(max * 2, max * 2) } else { img };
    let img = if side > max {
        img.resize_exact(max, max, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.into_rgba8();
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
        let mut pics: Vec<&lofty::picture::Picture> = tagged.tags().iter().flat_map(|t| t.pictures()).collect();
        pics.sort_by_key(|p| p.pic_type() != PictureType::CoverFront);
        for p in pics {
            if let Some(r) = decode_square(p.data(), max) {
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
    let tagged = read_tags(Path::new(path))?;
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
    fn discs_play_one_after_the_other() {
        let song = |disc_no, track_no| {
            let mut t = Track { title: format!("{disc_no}-{track_no}"), album: "A".into(), artist: "B".into(), disc_no, track_no, ..Default::default() };
            t.finalize();
            t
        };
        // (the first disc is not always marked as such)
        let mut all = vec![song(2, 1), song(1, 2), song(2, 2), song(0, 1), song(1, 12)];
        all.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        assert_eq!(all.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["0-1", "1-2", "1-12", "2-1", "2-2"]);
    }

    #[test]
    fn songs_are_listed_under_each_of_their_artists() {
        let keep = vec!["AC/DC".to_string()];
        let song = |artist: &str| {
            let mut t = Track { artist: artist.into(), ..Default::default() };
            t.apply_fix(true, &keep);
            Song::new(t)
        };
        let songs = ["Kanye West", "Kanye West/Pharrell", "Kanye West, Rihanna", "Tyler, The Creator", "AC/DC", "X; Y", "Kanye West/Kanye West"].map(song);
        let want: [&[&str]; 7] = [&["Kanye West"], &["Kanye West", "Pharrell"], &["Kanye West", "Rihanna"], &["Tyler, The Creator"], &["AC/DC"], &["X", "Y"], &["Kanye West"]];
        assert_eq!(artists_of(&songs, true, &keep), want);
        assert_eq!(artists_of(&songs[1..2], false, &keep), [["Kanye West, Pharrell"]]);
    }

    #[test]
    fn words_are_found_in_any_order() {
        let t = "stronger kanye west graduation";
        assert!(has_words(t, &["kanye", "stronger"]) && has_words(t, &[]));
        assert!(!has_words(t, &["kanye", "heartless"]));
    }

    #[test]
    fn never_invents_an_album() {
        let mut t = Track { title: "Some Song".into(), artist: "A".into(), ..Default::default() };
        t.apply_fix(true, &[]);
        assert_eq!(t.album, "");
    }
}
