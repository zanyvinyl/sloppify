use crate::app::{run, App};
use crate::dialog::{self, Kind};
use crate::lastfm;
use crate::theme::c;
use eframe::egui::{self, RichText};

impl App {
    pub fn pick_then(&self, kind: Kind, f: impl FnOnce(&mut App, String) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(kind) {
            Ok(Some(p)) => run(&tx, &ctx, move |a| f(a, p)),
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn settings_view(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("settings").heading().strong());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.settings_identity(ui);
            self.settings_library(ui);
            self.settings_playback(ui);
            self.settings_lastfm(ui);
            self.settings_server(ui);
            self.settings_lyrics_discord(ui);
            self.settings_profiles(ui);
            self.settings_help(ui);
        });
    }

    fn section(&self, title: &str) -> egui::CollapsingHeader {
        egui::CollapsingHeader::new(RichText::new(title).strong().size(16.0)).default_open(true)
    }

    fn settings_identity(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("app name and icon").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("name");
                let r = ui.add(egui::TextEdit::singleline(&mut self.settings.app_name).desired_width(220.0));
                if r.changed() {
                    self.settings_dirty = true;
                }
                if r.lost_focus() {
                    self.apply_identity();
                    // keep the name even if the app is closed in a hurry
                    self.save_all();
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(if self.settings.app_icon.is_empty() { "built-in icon" } else { &self.settings.app_icon }).small().color(muted));
                if ui.button("choose icon...").clicked() {
                    self.pick_then(Kind::Image, |a, p| {
                        a.settings.app_icon = p;
                        a.settings_dirty = true;
                        a.apply_identity();
                    });
                }
                if !self.settings.app_icon.is_empty() && ui.button("reset").clicked() {
                    self.settings.app_icon.clear();
                    self.settings_dirty = true;
                    self.apply_identity();
                }
            });
            if ui.button("update launcher entry").clicked() {
                self.write_launcher();
            }
            ui.label(
                RichText::new("applies to the window, top bar and discord. the media widget updates on restart.")
                    .small()
                    .color(muted),
            );
        });
        ui.add_space(8.0);
    }

    fn settings_library(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("library").show(ui, |ui| {
            let mut remove = None;
            for (i, d) in self.settings.music_dirs.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(d);
                    if ui.small_button("remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.settings.music_dirs.remove(i);
                self.settings_dirty = true;
            }
            ui.horizontal(|ui| {
                if ui.button("add folder...").clicked() {
                    self.pick_then(Kind::Folder, |a, p| {
                        if !a.settings.music_dirs.contains(&p) {
                            a.settings.music_dirs.push(p);
                            a.settings_dirty = true;
                            a.rescan();
                        }
                    });
                }
                if ui.add_enabled(!self.scanning, egui::Button::new("rescan library")).clicked() {
                    self.rescan();
                }
                ui.label(RichText::new(format!("{} tracks", self.library.len())).color(muted));
            });
            ui.label(RichText::new("mp3, flac, ogg, wav, m4a and aac. you can also drop song files onto the window.").small().color(muted));
            ui.add_space(6.0);
            if ui
                .checkbox(&mut self.settings.split_artists, "split artists on /")
                .changed()
            {
                self.settings_dirty = true;
                self.reapply_library_settings();
            }
            ui.horizontal(|ui| {
                ui.label("keep as written:");
                if ui.add(egui::TextEdit::singleline(&mut self.keep_text).desired_width(220.0)).lost_focus() {
                    self.settings.artist_keep = self
                        .keep_text
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    self.settings_dirty = true;
                    self.reapply_library_settings();
                }
            });
        });
        ui.add_space(8.0);
    }

    fn settings_playback(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("playback").show(ui, |ui| {
            if ui.checkbox(&mut self.settings.gapless, "gapless playback").changed() {
                self.settings_dirty = true;
            }
            if ui.checkbox(&mut self.settings.resume_session, "resume where I left off").changed() {
                self.settings_dirty = true;
            }
            if ui.checkbox(&mut self.settings.group_seamless, "no gap inside groups").changed() {
                self.settings_dirty = true;
            }
            let mut cf = self.settings.crossfade_ms as f32 / 1000.0;
            if ui.add(egui::Slider::new(&mut cf, 0.0..=12.0).text("crossfade (s)")).changed() {
                self.settings.crossfade_ms = (cf * 1000.0) as u32;
                self.settings_dirty = true;
            }
            let mut fade = self.settings.fade_ms as f32;
            if ui.add(egui::Slider::new(&mut fade, 0.0..=1500.0).text("skip fade (ms)")).changed() {
                self.settings.fade_ms = fade as u32;
                self.settings_dirty = true;
            }
            let mut pf = self.settings.pause_fade_ms as f32;
            if ui.add(egui::Slider::new(&mut pf, 0.0..=400.0).text("pause fade (ms)")).changed() {
                self.settings.pause_fade_ms = pf as u32;
                self.settings_dirty = true;
            }
            if ui.add(egui::Slider::new(&mut self.settings.volume_exp, 1.0..=4.0).text("volume curve")).changed() {
                self.settings_dirty = true;
            }
            ui.label(RichText::new("higher = finer control at low volume.").small().color(muted));
        });
        ui.add_space(8.0);
    }

    fn settings_server(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("server").show(ui, |ui| {
            let mut on = self.settings.server_enabled;
            if ui.checkbox(&mut on, "host my songs").changed() {
                self.settings.server_enabled = on;
                self.settings_dirty = true;
                self.apply_server();
            }
            let mut restart = false;
            let mut pw_edited = false;
            egui::Grid::new("server_grid").num_columns(2).show(ui, |ui| {
                ui.label("port");
                let mut port = self.settings.server_port as u32;
                let r = ui.add(egui::DragValue::new(&mut port).range(1024..=65535));
                if r.changed() {
                    self.settings.server_port = port as u16;
                    self.settings_dirty = true;
                }
                // a running server restarts with the new port once editing is finished
                if (r.lost_focus() || r.drag_stopped()) && self.server.as_ref().map_or(false, |s| s.port != self.settings.server_port) {
                    restart = true;
                }
                ui.end_row();
                ui.label("password");
                let r = ui.add(egui::TextEdit::singleline(&mut self.settings.server_password).password(true).desired_width(200.0));
                if r.changed() {
                    self.settings_dirty = true;
                    pw_edited = true;
                }
                if r.lost_focus() && self.server.is_some() && ui.memory(|m| m.data.get_temp::<bool>(egui::Id::new("srv_pw_edited")).unwrap_or(false)) {
                    restart = true;
                }
                if pw_edited {
                    ui.memory_mut(|m| m.data.insert_temp(egui::Id::new("srv_pw_edited"), true));
                }
                ui.end_row();
            });
            if restart {
                ui.memory_mut(|m| m.data.insert_temp(egui::Id::new("srv_pw_edited"), false));
                self.apply_server();
            }
            if let Some(port) = self.server.as_ref().map(|s| s.port) {
                ui.label(RichText::new(format!("running on port {port}")).small().color(muted));
                // the address other devices type in; hidden until asked for
                let ip = self.server_ip.clone().unwrap_or_else(|| "unknown".into());
                ui.horizontal(|ui| {
                    ui.label("address");
                    if self.server_ip_shown {
                        ui.add(egui::Label::new(RichText::new(format!("{ip}:{port}")).monospace()).selectable(true));
                    } else {
                        ui.label(RichText::new("•••.•••.•••.•••").monospace().color(muted));
                    }
                    if ui.button(if self.server_ip_shown { "hide" } else { "reveal" }).clicked() {
                        self.server_ip_shown = !self.server_ip_shown;
                    }
                });
            }
            ui.add_space(6.0);
            ui.label(RichText::new("remote songs").strong());
            egui::Grid::new("remote_grid").num_columns(2).show(ui, |ui| {
                ui.label("address");
                if ui.add(egui::TextEdit::singleline(&mut self.settings.remote_url).hint_text("192.168.1.5:8765").desired_width(200.0)).changed() {
                    self.settings_dirty = true;
                }
                ui.end_row();
                ui.label("password");
                if ui.add(egui::TextEdit::singleline(&mut self.settings.remote_password).password(true).desired_width(200.0)).changed() {
                    self.settings_dirty = true;
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("connect").clicked() {
                    self.sync_remote();
                }
                if !self.remote.is_empty() && ui.button("remove remote songs").clicked() {
                    self.clear_remote();
                }
            });
            ui.label(RichText::new(format!("{} remote songs", self.remote.len())).small().color(muted));
        });
        ui.add_space(8.0);
    }

    fn settings_lastfm(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("last.fm").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("api account:").small().color(muted));
                ui.hyperlink_to(RichText::new("last.fm/api/account/create").small(), "https://www.last.fm/api/account/create");
                ui.label(RichText::new("(only needed for scrobbling)").small().color(muted));
            });
            egui::Grid::new("lfm_grid").num_columns(2).show(ui, |ui| {
                ui.label("api key");
                if ui.add(egui::TextEdit::singleline(&mut self.settings.lastfm_key).desired_width(300.0)).changed() {
                    self.settings_dirty = true;
                }
                ui.end_row();
                ui.label("shared secret");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.settings.lastfm_secret).password(true).desired_width(300.0))
                    .changed()
                {
                    self.settings_dirty = true;
                }
                ui.end_row();
            });
            let ready = !self.settings.lastfm_key.trim().is_empty() && !self.settings.lastfm_secret.trim().is_empty();
            if self.logged_in() {
                ui.horizontal(|ui| {
                    ui.label(format!("connected as {}", self.settings.lastfm_user));
                    if ui.button("disconnect").clicked() {
                        self.settings.lastfm_session.clear();
                        self.settings.lastfm_user.clear();
                        self.settings_dirty = true;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.add_enabled(ready, egui::Button::new("connect")).clicked() {
                        let (k, s) = (self.settings.lastfm_key.trim().to_string(), self.settings.lastfm_secret.trim().to_string());
                        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                        std::thread::spawn(move || {
                            let r = lastfm::get_token(&k, &s);
                            run(&tx, &ctx, move |a| match r {
                                Ok(token) => {
                                    let url = lastfm::auth_url(a.settings.lastfm_key.trim(), &token);
                                    crate::sys::open_url(&url);
                                    a.lastfm_token = Some(token);
                                    a.say("authorize in your browser, then press finish");
                                }
                                Err(e) => a.say(format!("last.fm: {e}")),
                            });
                        });
                    }
                    if let Some(tok) = self.lastfm_token.clone() {
                        if ui.button("finish (after authorizing in browser)").clicked() {
                            let (k, s) = (self.settings.lastfm_key.trim().to_string(), self.settings.lastfm_secret.trim().to_string());
                            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                            std::thread::spawn(move || {
                                let r = lastfm::get_session(&k, &s, &tok);
                                run(&tx, &ctx, move |a| match r {
                                    Ok((name, sk)) => {
                                        a.settings.lastfm_user = name.clone();
                                        a.settings.lastfm_session = sk;
                                        a.lastfm_token = None;
                                        a.settings_dirty = true;
                                        a.say(format!("connected to last.fm as {name}"));
                                        a.flush_pending();
                                        a.refresh_avatar();
                                    }
                                    Err(e) => a.say(format!("last.fm: {e}")),
                                });
                            });
                        }
                    }
                });
            }
            if ui.checkbox(&mut self.settings.scrobble, "scrobble").changed() {
                self.settings_dirty = true;
            }
            if ui.checkbox(&mut self.settings.auto_match, "auto-match songs").changed() {
                self.settings_dirty = true;
            }
            ui.label(
                RichText::new(format!(
                    "{} matches, {} scrobbles waiting",
                    self.matches.len(),
                    self.pending.len()
                ))
                .small()
                .color(muted),
            );
                        if ui.button("test web lookup").on_hover_text("checks that songs can be matched without an api key").clicked() {
                let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let r = crate::lfmweb::track_info_why("Daft Punk", "Get Lucky");
                    crate::app::run(&tx, &ctx, move |a| match r {
                        Ok(m) => a.say(format!("web lookup works: {} - {} ({})", m.artist, m.title, if m.cover.is_empty() { "no cover" } else { "cover found" })),
                        Err(e) => a.say(format!("web lookup failed: {e}")),
                    });
                });
            }
ui.add_space(6.0);
            ui.label(RichText::new("profile picture").strong());
            let mut mode = self.settings.avatar_mode;
            let before = mode;
            ui.horizontal(|ui| {
                ui.radio_value(&mut mode, 0, "use my last.fm picture");
                ui.radio_value(&mut mode, 1, "use a local image");
            });
            if mode == 1 {
                super::centered_row(ui, |ui| {
                    ui.label(RichText::new(if self.settings.avatar_path.is_empty() { "none chosen" } else { &self.settings.avatar_path }).small().color(muted));
                    if ui.button("choose image...").clicked() {
                        self.pick_then(Kind::Image, |a, p| {
                            a.settings.avatar_path = p;
                            a.settings_dirty = true;
                            a.refresh_avatar();
                        });
                    }
                });
            }
            if mode != before {
                self.settings.avatar_mode = mode;
                self.settings_dirty = true;
                self.refresh_avatar();
            }
        });
        ui.add_space(8.0);
    }

    fn settings_lyrics_discord(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("lyrics").show(ui, |ui| {
            if ui
                .checkbox(&mut self.settings.fetch_lyrics_online, "fetch lyrics online")
                .changed()
            {
                self.settings_dirty = true;
            }
        });
        ui.add_space(8.0);
        self.section("discord").show(ui, |ui| {
            let mut on = self.settings.discord_enabled;
            if ui.checkbox(&mut on, "display discord status").changed() {
                self.set_discord(on);
            }
            let mut changed = false;
            egui::Grid::new("dc_grid").num_columns(2).show(ui, |ui| {
                ui.label("application id");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_app_id).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("activity name");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_name).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("line 1");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_details).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("line 2");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_state).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("cover hover text");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_large_text).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("status shows");
                egui::ComboBox::from_id_salt("dc_status")
                    .selected_text(["activity name", "line 2 (artist)", "line 1 (song)"][self.settings.discord_status.min(2) as usize])
                    .show_ui(ui, |ui| {
                        for (i, l) in ["activity name", "line 2 (artist)", "line 1 (song)"].iter().enumerate() {
                            changed |= ui.selectable_value(&mut self.settings.discord_status, i as u8, *l).changed();
                        }
                    });
                ui.end_row();
            });
            changed |= ui.checkbox(&mut self.settings.discord_cover, "show album cover").changed();
            ui.add_space(4.0);
            ui.label(RichText::new("private songs").strong());
            egui::ComboBox::from_id_salt("private_mode")
                .selected_text(["show a placeholder instead", "show nothing at all"][self.settings.private_mode.min(1) as usize])
                .show_ui(ui, |ui| {
                    for (i, l) in ["show a placeholder instead", "show nothing at all"].iter().enumerate() {
                        changed |= ui.selectable_value(&mut self.settings.private_mode, i as u8, *l).changed();
                    }
                });
            if self.settings.private_mode == 0 {
                egui::Grid::new("private_grid").num_columns(2).show(ui, |ui| {
                    ui.label("first line");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.private_details).desired_width(200.0)).changed();
                    ui.end_row();
                    ui.label("second line");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.private_state).desired_width(200.0)).changed();
                    ui.end_row();
                });
            }
            if changed {
                self.settings_dirty = true;
                self.sync_discord();
            }
            ui.label(
                RichText::new("{title}, {artist} and {album} work in the text fields.")
                    .small()
                    .color(muted),
            );
        });
        ui.add_space(8.0);
    }

    fn settings_profiles(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("appearance profiles").show(ui, |ui| {
            let saved = self.profiles.iter().find(|p| p.name == self.ui.name).cloned();
            let unsaved = saved.as_ref().map(|s| *s != self.ui).unwrap_or(true);
            let mut load: Option<String> = None;
            ui.horizontal(|ui| {
                ui.label("profile");
                egui::ComboBox::from_id_salt("profile_pick")
                    .selected_text(format!("{}{}", self.ui.name, if unsaved { " *" } else { "" }))
                    .show_ui(ui, |ui| {
                        for p in &self.profiles {
                            if ui.selectable_label(p.name == self.ui.name, &p.name).clicked() {
                                load = Some(p.name.clone());
                            }
                        }
                    });
                if unsaved && ui.button("revert").clicked() {
                    load = Some(self.ui.name.clone());
                }
            });
            if let Some(n) = load {
                self.load_profile(&n);
            }
            ui.horizontal(|ui| {
                ui.label("name");
                ui.add(egui::TextEdit::singleline(&mut self.profile_name).desired_width(180.0));
                if ui.button("save").clicked() {
                    self.save_profile();
                }
                if ui.button("delete").clicked() {
                    self.delete_profile();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("export .zcfg...").clicked() {
                    self.export_profile();
                }
                if ui.button("import .zcfg...").clicked() {
                    self.import_profile_dialog();
                }
            });
            let mut split = self.ui.split_panels;
            if ui.checkbox(&mut split, "separate side panels").changed() {
                self.set_split(split);
            }
            ui.add_space(6.0);
            if ui.button(RichText::new("customize").strong()).clicked() {
                self.edit_mode = true;
                self.view = crate::app::View::Songs;
            }
            ui.label(
                RichText::new("restyle the app by clicking any part of it.")
                    .small()
                    .color(muted),
            );
        });
        ui.add_space(8.0);
    }

    fn settings_help(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        egui::CollapsingHeader::new(RichText::new("shortcuts").strong().size(16.0))
            .default_open(false)
            .show(ui, |ui| {
                for line in [
                    "space: play / pause",
                    "ctrl + left / right: previous / next",
                    "ctrl + up / down, or scroll over the volume slider: volume",
                    "click, ctrl+click, shift+click: select songs. drag to a playlist or the queue",
                    "double click a row: play from there",
                    "right click a row: more actions",
                    "click a synced lyric line: seek to it",
                    "F11: fullscreen (esc leaves)",
                    "media keys and playerctl work through mpris",
                ] {
                    ui.label(RichText::new(line).color(muted));
                }
            });
    }
}
