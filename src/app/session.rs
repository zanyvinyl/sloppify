//! Saving: the settings files, and what was playing when the app closed.
use super::*;

impl App {
    /// Writes everything, changed or not.
    pub fn save_all(&mut self) {
        self.settings_dirty = true;
        self.playlists_dirty = true;
        self.profiles_dirty = true;
        self.flags_dirty = true;
        self.cover_urls_dirty = true;
        self.save_changed();
        config::save_compact("matches.json", &self.matches);
        config::save("pending.json", &self.pending);
    }

    pub(super) fn unsaved(&self) -> bool {
        self.settings_dirty || self.playlists_dirty || self.profiles_dirty || self.flags_dirty || self.cover_urls_dirty
    }

    /// Writes the files whose contents changed. (Matches and scrobbles are written where they change.)
    pub(super) fn save_changed(&mut self) {
        if std::mem::take(&mut self.settings_dirty) {
            config::save("settings.json", &self.settings);
        }
        if std::mem::take(&mut self.playlists_dirty) {
            config::save("playlists.json", &self.playlists);
        }
        if std::mem::take(&mut self.profiles_dirty) {
            config::save("profiles.json", &self.profiles);
        }
        if std::mem::take(&mut self.flags_dirty) {
            config::save("songflags.json", &self.flags);
        }
        if std::mem::take(&mut self.cover_urls_dirty) {
            config::save_compact("cover_urls.json", &self.cover_urls);
        }
        // (sharing playlists is a setting, so this may have changed with either file)
        self.share_lists();
        self.last_save = Instant::now();
    }

    /// Writes what is playing (song, position, queue) so the next start can pick it up.
    pub fn save_session(&mut self) {
        use std::hash::{Hash, Hasher};
        let q = &self.queue;
        let now = match &q.current {
            Some(cur) => config::SessionNow { current: cur.path.clone(), position: self.position(), pos: q.pos, from_user: q.from_user },
            None => config::SessionNow::default(),
        };
        // the queue can be thousands of songs long: it is only written when it is a different one
        let mut h = std::collections::hash_map::DefaultHasher::new();
        q.current.is_some().hash(&mut h);
        q.shuffle.hash(&mut h);
        for t in q.context.iter().chain(&q.original).chain(&q.user) {
            t.path.hash(&mut h);
        }
        (q.context.len(), q.original.len()).hash(&mut h);
        let print = h.finish();
        if self.session_saved != Some(print) {
            let s = match &q.current {
                Some(_) => config::Session {
                    current: now.current.clone(),
                    position: now.position,
                    context: q.context.iter().map(|t| t.path.clone()).collect(),
                    original: q.original.iter().map(|t| t.path.clone()).collect(),
                    pos: now.pos,
                    user: q.user.iter().map(|t| t.path.clone()).collect(),
                    shuffle: q.shuffle,
                    from_user: now.from_user,
                },
                None => config::Session::default(),
            };
            config::save_compact("session.json", &s);
            self.session_saved = Some(print);
        }
        config::save_compact("session_now.json", &now);
    }

    /// Brings back the song and queue from the last session, paused at the saved position.
    pub(super) fn restore_session(&mut self) {
        let s = config::load_session();
        if s.current.is_empty() {
            return;
        }
        let find = |app: &Self, p: &str| app.by_path.get(p).and_then(|&i| app.library.get(i)).cloned();
        let Some(cur) = find(self, &s.current) else { return };
        if !std::path::Path::new(&cur.path).exists() {
            return;
        }
        let list = |app: &Self, v: &[String]| v.iter().filter_map(|p| find(app, p)).collect::<Vec<Song>>();
        let (context, original, user) = (list(self, &s.context), list(self, &s.original), list(self, &s.user));
        self.queue.context = context;
        self.queue.original = original;
        // tracks missing from the library shift indexes, so find the current song again
        let len = self.queue.context.len();
        self.queue.pos = self.queue.context.iter().position(|t| t.path == cur.path).or(s.pos.filter(|p| *p < len));
        self.queue.user = user.into();
        self.queue.shuffle = s.shuffle;
        self.queue.from_user = s.from_user;
        self.queue.current = Some(cur.clone());
        self.restoring = true;
        self.start_track(cur);
        self.restoring = false;
        if self.player.as_ref().map(|p| p.has_track()).unwrap_or(false) {
            // stop a little before the very end so "finish the rest" still has a rest
            let dur = self.duration();
            let pos = if dur > 5.0 { s.position.min(dur - 3.0) } else { s.position };
            if let Some(p) = self.player.as_mut() {
                if pos > 1.0 {
                    p.seek(pos);
                }
            }
        }
        self.apply_identity();
    }

    /// Ctrl+R: saves everything, starts a fresh copy of the app and closes this one.
    pub fn restart(&mut self) {
        self.save_all();
        self.save_session();
        if let Some(exe) = crate::update::exe() {
            let _ = std::process::Command::new(exe)
                .args(std::env::args().skip(1))
                .env("SLOPPIFY_RESTART_DELAY_MS", "600")
                .spawn();
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.say("could not find the program to restart it");
        }
    }

    pub(super) fn autosave(&mut self) {
        // while music plays, keep the resume point fresh in case the app is killed
        if self.queue.current.is_some() && !self.paused && self.last_session_save.elapsed() > Duration::from_secs(10) {
            self.save_session();
            self.last_session_save = Instant::now();
        }
        if self.unsaved() && self.last_save.elapsed() > Duration::from_secs(1) {
            self.save_changed();
        }
    }
}
