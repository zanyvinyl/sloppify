//! Playlist files: .m3u / .m3u8 as other players write them, and the .csv lists that Exportify, TuneMyMusic and
//! Soundiiz make out of Spotify, Apple Music and other playlists. Those only name the songs, so they are looked up in
//! the library by artist and title.
use crate::lastfm::norm;
use crate::library::{self, Song, Track};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// a song in a playlist file: where it is, what it is called, or both
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub path: String,
    pub artist: String,
    pub title: String,
    pub album: String,
    /// in seconds, 0 when it is not known
    pub duration: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub name: String,
    pub entries: Vec<Entry>,
}

impl Entry {
    /// for people: "artist - title", or the name of the file
    pub fn label(&self) -> String {
        match (self.artist.is_empty(), self.title.is_empty()) {
            (false, false) => format!("{} - {}", self.artist, self.title),
            (true, false) => self.title.clone(),
            _ => file_name(&self.path).to_string(),
        }
    }
}

pub fn is_list(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    matches!(ext.as_str(), "m3u" | "m3u8" | "csv")
}

/// The text of a file. Old .m3u files are not in UTF-8 but in the encoding of the computer they come from, which is
/// nearly always the western one.
fn decode(b: &[u8]) -> String {
    let wide = |b: &[u8], get: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| get([c[0], c[1]])).collect::<Vec<_>>());
    match b {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => match std::str::from_utf8(b) {
            Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
            Err(_) => b.iter().map(|&c| c as char).collect(),
        },
    }
}

/// Reads a playlist file. A .csv can have several playlists in it.
pub fn read(file: &Path) -> Result<Vec<List>, String> {
    let size = std::fs::metadata(file).map_err(|e| format!("cannot read that file: {e}"))?.len();
    if size > 32 << 20 {
        return Err("that is not a playlist file".into());
    }
    let text = decode(&std::fs::read(file).map_err(|e| format!("cannot read that file: {e}"))?);
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let csv = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    // (Exportify writes "my_playlist.csv")
    let mut lists = if csv { parse_csv(&text, stem.replace('_', " ").trim())? } else { vec![parse_m3u(&text, &stem)] };
    lists.retain(|l| !l.entries.is_empty());
    if lists.is_empty() { Err("there are no songs in that file".into()) } else { Ok(lists) }
}

/// "Artist - Title" in its two parts
fn split_name(s: &str) -> (String, String) {
    match s.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => (a.trim().to_string(), t.trim().to_string()),
        _ => (String::new(), s.trim().to_string()),
    }
}

fn parse_m3u(text: &str, name: &str) -> List {
    let mut list = List { name: name.to_string(), entries: Vec::new() };
    let mut next = Entry::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (secs, title) = info.split_once(',').unwrap_or((info, ""));
            let secs = secs.split_whitespace().next().unwrap_or("").parse::<f64>().unwrap_or(0.0);
            next.duration = secs.max(0.0).round() as u32;
            (next.artist, next.title) = split_name(title);
        } else if let Some(n) = line.strip_prefix("#PLAYLIST:") {
            if !n.trim().is_empty() {
                list.name = n.trim().to_string();
            }
        } else if let Some(a) = line.strip_prefix("#EXTALB:") {
            next.album = a.trim().to_string();
        } else if !line.starts_with('#') {
            let mut e = std::mem::take(&mut next);
            e.path = line.to_string();
            if e.title.is_empty() {
                // ("03 - Artist - Title")
                let stem = library_stem(line);
                let numbered = stem.split_once(" - ").filter(|(n, _)| n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()));
                (e.artist, e.title) = split_name(numbered.map_or(stem, |(_, name)| name));
            }
            list.entries.push(e);
        }
    }
    list
}

/// The rows of a .csv. Fields in quotes can have separators and line breaks in them.
fn rows(text: &str) -> Vec<Vec<String>> {
    let head = text.lines().next().unwrap_or("");
    let sep = [',', ';', '\t'].into_iter().max_by_key(|s| (head.matches(*s).count(), *s == ',')).unwrap_or(',');
    let (mut out, mut row, mut field, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c if c == sep && !quoted => row.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out
}

fn parse_csv(text: &str, name: &str) -> Result<Vec<List>, String> {
    let mut rows = rows(text).into_iter();
    let head: Vec<String> = rows.next().unwrap_or_default().iter().map(|h| norm(h)).collect();
    let column = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let title = column(&["trackname", "title", "track", "song", "songname", "name"]);
    let artist = column(&["artistnames", "artistname", "artist", "artists", "trackartist"]);
    let Some(title) = title else { return Err("this .csv has no column with song titles".into()) };
    let album = column(&["albumname", "album", "albumtitle"]);
    let in_ms = column(&["trackdurationms", "durationms"]);
    let list_name = column(&["playlistname", "playlist"]);
    let mut out: Vec<List> = Vec::new();
    for r in rows {
        let get = |c: Option<usize>| c.and_then(|c| r.get(c)).map(|s| s.trim().to_string()).unwrap_or_default();
        let e = Entry {
            path: String::new(),
            artist: get(artist),
            title: get(Some(title)),
            album: get(album),
            duration: get(in_ms).parse::<u64>().map(|ms| (ms / 1000) as u32).unwrap_or(0),
        };
        if e.title.is_empty() {
            continue;
        }
        let of = Some(get(list_name)).filter(|n| !n.is_empty()).unwrap_or_else(|| name.to_string());
        match out.iter_mut().find(|l| l.name == of) {
            Some(l) => l.entries.push(e),
            None => out.push(List { name: of, entries: vec![e] }),
        }
    }
    Ok(out)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// the name of a song file without its extension (other text after a dot belongs to the name)
fn library_stem(path: &str) -> &str {
    let n = file_name(path);
    match n.rsplit_once('.') {
        Some((stem, ext)) if (2..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) && !stem.is_empty() => stem,
        _ => n,
    }
}

/// The place on this computer that a line of a playlist means. `None` for addresses on the internet.
fn place(line: &str, dir: &Path) -> Option<PathBuf> {
    let mut p = line.to_string();
    if let Some(rest) = line.strip_prefix("file://") {
        p = crate::server::percent_decode(rest.strip_prefix("localhost").unwrap_or(rest));
        if cfg!(windows) {
            p = p.trim_start_matches('/').to_string();
        }
    } else if line.contains("://") || line.starts_with("spotify:") {
        return None;
    }
    if cfg!(not(windows)) {
        p = p.replace('\\', "/");
    }
    let mut out = PathBuf::new();
    for c in dir.join(p).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => drop(out.pop()),
            c => out.push(c),
        }
    }
    Some(out)
}

/// how paths are compared: Windows and macOS do not tell "Song.mp3" from "song.MP3"
fn same_path(p: &str) -> String {
    let p = p.replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) { p.to_lowercase() } else { p }
}

/// letters with accents as the plain ones
fn plain(c: char) -> char {
    const PLAIN: [(&str, char); 14] = [
        ("àáâãäåāăą", 'a'), ("çćč", 'c'), ("ďđ", 'd'), ("èéêëēėęě", 'e'), ("ğ", 'g'), ("ìíîïīı", 'i'), ("łľ", 'l'),
        ("ñńň", 'n'), ("òóôõöøōő", 'o'), ("řŕ", 'r'), ("śšş", 's'), ("ťţ", 't'), ("ùúûüūůű", 'u'), ("ýÿ", 'y'),
    ];
    if c.is_ascii() { c } else { PLAIN.iter().find(|(s, _)| s.contains(c)).map_or(c, |p| p.1) }
}

fn simple(s: &str) -> String {
    let s = s.trim().to_lowercase().replace('&', " and ");
    norm(s.strip_prefix("the ").unwrap_or(&s)).chars().map(plain).collect()
}

/// A title without what stores add to it: "Song (feat. Someone)", "Song - Remastered 2011" and "Song" are the same.
fn title_key(s: &str) -> String {
    let mut t = crate::lastfm::clean(s, true).to_lowercase();
    if let Some((front, end)) = t.rsplit_once(" - ") {
        if ["remaster", "single version", "album version", "original mix", "feat", "with "].iter().any(|w| end.contains(w)) {
            t = front.to_string();
        }
    }
    for w in [" feat. ", " ft. ", " featuring "] {
        if let Some((front, _)) = t.split_once(w) {
            t = front.to_string();
        }
    }
    let k = simple(&t);
    if k.is_empty() { s.trim().to_lowercase() } else { k }
}

/// everybody in "A, B & C feat. D"
fn people(s: &str) -> Vec<String> {
    let mut s = s.to_lowercase();
    for w in [" feat. ", " ft. ", " featuring ", " & ", " x ", ";", "/", " and "] {
        s = s.replace(w, ",");
    }
    s.split(',').map(simple).filter(|p| !p.is_empty()).collect()
}

/// "Unknown Artist" and the like: nothing that could contradict another name
fn nobody(artist: &str) -> bool {
    matches!(norm(artist).as_str(), "" | "unknown" | "unknownartist" | "variousartists")
}

fn same_artist(a: &str, b: &str) -> bool {
    if simple(a) == simple(b) {
        return true;
    }
    let (a, b) = (people(a), people(b));
    a.iter().any(|x| b.contains(x))
}

/// Finds the songs of playlist files in the library.
pub struct Finder<'a> {
    songs: &'a [Song],
    paths: HashMap<String, usize>,
    /// by the name of the file alone; None when several have it
    files: HashMap<String, Option<usize>>,
    titles: HashMap<String, Vec<usize>>,
}

pub enum Found {
    /// a place in the library
    Song(usize),
    /// a song file that is not in the library yet
    File(Box<Track>),
    Nothing,
}

impl<'a> Finder<'a> {
    pub fn new(songs: &'a [Song]) -> Self {
        let mut f = Finder { songs, paths: HashMap::new(), files: HashMap::new(), titles: HashMap::new() };
        for (i, t) in songs.iter().enumerate() {
            f.paths.insert(same_path(&t.path), i);
            f.files.entry(same_path(file_name(&t.path))).and_modify(|e| *e = None).or_insert(Some(i));
            f.titles.entry(title_key(&t.title)).or_default().push(i);
            // a file without tags has "Artist - Title" as its title
            if nobody(&t.artist) {
                let (artist, title) = split_name(&t.title);
                if !artist.is_empty() {
                    f.titles.entry(title_key(&title)).or_default().push(i);
                }
            }
        }
        f
    }

    /// `dir` is the folder of the playlist: what is in it usually starts from there.
    pub fn find(&self, e: &Entry, dir: &Path) -> Found {
        let at = if e.path.is_empty() { None } else { place(&e.path, dir) };
        if let Some(p) = &at {
            let p = p.to_string_lossy();
            if let Some(&i) = self.paths.get(&same_path(&p)) {
                return Found::Song(i);
            }
            if let Some(t) = library::read_one(&p) {
                return Found::File(Box::new(t));
            }
            // the music may be in another folder than on the computer the playlist comes from
            if let Some(&Some(i)) = self.files.get(&same_path(file_name(&e.path))) {
                // ("01.mp3" says nothing: the name has to fit as well when there is one)
                let t = &self.songs[i];
                if e.title.is_empty() || title_key(&t.title) == title_key(&e.title) || library_stem(&e.path).chars().filter(|c| c.is_alphabetic()).count() > 5 {
                    return Found::Song(i);
                }
            }
        }
        self.by_name(e).map_or(Found::Nothing, Found::Song)
    }

    fn by_name(&self, e: &Entry) -> Option<usize> {
        if e.title.is_empty() {
            return None;
        }
        let fits = |&&i: &&usize| {
            let t = &self.songs[i];
            if nobody(&e.artist) {
                return true;
            }
            let who = if nobody(&t.artist) { split_name(&t.title).0 } else { t.artist.clone() };
            // ("03 Moby" is Moby, but "50 Cent" is not Cent)
            same_artist(&who, &e.artist) || same_artist(&who, crate::lastfm::strip_number(&e.artist)) || (!t.album_artist.is_empty() && same_artist(&t.album_artist, &e.artist))
        };
        let score = |i: usize| {
            let t = &self.songs[i];
            let album = !e.album.is_empty() && simple(&t.album) == simple(&e.album);
            let length = e.duration > 0 && t.duration.abs_diff(e.duration) <= 3;
            // "Song (Live)" must not be taken for "Song" when both are there
            let exact = simple(&t.title) == simple(&e.title);
            (exact as u8) * 4 + (album as u8) * 2 + length as u8
        };
        let hits: Vec<usize> = self.titles.get(&title_key(&e.title))?.iter().filter(fits).copied().collect();
        // (the first of equally good ones)
        let best = hits.iter().map(|&i| score(i)).max()?;
        // with no artist to go by, a title that several people have is a guess
        if nobody(&e.artist) && hits.iter().any(|&i| !same_artist(&self.songs[i].artist, &self.songs[hits[0]].artist)) {
            return None;
        }
        hits.into_iter().find(|&i| score(i) == best)
    }
}

/// The text of a .m3u8 file that will be saved as `file`. Songs below its folder are written relative to it, so the
/// folder can be moved or copied to a phone.
pub fn write(name: &str, songs: &[Song], file: &Path) -> String {
    let line = |s: &str| s.replace(['\r', '\n'], " ");
    let dir = file.parent().unwrap_or(Path::new(""));
    let mut out = format!("#EXTM3U\n#PLAYLIST:{}\n", line(name));
    for t in songs {
        let path = Path::new(&t.path);
        let path = match path.strip_prefix(dir) {
            Ok(p) if !dir.as_os_str().is_empty() => p.to_string_lossy().replace('\\', "/"),
            _ => t.path.clone(),
        };
        // (a name that starts with # would be read as a comment)
        let path = if path.starts_with('#') { format!("./{path}") } else { path };
        out += &format!("#EXTINF:{},{} - {}\n", t.duration, line(&t.artist), line(&t.title));
        if !t.album.is_empty() {
            out += &format!("#EXTALB:{}\n", line(&t.album));
        }
        out += &format!("{path}\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(path: &str, artist: &str, title: &str, album: &str, duration: u32) -> Song {
        Track { path: path.into(), artist: artist.into(), title: title.into(), album: album.into(), duration, ..Default::default() }.into()
    }

    fn found(f: &Finder, e: &Entry, dir: &Path) -> Option<usize> {
        match f.find(e, dir) {
            Found::Song(i) => Some(i),
            _ => None,
        }
    }

    fn named(artist: &str, title: &str) -> Entry {
        Entry { artist: artist.into(), title: title.into(), ..Default::default() }
    }

    #[test]
    fn reads_m3u() {
        let l = parse_m3u("#EXTM3U\r\n#PLAYLIST:My mix\r\n#EXTINF:215,Daft Punk - One More Time\r\nmusic\\one.mp3\r\n\r\n#EXTINF:-1 x=\"y\",Aerodynamic\nb.mp3\n/m/03 Moby - Porcelain.flac\nMr. Oizo - Flat Beat\n", "file");
        assert_eq!(l.name, "My mix");
        assert_eq!(l.entries.len(), 4);
        assert_eq!(l.entries[0], Entry { path: "music\\one.mp3".into(), artist: "Daft Punk".into(), title: "One More Time".into(), duration: 215, ..Default::default() });
        assert_eq!((l.entries[1].title.as_str(), l.entries[1].duration), ("Aerodynamic", 0));
        assert_eq!(l.entries[2].title, "Porcelain");
        assert_eq!(l.entries[3].label(), "Mr. Oizo - Flat Beat");
        assert_eq!(decode(b"Beyonc\xe9"), "Beyonc\u{e9}");
        assert_eq!(decode(b"\xef\xbb\xbf#EXTM3U"), "#EXTM3U");
        assert_eq!(decode(&[0xff, 0xfe, b'a', 0, b'b', 0]), "ab");
    }

    #[test]
    fn reads_the_lists_of_spotify_exporters() {
        // Exportify
        let l = parse_csv("\"Track URI\",\"Track Name\",\"Album Name\",\"Artist Name(s)\",\"Track Duration (ms)\"\n\"spotify:track:1\",\"Say \"\"Hi\"\", Bob\",\"An\nAlbum\",\"A, B\",\"201500\"\n", "road trip").unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name, "road trip");
        assert_eq!(l[0].entries, [Entry { path: String::new(), artist: "A, B".into(), title: "Say \"Hi\", Bob".into(), album: "An\nAlbum".into(), duration: 201 }]);
        // TuneMyMusic puts all playlists into one file
        let l = parse_csv("Track name,Artist name,Album,Playlist name,Type,ISRC\r\nx,A,,one,Playlist,1\r\ny,B,,two,Playlist,2\r\nz,C,,one,Playlist,3", "all").unwrap();
        assert_eq!(l.iter().map(|l| (l.name.as_str(), l.entries.len())).collect::<Vec<_>>(), [("one", 2), ("two", 1)]);
        // Soundiiz
        assert_eq!(parse_csv("title;artist;album;isrc;\nx;A;B;1;\n", "s").unwrap()[0].entries[0].artist, "A");
        assert!(parse_csv("a,b\n1,2", "s").is_err());
    }

    #[test]
    fn finds_songs_by_name() {
        let songs = [
            song("/m/1.mp3", "Queen", "Bohemian Rhapsody", "A Night at the Opera", 354),
            song("/m/2.mp3", "Queen", "Bohemian Rhapsody (Live)", "Live Killers", 360),
            song("/m/3.mp3", "Beyoncé, JAY-Z", "Crazy in Love (feat. JAY-Z)", "", 236),
            song("/m/4.mp3", "Unknown Artist", "Daft Punk - Digital Love", "", 300),
            song("/m/5.mp3", "One", "Intro", "", 60),
            song("/m/6.mp3", "Two", "Intro", "", 60),
            song("/m/7.mp3", "Queen", "Bohemian Rhapsody", "Greatest Hits", 354),
        ];
        let f = Finder::new(&songs);
        let dir = Path::new("/lists");
        let hit = |a: &str, t: &str| found(&f, &named(a, t), dir);
        assert_eq!(hit("Queen", "Bohemian Rhapsody - Remastered 2011"), Some(0));
        assert_eq!(hit("queen", "Bohemian Rhapsody (Live)"), Some(1));
        assert_eq!(hit("Beyonce", "Crazy In Love"), Some(2));
        assert_eq!(hit("Daft Punk", "Digital Love"), Some(3));
        assert_eq!(hit("Two", "Intro"), Some(5));
        assert_eq!(hit("07 Two", "Intro"), Some(5));
        assert_eq!(hit("Three", "Intro"), None, "another artist's song is not taken");
        assert_eq!(hit("", "Intro"), None, "could be either");
        assert_eq!(hit("", "Digital Love"), Some(3));
        let e = Entry { album: "Greatest Hits".into(), ..named("Queen", "Bohemian Rhapsody") };
        assert_eq!(found(&f, &e, dir), Some(6), "the album decides between equal ones");
    }

    #[test]
    fn finds_songs_by_their_place() {
        let base = std::env::temp_dir().join("sloppify-lists");
        let at = |p: &str| base.join(p).to_string_lossy().to_string();
        let songs = [song(&at("music/a.mp3"), "A", "a", "", 0), song(&at("music/Some Song.mp3"), "B", "b", "", 0), song(&at("music/01.mp3"), "C", "c", "", 0)];
        let f = Finder::new(&songs);
        let hit = |p: &str| found(&f, &Entry { path: p.into(), title: "other".into(), ..Default::default() }, &base.join("lists"));
        assert_eq!(hit("../music/a.mp3"), Some(0));
        assert_eq!(hit("..\\music\\a.mp3"), Some(0));
        assert_eq!(hit(&at("music/a.mp3")), Some(0));
        assert_eq!(hit("D:\\Old Computer\\Some Song.mp3"), Some(1), "moved, but the name is telling");
        assert_eq!(hit("elsewhere/01.mp3"), None, "the name says nothing");
        assert_eq!(hit("https://example.com/a.mp3"), None);
        let url = format!("file://{}{}", if cfg!(windows) { "/" } else { "" }, at("music/Some Song.mp3").replace('\\', "/").replace(' ', "%20"));
        assert_eq!(hit(&url), Some(1));
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        let dir = std::env::temp_dir().join(format!("sloppify-m3u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let inside = dir.join("sub").join("#1 hit.mp3").to_string_lossy().to_string();
        let top = dir.join("#2.mp3").to_string_lossy().to_string();
        let songs = [song(&inside, "Ä/B", "one\ntwo", "Al", 12), song("/far/away/x.flac", "C", "x", "", 0), song(&top, "D", "d", "", 3)];
        let file = dir.join("my list.m3u8");
        let text = write("my list", &songs, &file);
        assert!(text.contains("\nsub/#1 hit.mp3\n") && text.contains("\n./#2.mp3\n"), "{text}");
        std::fs::write(&file, text).unwrap();
        let back = read(&file).unwrap();
        assert_eq!((back.len(), back[0].name.as_str()), (1, "my list"));
        let f = Finder::new(&songs);
        assert_eq!(back[0].entries.iter().map(|e| found(&f, e, &dir)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
