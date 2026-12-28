//! Songs of another computer: connecting to its server, downloading, and sharing this library.
use super::*;

impl App {
    /// hands the songs to the song server (nothing while it is off)
    pub(super) fn share_library(&self) {
        if let Ok(mut sh) = self.server_shared.lock() {
            let songs = if self.server.is_some() { &self.library[..] } else { &[] };
            sh.set(songs, &crate::remote::cache_dir().to_string_lossy());
        }
        self.share_lists();
    }

    /// puts the songs of the remote server into the library (replacing the ones that were there)
    pub fn merge_remote(&mut self) {
        let prefix = crate::remote::cache_dir().to_string_lossy().to_string();
        self.library.retain(|t| !t.path.starts_with(&prefix));
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        // a song you already have as a file is not listed a second time
        let have: HashMap<(String, String), String> =
            self.library.iter().rev().map(|t| ((t.title.to_lowercase(), t.first_artist().to_lowercase()), t.path.clone())).collect();
        for r in self.remote.iter_mut() {
            library::fix_all(std::slice::from_mut(&mut r.track), en, &keep);
        }
        // playlists that have the server's copy go on with the file
        let mut moved = HashMap::new();
        for t in self.remote.iter().map(|r| &r.track) {
            match have.get(&(t.title.to_lowercase(), t.first_artist().to_lowercase())) {
                Some(file) => drop(moved.insert(t.path.clone(), file.clone())),
                None => self.library.push(t.clone()),
            }
        }
        self.songs_moved(&moved);
        self.library.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        crate::remote::set_sources(&self.remote, &self.settings.remote_password);
        self.retry_missing_art();
    }

    /// starts or stops the song server to match the settings
    pub fn apply_server(&mut self) {
        self.server = None;
        self.server_ip_shown = false;
        if !self.settings.server_enabled {
            self.share_library();
            return;
        }
        self.server_ip = crate::server::local_ip();
        match crate::server::start(self.settings.server_port, self.settings.server_password.clone(), self.server_shared.clone()) {
            Ok(s) => self.server = Some(s),
            Err(e) => {
                self.settings.server_enabled = false;
                self.settings_dirty = true;
                self.say(e);
            }
        }
        self.share_library();
    }

    /// hands the playlists to the song server, or takes them away when sharing is off
    pub fn share_lists(&self) {
        let lists = if self.settings.share_playlists && self.server.is_some() { self.playlists.shared() } else { Vec::new() };
        if let Ok(mut sh) = self.server_shared.lock() {
            sh.lists = lists;
        }
    }

    /// copies a shared playlist here: the songs, their covers and lyrics, and the playlist itself
    pub fn download_playlist(&mut self, n: usize) {
        let Some(list) = self.remote_lists.get(n).cloned() else { return };
        let Some(music) = self.settings.music_dirs.first().cloned() else {
            self.say("add a music folder in settings first");
            return;
        };
        let remote_dir = crate::remote::cache_dir().to_string_lossy().to_string();
        // songs that are already here as files are not downloaded again
        let have: HashMap<(String, String), String> = self
            .library
            .iter()
            .filter(|t| !t.path.starts_with(&remote_dir))
            .map(|t| ((t.title.to_lowercase(), t.first_artist().to_lowercase()), t.path.clone()))
            .collect();
        let items: Vec<(String, Song, String)> = list
            .songs
            .iter()
            .filter_map(|id| {
                let tail = format!("/api/stream/{id}");
                self.remote.iter().find(|r| r.url.ends_with(&tail)).map(|r| (id.clone(), r.track.clone(), r.url.clone()))
            })
            .collect();
        let (url, pw) = (self.settings.remote_url.clone(), self.settings.remote_password.clone());
        self.say(format!("downloading {} ({} songs)...", list.name, items.len()));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let clean = |s: &str| s.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(90).collect::<String>();
            let mut folder = clean(&list.name);
            if folder.trim_matches(['.', ' ']).is_empty() {
                folder = "playlist".into();
            }
            let dir = std::path::Path::new(&music).join("server playlists").join(folder);
            let _ = std::fs::create_dir_all(&dir);
            let mut paths: Vec<String> = Vec::new();
            let mut failed = 0;
            for (id, t, song_url) in items {
                let path = match have.get(&(t.title.to_lowercase(), t.first_artist().to_lowercase())) {
                    Some(p) => p.clone(),
                    None => {
                        let ext = std::path::Path::new(&t.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp3".into());
                        let target = dir.join(format!("{} - {}.{ext}", clean(&t.first_artist()), clean(&t.title))).to_string_lossy().to_string();
                        if !std::path::Path::new(&target).exists() {
                            if crate::remote::download(&song_url, &pw, &target).is_err() {
                                failed += 1;
                                continue;
                            }
                            // a cover that was only a picture next to the file on the other computer is put inside it
                            if library::load_cover(&target, 8).is_none() {
                                if let Some(b) = crate::remote::cover(&t.path) {
                                    let _ = library::write_tags(&target, &library::TagEdit { cover: Some(b), ..Default::default() });
                                }
                            }
                        }
                        target
                    }
                };
                // lyrics the person already has for this song are left alone
                if crate::lyrics::local(&path).is_none() {
                    if let Some((ext, text)) = crate::remote::lyrics(&url, &pw, &id) {
                        let _ = std::fs::write(std::path::Path::new(&path).with_extension(ext), text);
                    }
                }
                paths.push(path);
            }
            let mut image = String::new();
            if list.has_image {
                if let Some(b) = crate::remote::playlist_image(&url, &pw, list.index) {
                    // the name tells later whether the picture moves
                    let file = dir.join(if b.starts_with(b"GIF8") { ".playlist-picture.gif" } else { ".playlist-picture" });
                    if std::fs::write(&file, b).is_ok() {
                        image = file.to_string_lossy().to_string();
                    }
                }
            }
            run(&tx, &ctx, move |a| {
                let count = paths.len();
                match a.playlists.lists.iter().position(|l| l.name == list.name) {
                    Some(i) => {
                        let l = &mut a.playlists.lists[i];
                        // downloading again adds what is new and keeps what was added here
                        for p in paths {
                            if !l.tracks.contains(&p) {
                                l.tracks.push(p);
                            }
                        }
                        if l.image.is_empty() {
                            l.image = image;
                        }
                    }
                    None => a.playlists.lists.push(Playlist { name: list.name.clone(), tracks: paths, image }),
                }
                a.playlists_dirty = true;
                if failed > 0 {
                    a.say(format!("got {count} songs of {}, {failed} could not be downloaded", list.name));
                } else {
                    a.say(format!("got {} ({count} songs)", list.name));
                }
                a.rescan();
            });
        });
    }

    /// reads the song list of the other computer
    pub fn sync_remote(&mut self) {
        let (url, pw) = (self.settings.remote_url.clone(), self.settings.remote_password.clone());
        if url.trim().is_empty() {
            self.say("enter the address of the server first");
            return;
        }
        self.say("connecting...");
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = crate::remote::sync(&url, &pw);
            let lists = if r.is_ok() { crate::remote::playlists(&url, &pw) } else { Vec::new() };
            run(&tx, &ctx, move |a| match r {
                Ok(list) => {
                    if crate::remote::NO_COVERS.load(std::sync::atomic::Ordering::Relaxed) {
                        a.say("the server is running an older sloppify that cannot send album covers: update it and restart it");
                    } else {
                        a.say(format!("added {} songs from the server", list.len()));
                    }
                    a.remote = list;
                    a.remote_lists = lists;
                    config::save_compact("remote.json", &a.remote);
                    a.merge_remote();
                    a.rebuild_index();
                    config::save_compact("library.json", &a.library);
                    a.fetch_remote_covers();
                }
                Err(e) => a.say(e),
            });
        });
    }

    /// Downloads the album covers of the connected server, so they are there before they are scrolled to.
    pub(super) fn fetch_remote_covers(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        crate::remote::stop_covers();
        if crate::remote::NO_COVERS.load(Relaxed) {
            return;
        }
        let mut albums: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for r in &self.remote {
            let songs = albums.entry(r.track.art_key()).or_default();
            if songs.len() < 3 {
                songs.push(r.track.path.clone());
            }
        }
        let albums: Vec<Vec<String>> = albums.into_values().collect();
        if albums.is_empty() {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let new = crate::remote::all_covers(&crate::remote::cache_dir(), &albums, || ctx.request_repaint());
            run(&tx, &ctx, move |a| {
                // the lists may have given up on some of them while the server was busy
                a.retry_missing_art();
                match new {
                    Some(n) if n > 0 => a.say(format!("downloaded {}", crate::ui::count(n, "album cover"))),
                    _ => {}
                }
            });
        });
    }

    pub fn clear_remote(&mut self) {
        crate::remote::stop_covers();
        self.remote.clear();
        self.remote_lists.clear();
        config::save_compact("remote.json", &self.remote);
        self.merge_remote();
        self.rebuild_index();
        config::save_compact("library.json", &self.library);
    }

    /// a song that lives on the server is downloaded first, then played
    pub(super) fn fetch_remote(&mut self, track: &Song) -> bool {
        if std::path::Path::new(&track.path).exists() {
            return false;
        }
        if !self.remote.iter().any(|r| r.track.path == track.path) {
            return false;
        }
        self.say(format!("downloading {}...", track.title));
        self.spawn_download(track);
        true
    }

    /// downloads a server song in the background (once). When it is done and it is the current song, it starts.
    pub(super) fn spawn_download(&mut self, track: &Song) {
        let Some(url) = self.remote.iter().find(|r| r.track.path == track.path).map(|r| r.url.clone()) else { return };
        if !self.remote_dl.insert(track.path.clone()) {
            return;
        }
        let (tx, ctx, t, pw) = (self.tx.clone(), self.ctx.clone(), track.clone(), self.settings.remote_password.clone());
        std::thread::spawn(move || {
            let r = crate::remote::download(&url, &pw, &t.path);
            run(&tx, &ctx, move |a| {
                a.remote_dl.remove(&t.path);
                match r {
                    Ok(()) => {
                        // only start it if it is still the song the person wants
                        if a.queue.current.as_ref().map(|c| c.path == t.path).unwrap_or(false) {
                            a.start_track(t);
                        }
                    }
                    Err(e) => {
                        // a background fetch of an upcoming song fails quietly; the current song is skipped
                        if a.queue.current.as_ref().map(|c| c.path == t.path).unwrap_or(false) {
                            a.say(format!("{} isn't available ({e})", t.title));
                            if a.skip_chain < 3 {
                                a.skip_chain += 1;
                                a.next_track(true);
                            } else {
                                a.skip_chain = 0;
                                if let Some(p) = a.player.as_mut() {
                                    p.stop();
                                }
                                a.paused = true;
                            }
                        }
                    }
                }
            });
        });
    }

    /// the next song of the queue is fetched from the server while the current one plays
    pub(super) fn prefetch_next(&mut self) {
        if let Some(t) = self.queue.peek_next() {
            if !std::path::Path::new(&t.path).exists() {
                self.spawn_download(&t);
            }
        }
    }

    /// copies songs from the server into the first music folder, so they are ordinary local songs
    pub fn save_remote(&mut self, idx: &[usize]) {
        let Some(dest) = self.settings.music_dirs.first().cloned() else {
            self.say("add a music folder in settings first");
            return;
        };
        let items: Vec<(Song, String)> = idx
            .iter()
            .filter_map(|&i| self.library.get(i))
            .filter_map(|t| self.remote.iter().find(|r| r.track.path == t.path).map(|r| (t.clone(), r.url.clone())))
            .collect();
        if items.is_empty() {
            return;
        }
        self.say(format!("downloading {} song(s)...", items.len()));
        let (tx, ctx, pw) = (self.tx.clone(), self.ctx.clone(), self.settings.remote_password.clone());
        std::thread::spawn(move || {
            // (where it was in the cache, the song as it is now)
            let mut saved: Vec<(String, Track)> = Vec::new();
            let mut err = String::new();
            for (t, url) in items {
                if !std::path::Path::new(&t.path).exists() {
                    if let Err(e) = crate::remote::download(&url, &pw, &t.path) {
                        err = e;
                        continue;
                    }
                }
                let clean = |s: &str| s.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>();
                let ext = std::path::Path::new(&t.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp3".into());
                let base = format!("{} - {}", clean(&t.first_artist()), clean(&t.title));
                let mut target = std::path::Path::new(&dest).join(format!("{base}.{ext}"));
                let mut n = 2;
                while target.exists() {
                    target = std::path::Path::new(&dest).join(format!("{base} ({n}).{ext}"));
                    n += 1;
                }
                match std::fs::copy(&t.path, &target) {
                    Ok(_) => {
                        let _ = std::fs::remove_file(&t.path);
                        match library::read_one(&target.to_string_lossy()) {
                            Some(new) => saved.push((t.path.clone(), new)),
                            None => err = format!("could not read {}", target.display()),
                        }
                    }
                    Err(e) => err = format!("could not save {}: {e}", t.title),
                }
            }
            run(&tx, &ctx, move |a| {
                if !saved.is_empty() {
                    let count = saved.len();
                    let mut moved = HashMap::new();
                    for (old, mut t) in saved {
                        t.apply_fix(a.settings.split_artists, &a.settings.artist_keep);
                        let t = Song::new(t);
                        moved.insert(old.clone(), t.path.clone());
                        a.queue.replace(&old, &t);
                        a.library.push(t);
                    }
                    a.remote.retain(|r| !moved.contains_key(&r.track.path));
                    config::save_compact("remote.json", &a.remote);
                    a.songs_moved(&moved);
                    a.say(format!("saved {count} song(s) to your music folder"));
                    a.merge_remote();
                    a.rebuild_index();
                    a.rescan();
                } else if !err.is_empty() {
                    a.say(err);
                }
            });
        });
    }
}
