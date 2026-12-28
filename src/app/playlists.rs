//! Playlists: making, deleting and their pictures.
use super::*;

/// What the window after importing a playlist shows.
pub struct Imported {
    pub text: String,
    /// songs that are not in the library
    pub missing: Vec<String>,
}

impl App {
    /// Everything that is remembered about a song goes along when its file is somewhere else now (old path -> new path).
    pub(super) fn songs_moved(&mut self, moved: &HashMap<String, String>) {
        if moved.is_empty() {
            return;
        }
        if self.playlists.songs_moved(moved) {
            self.playlists_dirty = true;
            self.data_version += 1;
        }
        if self.flags.songs_moved(moved) {
            self.flags_dirty = true;
        }
        let mut groups = self.groups.clone();
        if groups.iter_mut().fold(false, |any, g| crate::playlists::follow(g, moved) | any) {
            self.set_groups(groups);
        }
        let (mut plays, mut matches) = (false, false);
        for (old, new) in moved {
            if let Some(s) = self.plays.remove(old) {
                let to = self.plays.entry(new.clone()).or_default();
                to.count += s.count;
                to.last = to.last.max(s.last);
                plays = true;
            }
            if let Some(m) = self.matches.remove(old) {
                self.matches.entry(new.clone()).or_insert(m);
                matches = true;
            }
            if let Some(u) = self.cover_urls.remove(old) {
                self.cover_urls.entry(new.clone()).or_insert(u);
                self.cover_urls_dirty = true;
            }
        }
        if plays {
            config::save_compact("plays.json", &self.plays);
        }
        if matches {
            config::save_compact("matches.json", &self.matches);
        }
    }

    pub fn import_playlist_dialog(&self) {
        self.pick_then(dialog::Kind::Playlist, |a, p| a.import_playlist(&p));
    }

    /// Makes playlists out of an .m3u or .csv file. One that is here already gets the songs it does not have yet.
    pub fn import_playlist(&mut self, file: &str) {
        let (file, library) = (std::path::PathBuf::from(file), self.library.clone());
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        self.say("reading the playlist...");
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let lists = match listfile::read(&file) {
                Ok(l) => l,
                Err(e) => return run(&tx, &ctx, move |a| a.say(e)),
            };
            let dir = file.parent().unwrap_or(std::path::Path::new("")).to_path_buf();
            let finder = listfile::Finder::new(&library);
            let mut new: Vec<Song> = Vec::new();
            let mut missing: Vec<String> = Vec::new();
            let mut made: Vec<(String, Vec<String>)> = Vec::new();
            for l in lists {
                let mut paths = Vec::new();
                for e in &l.entries {
                    match finder.find(e, &dir) {
                        listfile::Found::Song(i) => paths.push(library[i].path.clone()),
                        listfile::Found::File(mut t) => {
                            t.apply_fix(en, &keep);
                            paths.push(t.path.clone());
                            new.push(Song::new(*t));
                        }
                        listfile::Found::Nothing => missing.push(e.label()),
                    }
                }
                made.push((l.name, paths));
            }
            run(&tx, &ctx, move |a| a.playlists_read(made, new, missing));
        });
    }

    fn playlists_read(&mut self, made: Vec<(String, Vec<String>)>, new: Vec<Song>, missing: Vec<String>) {
        for t in new {
            if !self.by_path.contains_key(&t.path) && !self.settings.extra_files.contains(&t.path) {
                self.settings.extra_files.push(t.path.clone());
                self.settings_dirty = true;
                self.library.push(t);
            }
        }
        let found: usize = made.iter().map(|m| m.1.len()).sum();
        let all = found + missing.len();
        let mut names = Vec::new();
        for (name, paths) in made.into_iter().filter(|m| !m.1.is_empty()) {
            let i = self.playlists.lists.iter().position(|l| l.name == name).unwrap_or_else(|| {
                self.playlists.lists.push(Playlist { name: name.clone(), ..Default::default() });
                self.playlists.lists.len() - 1
            });
            let list = &mut self.playlists.lists[i].tracks;
            let mut have: HashSet<String> = list.iter().cloned().collect();
            list.extend(paths.into_iter().filter(|p| have.insert(p.clone())));
            self.playlists_dirty = true;
            self.view = View::Playlist(i);
            names.push(name);
        }
        self.rebuild_index();
        let what = if names.is_empty() { "nothing was imported".to_string() } else { format!("imported {}", names.join(", ")) };
        if missing.is_empty() {
            self.say(format!("{what}: {}", crate::ui::count(found, "song")));
        } else {
            self.imported = Some(Imported { text: format!("{what}: {found} of {all} songs are in your library."), missing });
        }
    }

    /// `list`: the number of a playlist, or None for the liked songs
    pub fn export_playlist(&self, list: Option<usize>) {
        let (name, paths) = match list {
            None => ("liked".to_string(), &self.playlists.liked),
            Some(i) => match self.playlists.lists.get(i) {
                Some(l) => (l.name.clone(), &l.tracks),
                None => return,
            },
        };
        let songs: Vec<Song> = paths.iter().filter_map(|p| self.library.get(*self.by_path.get(p)?).cloned()).collect();
        self.pick_then(dialog::Kind::SavePlaylist, move |a, mut file| {
            let lower = file.to_lowercase();
            if !lower.ends_with(".m3u8") && !lower.ends_with(".m3u") {
                file += ".m3u8";
            }
            let text = listfile::write(&name, &songs, std::path::Path::new(&file));
            a.say(match std::fs::write(&file, text) {
                Ok(()) => format!("saved {name} ({})", crate::ui::count(songs.len(), "song")),
                Err(e) => format!("could not save the playlist: {e}"),
            });
        });
    }

    pub fn create_playlist(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.playlists.lists.push(Playlist {
            name: name.to_string(),
            tracks: vec![],
            image: String::new(),
        });
        self.playlists_dirty = true;
        self.view = View::Playlist(self.playlists.lists.len() - 1);
    }

    pub fn delete_playlist(&mut self, i: usize) {
        if i < self.playlists.lists.len() {
            self.playlists.lists.remove(i);
            self.playlists_dirty = true;
            self.data_version += 1;
            // only leave the page when it was the deleted playlist; later ones move up by one
            if let View::Playlist(v) = self.view {
                if v == i {
                    self.view = View::Songs;
                } else if v > i {
                    self.view = View::Playlist(v - 1);
                }
            }
            self.rename_playlist = None;
        }
    }

    pub fn pick_playlist_image(&self, idx: usize) {
        let Some(name) = self.playlists.lists.get(idx).map(|l| l.name.clone()) else { return };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::Image) {
            Ok(Some(f)) => {
                let dir = config::dir().join("playlist_art");
                let _ = std::fs::create_dir_all(&dir);
                let gif = f.to_lowercase().ends_with(".gif");
                let ext = if gif { "gif" } else { "png" };
                let dest = dir.join(format!("{:x}.{ext}", md5::compute(format!("{f}{}", now_unix()).as_bytes())));
                let still = library::load_image_file(&f, 512);
                let saved = if gif {
                    // kept as it is, so it goes on moving
                    still.is_some() && std::fs::copy(&f, &dest).is_ok()
                } else {
                    still
                        .and_then(|(s, rgba)| image::RgbaImage::from_raw(s[0] as u32, s[1] as u32, rgba))
                        .map(|img| img.save(&dest).is_ok())
                        .unwrap_or(false)
                };
                run(&tx, &ctx, move |a| {
                    if saved {
                        let at = if a.playlists.lists.get(idx).map_or(false, |l| l.name == name) {
                            Some(idx)
                        } else {
                            a.playlists.lists.iter().position(|l| l.name == name)
                        };
                        if let Some(l) = at.and_then(|i| a.playlists.lists.get_mut(i)) {
                            let old = format!("pl:{}", l.image);
                            l.image = dest.to_string_lossy().to_string();
                            a.art.remove(&old);
                            a.art_pending.remove(&old);
                            a.playlists_dirty = true;
                        }
                    } else {
                        a.say("could not read that image");
                    }
                });
            }
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }
}
