//! Playing songs: starting, skipping, pausing, and telling Discord, Last.fm and the system about it.
use super::*;

impl App {
    pub fn play_indices(&mut self, idx: &[usize], start: usize) {
        let tracks: Vec<Song> = idx.iter().filter_map(|&i| self.library.get(i).cloned()).collect();
        if let Some(t) = self.queue.play_context(tracks, start) {
            self.start_track(t);
        }
    }

    pub fn start_track(&mut self, track: Song) {
        if self.fetch_remote(&track) {
            // silence the previous song: otherwise its end would skip the song being downloaded
            if let Some(p) = self.player.as_mut() {
                p.stop();
            }
            return;
        }
        let fade = self.settings.fade_ms;
        let Some(p) = self.player.as_mut() else {
            self.say("no audio output device found");
            return;
        };
        // (it waits for one: the song starts when something is plugged in)
        let silent = !p.has_device();
        p.fade_ms = fade;
        if self.restoring {
            p.pause();
        }
        if let Err(e) = p.play_now(&track.path) {
            p.stop();
            self.say(format!("cannot play {}: {e}", track.title));
            if self.skip_chain < 3 {
                self.skip_chain += 1;
                self.next_track(true);
            } else {
                self.skip_chain = 0;
                self.paused = true;
            }
            return;
        }
        if !self.restoring {
            p.resume();
        }
        self.paused = self.restoring;
        self.skip_chain = 0;
        self.begin_track(track);
        self.prefetch_next();
        if silent && !self.restoring {
            self.say("no audio output device found");
        }
    }

    pub(super) fn begin_track(&mut self, track: Song) {
        self.played = 0.0;
        self.scrobbled = false;
        self.counted = false;
        self.started_unix = now_unix();
        self.last_tick = Instant::now();
        self.cover = None;
        self.cover_image = None;
        self.cover_gen += 1;
        self.fs_rt.cover_bg = None;
        self.cover_color = None;
        self.cover_file = None;
        self.theme_dirty = true;
        self.lyrics = None;
        self.lyrics_loading = true;
        self.last_lyric = None;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{} - {}", track.artist, track.title)));

        let creds = self.creds();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let t = track.clone();
        let existing = self.matches.get(&t.path).cloned();
        // only a real address counts: "none" (perhaps just a failed connection) is asked again
        let existing_url = self.cover_urls.get(&t.path).filter(|u| u.starts_with("http")).cloned();
        let auto = self.settings.auto_match;
        // private songs are never sent to last.fm
        let now_playing = !self.restoring && self.settings.scrobble && self.scrobbling() && !self.flags.private.contains(&track.path);
        self.announce_later = self.restoring;
        let online = self.settings.fetch_lyrics_online;
        let siblings: Vec<String> = if track.album.is_empty() {
            Vec::new()
        } else {
            self.album_songs(&track.album_key()).iter().map(|&i| &self.library[i].path).filter(|p| **p != track.path).take(6).cloned().collect()
        };
        std::thread::spawn(move || {
            let local = library::load_cover(&t.path, 640).or_else(|| siblings.iter().find_map(|p| library::load_cover(p, 640)));
            let has_local = local.is_some();
            if let Some((size, rgba)) = local {
                deliver_cover(&tx, &ctx, &t.path, size, rgba, false);
            }
            let entry = match existing {
                Some(e) => Some(e),
                None if auto => {
                    let r = lastfm::auto_match(&creds.key, &t.path, &t.artist, &t.title, &t.album);
                    let _ = tx.send(Msg::Matched(t.path.clone(), r.clone()));
                    r
                }
                None => None,
            };
            let mut url = existing_url;
            if url.is_none() {
                if let Some(e) = &entry {
                    if e.cover_url.starts_with("http") {
                        url = Some(e.cover_url.clone());
                    }
                }
            }
            if url.is_none() {
                let (a, ti, al) = match &entry {
                    Some(e) => (e.artist.clone(), e.title.clone(), e.album.clone()),
                    None => (t.first_artist(), lastfm::clean(&t.title, true), t.album.clone()),
                };
                url = Some(lastfm::find_cover(&creds.key, &a, &ti, &al).unwrap_or_else(|| "none".into()));
            }
            if let Some(u) = &url {
                let _ = tx.send(Msg::CoverUrl(t.path.clone(), u.clone()));
                ctx.request_repaint();
                if !has_local && u.starts_with("http") {
                    if let Some((size, rgba)) = lastfm::download(u).and_then(|b| library::decode_square(&b, 640)) {
                        deliver_cover(&tx, &ctx, &t.path, size, rgba, true);
                    }
                }
            }
            let (a, ti, al) = match &entry {
                Some(e) => (e.artist.clone(), e.title.clone(), e.album.clone()),
                None => (t.first_artist(), lastfm::clean(&t.title, false), t.album.clone()),
            };
            if now_playing {
                let _ = lastfm::now_playing(&creds, &a, &ti, &al, t.duration);
            }
            let ly = lyrics::get(&t.path, &a, &ti, &al, t.duration, online, library::embedded_lyrics(&t.path));
            let _ = tx.send(Msg::Lyrics(t.path.clone(), ly));
            ctx.request_repaint();
        });

        self.sync_media();
        self.sync_discord();
        self.flush_pending();
    }

    pub fn refetch_lyrics(&mut self) {
        if let Some(t) = self.queue.current.as_ref() {
            lyrics::forget(&t.path);
        }
        self.reload_lyrics();
    }

    pub fn reload_lyrics(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        self.lyrics = None;
        self.lyrics_loading = true;
        let (a, ti, al) = self.meta(&t);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let online = self.settings.fetch_lyrics_online;
        std::thread::spawn(move || {
            let ly = lyrics::get(&t.path, &a, &ti, &al, t.duration, online, library::embedded_lyrics(&t.path));
            let _ = tx.send(Msg::Lyrics(t.path.clone(), ly));
            ctx.request_repaint();
        });
    }

    pub fn import_lyrics(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::Lyrics) {
            Ok(Some(f)) => {
                let r = lyrics::import_file(&t.path, &f);
                run(&tx, &ctx, move |a| match r {
                    Ok(()) => a.reload_lyrics(),
                    Err(e) => a.say(format!("could not import lyrics: {e}")),
                });
            }
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn toggle_pause(&mut self) {
        let has = self.player.as_ref().map(|p| p.has_track()).unwrap_or(false);
        if !has {
            if let Some(t) = self.queue.current.clone().or_else(|| self.queue.next(true)) {
                self.start_track(t);
            }
            return;
        }
        let was_paused = self.paused;
        if was_paused && std::mem::take(&mut self.announce_later) {
            // a song from the last session: the listen starts now
            self.started_unix = now_unix();
            self.announce();
        }
        let fade = self.settings.fade_ms;
        if let Some(p) = self.player.as_mut() {
            p.fade_ms = fade;
            if was_paused {
                p.resume();
            } else {
                p.pause();
            }
        }
        self.paused = !was_paused;
        self.last_tick = Instant::now();
        self.sync_discord();
        self.sync_media();
    }

    /// tells last.fm which song is playing
    pub(super) fn announce(&self) {
        let Some(t) = self.queue.current.clone() else { return };
        // private songs are never sent to last.fm
        if !self.settings.scrobble || !self.scrobbling() || self.flags.private.contains(&t.path) {
            return;
        }
        let (creds, (artist, title, album)) = (self.creds(), self.meta(&t));
        std::thread::spawn(move || {
            let _ = lastfm::now_playing(&creds, &artist, &title, &album, t.duration);
        });
    }

    pub fn next_track(&mut self, manual: bool) {
        match self.queue.next(manual) {
            Some(t) => self.start_track(t),
            None => {
                if let Some(p) = self.player.as_mut() {
                    p.stop();
                }
                self.paused = true;
                self.sync_discord();
                self.sync_media();
            }
        }
    }

    pub fn prev_track(&mut self) {
        if self.position() > 3.0 {
            self.seek(0.0);
        } else if let Some(t) = self.queue.prev() {
            self.start_track(t);
        } else {
            self.seek(0.0);
        }
    }

    pub fn seek(&mut self, secs: f32) {
        if let Some(p) = self.player.as_ref() {
            p.seek(secs);
        }
        self.last_lyric = None;
        self.sync_discord();
        self.sync_media();
    }

    /// "" is the device the system uses
    pub fn set_output(&mut self, device: String) {
        if let Some(p) = self.player.as_ref() {
            p.set_device(&device);
        }
        self.settings.output_device = device;
        self.settings_dirty = true;
    }

    /// Looks which sound devices there are.
    pub fn load_devices(&self) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let list = crate::output::devices();
            run(&tx, &ctx, move |a| a.devices = Some(list));
        });
    }

    pub fn set_volume(&mut self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        if let Some(p) = self.player.as_mut() {
            p.set_volume(v);
        }
        self.settings.volume = v;
        self.settings_dirty = true;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.queue.set_shuffle(on);
        self.settings.shuffle = on;
        self.settings_dirty = true;
    }

    pub fn cycle_repeat(&mut self) {
        self.queue.repeat = match self.queue.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.settings.repeat = self.queue.repeat;
        self.settings_dirty = true;
    }

    pub fn set_discord(&mut self, on: bool) {
        self.settings.discord_enabled = on;
        self.settings_dirty = true;
        if on && self.settings.discord_app_id.trim().is_empty() {
            self.say("set a discord application id in settings first");
        }
        self.sync_discord();
    }

    pub fn sync_discord(&mut self) {
        if !self.settings.discord_enabled || !self.settings.activity_enabled || self.paused || self.queue.current.is_none() {
            self.discord.clear();
            return;
        }
        let Some(t) = self.queue.current.clone() else { return };
        let start = now_unix() - self.position() as i64;
        if self.flags.private.contains(&t.path) {
            // others only see that something is playing, not what
            if self.settings.private_mode == 1 {
                self.discord.clear();
            } else {
                let s = &self.settings;
                self.discord.set(Presence {
                    app_id: s.discord_app_id.clone(),
                    name: s.discord_name.clone(),
                    details: s.private_details.clone(),
                    state: s.private_state.clone(),
                    large_text: String::new(),
                    large_image: None,
                    start,
                    end: None,
                    // the status line shows the first line ("???")
                    status_display: 2,
                });
            }
            return;
        }
        let (a, ti, al) = self.meta(&t);
        let dur = self.duration();
        let s = &self.settings;
        let exp = |tpl: &str| tpl.replace("{title}", &ti).replace("{artist}", &a).replace("{album}", &al);
        let image = self.cover_urls.get(&t.path).filter(|u| u.starts_with("http")).cloned();
        self.discord.set(Presence {
            app_id: s.discord_app_id.clone(),
            name: s.discord_name.clone(),
            details: exp(&s.discord_details),
            state: exp(&s.discord_state),
            large_text: exp(&s.discord_large_text),
            large_image: if s.discord_cover { image } else { None },
            start,
            end: if dur > 0.0 { Some(start + dur as i64) } else { None },
            status_display: s.discord_status,
        });
    }

    pub fn sync_media(&mut self) {
        let meta = self.queue.current.clone().map(|t| (self.meta(&t), t.duration));
        let pos = self.position();
        let paused = self.paused;
        let cover = self.cover_file.as_ref().map(|f| format!("file://{f}"));
        let Some(mc) = self.media.as_mut() else { return };
        if let Some(((a, t, al), dur)) = &meta {
            let _ = mc.set_metadata(MediaMetadata {
                title: Some(t),
                artist: Some(a),
                album: Some(al),
                cover_url: cover.as_deref(),
                duration: Some(Duration::from_secs(*dur as u64)),
            });
        }
        let progress = Some(MediaPosition(Duration::from_secs_f32(pos)));
        let _ = mc.set_playback(if paused {
            MediaPlayback::Paused { progress }
        } else {
            MediaPlayback::Playing { progress }
        });
    }

    pub(super) fn handle_media(&mut self, e: MediaControlEvent) {
        match e {
            MediaControlEvent::Play => {
                if self.paused {
                    self.toggle_pause();
                }
            }
            MediaControlEvent::Pause | MediaControlEvent::Stop => {
                if !self.paused {
                    self.toggle_pause();
                }
            }
            MediaControlEvent::Toggle => self.toggle_pause(),
            MediaControlEvent::Next => self.next_track(true),
            MediaControlEvent::Previous => self.prev_track(),
            MediaControlEvent::SetPosition(MediaPosition(d)) => self.seek(d.as_secs_f32()),
            MediaControlEvent::SeekBy(dir, d) => {
                let delta = d.as_secs_f32();
                let target = match dir {
                    SeekDirection::Forward => self.position() + delta,
                    SeekDirection::Backward => self.position() - delta,
                };
                self.seek(target);
            }
            MediaControlEvent::Seek(dir) => {
                let target = match dir {
                    SeekDirection::Forward => self.position() + 5.0,
                    SeekDirection::Backward => self.position() - 5.0,
                };
                self.seek(target);
            }
            _ => {}
        }
    }

    pub fn flush_pending(&mut self) {
        if self.sending || self.pending.is_empty() || !self.logged_in() {
            return;
        }
        self.sending = true;
        let batch = self.pending.clone();
        let creds = self.creds();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (sent, r) = lastfm::scrobble(&creds, &batch);
            run(&tx, &ctx, move |a| {
                a.sending = false;
                // they stay in the file until they have arrived, so closing the app now loses nothing
                a.pending.drain(..sent.min(a.pending.len()));
                config::save("pending.json", &a.pending);
                match r {
                    Err(e) => a.say(format!("scrobble failed, will retry later ({e})")),
                    // (one that was added in the meantime)
                    Ok(()) => a.flush_pending(),
                }
            });
        });
    }

    pub(super) fn scrobble_now(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        if self.flags.private.contains(&t.path) {
            return;
        }
        let (artist, title, album) = self.meta(&t);
        let entry = ScrobbleEntry {
            artist,
            title,
            album,
            timestamp: self.started_unix,
            duration: t.duration,
        };
        self.pending.push(entry);
        config::save("pending.json", &self.pending);
        self.flush_pending();
    }

    pub(super) fn advance_after_transition(&mut self) {
        let promoted = self.player.as_mut().map(|p| p.promote()).unwrap_or(false);
        match self.queue.next(false) {
            Some(t) => {
                let same = self.player.as_ref().and_then(|p| p.current_path()).as_deref() == Some(t.path.as_str());
                if promoted && same {
                    self.begin_track(t);
                } else {
                    self.start_track(t);
                }
            }
            None => {
                if let Some(p) = self.player.as_mut() {
                    p.stop();
                }
                self.paused = true;
                self.sync_discord();
                self.sync_media();
            }
        }
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let (fade, cf, gapless) = (self.settings.fade_ms, self.settings.crossfade_ms, self.settings.gapless);
        let exp = self.settings.volume_exp;
        let pause_fade = self.settings.pause_fade_ms;
        self.dance_tick(dt.min(0.1));
        if let Some(p) = self.player.as_mut() {
            p.fade_ms = fade;
            p.pause_fade_ms = pause_fade;
            if (p.exp - exp).abs() > 0.001 {
                p.set_exp(exp);
            }
            p.set_eq(self.settings.eq_on, self.settings.eq_bands);
        }
        let has = self.player.as_ref().map(|p| p.has_track()).unwrap_or(false);
        if self.queue.current.is_none() || !has {
            return;
        }
        if !self.paused {
            self.played += dt.min(1.0);
        }
        // two neighbouring songs of the same group are one piece: never crossfade them, always have the next one ready
        let next = self.queue.peek_next();
        let in_group_next = self.settings.group_seamless && {
            let cur_g = self.queue.current.as_ref().and_then(|t| self.queue.group_id(&t.path));
            let next_g = next.as_ref().and_then(|t| self.queue.group_id(&t.path));
            cur_g.is_some() && cur_g == next_g
        };
        let want = next.filter(|_| gapless || cf > 0 || in_group_next);
        let (dur, pos, paused) = (self.duration(), self.position(), self.paused);
        // a song shorter than the crossfade would be faded out as soon as it starts
        let cf = cf.min((dur * 500.0) as u32);
        let mut action = 0;
        if let Some(p) = self.player.as_mut() {
            // songs that run straight into each other also lose the silence at the join
            p.set_trim(in_group_next || (gapless && cf == 0));
            match &want {
                Some(w) => p.preload(&w.path),
                None => p.clear_next(),
            }
            let remaining = dur - pos;
            if cf > 0 && !in_group_next && !paused && p.next_path().is_some() && dur > 0.0 && remaining > 0.0 && remaining <= cf as f32 / 1000.0 {
                p.begin_crossfade(cf);
                action = 1;
            } else if p.current_finished() {
                action = if p.next_started() { 1 } else { 2 };
            }
        }
        match action {
            1 => self.advance_after_transition(),
            2 => self.next_track(false),
            _ => {}
        }
        // a listen counts after half the song, or four minutes of a long one
        if !self.counted {
            let dur = self.duration();
            if dur > 0.0 && self.played >= (dur * 0.5).min(240.0) {
                self.counted = true;
                if let Some(t) = self.queue.current.as_ref() {
                    let stat = self.plays.entry(t.path.clone()).or_default();
                    stat.count += 1;
                    stat.last = now_unix() as u64;
                    config::save_compact("plays.json", &self.plays);
                }
            }
        }
        if !self.scrobbled && self.settings.scrobble && self.scrobbling() {
            let dur = self.duration();
            if dur >= 30.0 && self.played >= (dur * 0.5).min(240.0) {
                self.scrobbled = true;
                self.scrobble_now();
            }
        }
    }
}
