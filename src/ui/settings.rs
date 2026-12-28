use crate::app::{run, App};
use crate::dialog::{self, Kind};
use crate::lastfm;
use crate::theme::c;
use crate::eq;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense};

/// A settings section on its own rounded card.
struct Card {
    title: String,
    open: bool,
    fill: egui::Color32,
    rounding: f32,
}

impl Card {
    /// folded up until clicked
    fn closed(mut self) -> Self {
        self.open = false;
        self
    }

    fn show(self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::none().fill(self.fill).rounding(self.rounding).inner_margin(egui::Margin::symmetric(16.0, 12.0)).show(ui, |ui| {
            ui.set_width((ui.available_width()).min(600.0));
            egui::CollapsingHeader::new(RichText::new(self.title).strong().size(16.0)).default_open(self.open).show_unindented(ui, |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                add(ui);
            });
        });
    }
}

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
            // what gets changed often first, one-time setup further down
            self.settings_library(ui);
            self.settings_playback(ui);
            self.settings_equalizer(ui);
            self.settings_profiles(ui);
            self.settings_identity(ui);
            self.settings_lyrics_discord(ui);
            self.settings_lastfm(ui);
            self.settings_server(ui);
            self.settings_updates(ui);
            self.settings_help(ui);
        });
    }

    fn section(&self, title: &str) -> Card {
        Card { title: title.to_string(), open: true, fill: c(self.ui.surface).gamma_multiply(0.45), rounding: self.ui.rounding.min(14.0) }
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
                self.rescan();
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
                ui.label(RichText::new(super::count(self.library.len(), "song")).color(muted));
            });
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
        self.section("playback").show(ui, |ui| {
            self.output_picker(ui);
            if ui.checkbox(&mut self.settings.gapless, "gapless playback").changed() {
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
            let curve = ui.add(egui::Slider::new(&mut self.settings.volume_exp, 1.0..=4.0).text("volume curve"));
            if curve.on_hover_text("higher = finer control at low volume").changed() {
                self.settings_dirty = true;
            }
            if ui.checkbox(&mut self.settings.resume_session, "resume where you left off").changed() {
                self.settings_dirty = true;
            }
        });
        ui.add_space(8.0);
    }

    /// which speakers or headphones to play on
    fn output_picker(&mut self, ui: &mut egui::Ui) {
        const SYSTEM: &str = "system default";
        let now = self.settings.output_device.clone();
        let mut pick = now.clone();
        // (looked up before the list is opened: it would come up empty otherwise)
        if self.devices.is_none() {
            self.devices = Some(vec![]);
            self.load_devices();
        }
        let devices = self.devices.clone().unwrap_or_default();
        let name = devices.iter().find(|(id, _)| *id == now).map(|(_, l)| l.clone());
        let name = name.or_else(|| Some(self.settings.output_name.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| now.clone());
        let mut opened = false;
        ui.horizontal(|ui| {
            ui.label("play on");
            let shown = if now.is_empty() { SYSTEM } else { &name };
            let list = egui::ComboBox::from_id_salt("output_device").width(280.0).selected_text(shown).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, String::new(), SYSTEM);
                for (id, label) in &devices {
                    ui.selectable_value(&mut pick, id.clone(), label);
                }
                // one that is unplugged stays chosen, and is used again when it is back
                if !now.is_empty() && !devices.iter().any(|(id, _)| *id == now) {
                    ui.selectable_value(&mut pick, now.clone(), format!("{name} (not connected)"));
                }
            });
            opened = list.response.clicked();
        });
        if opened {
            self.load_devices();
        }
        if pick != now {
            self.settings.output_name = devices.into_iter().find(|(id, _)| *id == pick).map(|(_, l)| l).unwrap_or_default();
            self.set_output(pick);
        }
    }

    fn settings_equalizer(&mut self, ui: &mut egui::Ui) {
        let (muted, text) = (c(self.ui.muted), c(self.ui.text));
        let accent = self.accent_c();
        self.section("equalizer").show(ui, |ui| {
            let mut on = self.settings.eq_on;
            let mut bands = self.settings.eq_bands;
            ui.horizontal(|ui| {
                ui.checkbox(&mut on, "on");
                let name = eq::PRESETS.iter().find(|(_, g)| *g == bands).map(|(n, _)| *n).unwrap_or("custom");
                egui::ComboBox::from_id_salt("eq_preset").selected_text(name).width(160.0).height(360.0).show_ui(ui, |ui| {
                    for (n, g) in eq::PRESETS {
                        if ui.selectable_label(name == n, n).clicked() {
                            bands = g;
                            on = true;
                        }
                    }
                });
                if ui.button("reset").clicked() {
                    bands = [0.0; eq::BANDS];
                }
            });

            let width = ui.available_width().clamp(260.0, 560.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(width, 210.0), Sense::click_and_drag());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let plot = Rect::from_min_max(rect.min + vec2(46.0, 12.0), rect.max - vec2(22.0, 28.0));
            let step = plot.width() / (eq::BANDS - 1) as f32;
            let x = |i: usize| plot.left() + i as f32 * step;
            let y = |g: f32| plot.center().y - g / eq::RANGE * plot.height() / 2.0;
            let nearest = |px: f32| ((px - plot.left()) / step).round().clamp(0.0, (eq::BANDS - 1) as f32) as usize;

            // the band under the press stays the one being moved until the button is let go
            let held_id = ui.make_persistent_id("eq_held");
            if resp.is_pointer_button_down_on() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let held: Option<usize> = ui.data(|d| d.get_temp(held_id));
                    let i = held.unwrap_or_else(|| nearest(p.x));
                    ui.data_mut(|d| d.insert_temp(held_id, i));
                    let g = (plot.center().y - p.y) / (plot.height() / 2.0) * eq::RANGE;
                    bands[i] = ((g * 2.0).round() / 2.0).clamp(-eq::RANGE, eq::RANGE);
                    on = true;
                }
            } else {
                ui.data_mut(|d| d.remove::<usize>(held_id));
            }
            if resp.double_clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    bands[nearest(p.x)] = 0.0;
                }
            }

            let painter = ui.painter_at(rect);
            for (g, label) in [(eq::RANGE, "+12dB"), (0.0, "0dB"), (-eq::RANGE, "-12dB")] {
                painter.line_segment([pos2(plot.left(), y(g)), pos2(plot.right(), y(g))], egui::Stroke::new(1.0_f32, muted.gamma_multiply(0.3)));
                painter.text(pos2(rect.left(), y(g)), Align2::LEFT_CENTER, label, FontId::proportional(11.0), muted);
            }
            for (i, name) in ["60Hz", "150Hz", "400Hz", "1KHz", "2.4KHz", "15KHz"].iter().enumerate() {
                painter.line_segment([pos2(x(i), plot.top()), pos2(x(i), plot.bottom())], egui::Stroke::new(1.0_f32, muted.gamma_multiply(0.2)));
                painter.text(pos2(x(i), rect.bottom() - 10.0), Align2::CENTER_CENTER, *name, FontId::proportional(11.0), muted);
            }
            // the dots ease over to a new preset on a spring, and follow the mouse directly while dragged
            let spring_id = held_id.with("spring");
            let (mut shown, mut speed): ([f32; eq::BANDS], [f32; eq::BANDS]) =
                ui.data(|d| d.get_temp(spring_id)).unwrap_or((bands, [0.0; eq::BANDS]));
            let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
            let mut moving = false;
            for i in 0..eq::BANDS {
                const STIFF: f32 = 11.0;
                let away = bands[i] - shown[i];
                if resp.is_pointer_button_down_on() || (away.abs() < 0.02 && speed[i].abs() < 0.2) {
                    shown[i] = bands[i];
                    speed[i] = 0.0;
                } else {
                    speed[i] += (STIFF * STIFF * away - 2.0 * STIFF * speed[i]) * dt;
                    shown[i] += speed[i] * dt;
                    moving = true;
                }
            }
            ui.data_mut(|d| d.insert_temp(spring_id, (shown, speed)));
            if moving {
                ui.ctx().request_repaint();
            }
            let line = if on { accent } else { muted };
            let points: Vec<egui::Pos2> = (0..eq::BANDS).map(|i| pos2(x(i), y(shown[i]))).collect();
            // shade under the curve, fading towards the bottom
            let mut mesh = egui::Mesh::default();
            for p in &points {
                mesh.colored_vertex(*p, line.gamma_multiply(0.45));
                mesh.colored_vertex(pos2(p.x, plot.bottom()), Color32::TRANSPARENT);
            }
            for i in 0..eq::BANDS as u32 - 1 {
                mesh.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
                mesh.add_triangle(i * 2 + 1, i * 2 + 3, i * 2 + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
            painter.add(egui::Shape::line(points.clone(), egui::Stroke::new(2.0_f32, line)));
            for (i, p) in points.iter().enumerate() {
                let hot = resp.hover_pos().map(|m| nearest(m.x) == i).unwrap_or(false);
                painter.circle_filled(*p, if hot { 8.0 } else { 6.0 }, if on { text } else { muted });
                if hot {
                    painter.text(*p + vec2(0.0, -14.0), Align2::CENTER_CENTER, format!("{:+}", bands[i]), FontId::proportional(11.0), text);
                }
            }

            if on != self.settings.eq_on || bands != self.settings.eq_bands {
                self.settings.eq_on = on;
                self.settings.eq_bands = bands;
                self.settings_dirty = true;
                ui.ctx().request_repaint();
            }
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
            if ui.checkbox(&mut self.settings.share_playlists, "share my playlists").on_hover_text("connected devices can download whole playlists, with covers and lyrics").changed() {
                self.settings_dirty = true;
                self.share_lists();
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
            ui.label(RichText::new(super::count(self.remote.len(), "remote song")).small().color(muted));
            if let Some((done, all)) = crate::remote::cover_progress() {
                ui.label(RichText::new(format!("downloading album covers: {done} of {all}")).small().color(muted));
            }
            let mut get = None;
            if !self.remote_lists.is_empty() {
                ui.add_space(4.0);
                ui.label("their playlists");
                for (i, l) in self.remote_lists.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button("download").clicked() {
                            get = Some(i);
                        }
                        ui.label(format!("{}  ({})", l.name, super::count(l.songs.len(), "song")));
                    });
                }
            }
            if let Some(i) = get {
                self.download_playlist(i);
            }
        });
        ui.add_space(8.0);
    }

    fn settings_lastfm(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("last.fm").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("api account:").small().color(muted));
                ui.hyperlink_to(RichText::new("last.fm/api/account/create").small(), "https://www.last.fm/api/account/create");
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
                ui.label("line 1").on_hover_text("{title}, {artist} and {album} work here");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.discord_details).desired_width(240.0)).changed();
                ui.end_row();
                ui.label("line 2").on_hover_text("{title}, {artist} and {album} work here");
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
        });
        ui.add_space(8.0);
    }

    fn settings_profiles(&mut self, ui: &mut egui::Ui) {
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
            ui.checkbox(&mut self.ui.playlist_fade_full, "playlist color fades across the whole window top");
            ui.add_space(6.0);
            if ui.button(RichText::new("customize").strong()).clicked() {
                self.edit_mode = true;
                self.view = crate::app::View::Songs;
            }
        });
        ui.add_space(8.0);
    }

    fn settings_updates(&mut self, ui: &mut egui::Ui) {
        use crate::update::{self, newer, ORIGINAL, VERSION};
        let muted = c(self.ui.muted);
        let small = |t: String| RichText::new(t).small().color(muted);
        self.section("updates").show(ui, |ui| {
            let repo = self.update_repo();
            let original = |r: &str| r.eq_ignore_ascii_case(ORIGINAL);
            ui.label(format!("you have version {VERSION}"));
            let mut pick = None;
            ui.horizontal(|ui| {
                ui.label("get updates from");
                let shown = if original(&repo) { format!("{repo} (original)") } else { repo.clone() };
                egui::ComboBox::from_id_salt("update_repo").selected_text(shown).width(280.0).show_ui(ui, |ui| {
                    if ui.selectable_label(original(&repo), format!("{ORIGINAL} (original)")).clicked() {
                        pick = Some(ORIGINAL.to_string());
                    }
                    if self.update.forks.is_none() {
                        self.load_forks();
                    }
                    match &self.update.forks {
                        None => {
                            ui.label(small("looking for forks...".into()));
                        }
                        Some(Err(e)) => {
                            ui.label(small(format!("could not list the forks: {e}")));
                        }
                        Some(Ok(list)) => {
                            ui.label(small(if list.is_empty() { "nobody made a fork yet".into() } else { super::count(list.len(), "fork") }));
                            for f in list {
                                let info = if f.stars > 0 { format!("changed {}, {}", f.changed, super::count(f.stars as usize, "star")) } else { format!("changed {}", f.changed) };
                                if ui.selectable_label(f.repo == repo, &f.repo).on_hover_text(info).clicked() {
                                    pick = Some(f.repo.clone());
                                }
                            }
                        }
                    }
                    if ui.selectable_label(false, "another repository...").clicked() {
                        self.update.typing = Some(repo.clone());
                    }
                });
                if matches!(self.update.forks, Some(Err(_))) && ui.button("look again").clicked() {
                    self.update.forks = None;
                    self.load_forks();
                }
            });
            if let Some(typed) = &mut self.update.typing {
                let mut done = false;
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(typed).hint_text("owner/name or a github address").desired_width(280.0));
                    let good = update::clean_repo(typed);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.add_enabled(good.is_some(), egui::Button::new("use it")).clicked() || enter) && good.is_some() {
                        pick = good;
                    }
                    done = ui.button("cancel").clicked();
                });
                if done {
                    self.update.typing = None;
                }
            }
            if let Some(r) = pick {
                self.update.typing = None;
                self.set_update_repo(r);
            }
            let repo = self.update_repo();
            if !original(&repo) {
                ui.label(small("a fork is a version somebody else changed. it can do everything this app can, so only pick one you trust.".into()));
            }
            if ui.checkbox(&mut self.settings.update_check, "look for updates when the app starts").changed() {
                self.settings_dirty = true;
            }

            if let Some(v) = self.update.installed.clone() {
                ui.horizontal(|ui| {
                    ui.label(format!("{v} is installed"));
                    if ui.button(RichText::new("restart now").strong()).clicked() {
                        self.restart();
                    }
                });
                return;
            }
            let found = self.update.found.clone();
            if let Some(so_far) = self.update.download.clone() {
                let size = found.and_then(|r| r.ok()).and_then(|r| r.asset).map(|a| a.size).unwrap_or(1).max(1);
                let part = so_far.load(std::sync::atomic::Ordering::Relaxed) as f32 / size as f32;
                ui.add(egui::ProgressBar::new(part).desired_width(280.0).text(format!("{:.0}%", part * 100.0)));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            let mut install = false;
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.update.checking, egui::Button::new("check for updates")).clicked() {
                    self.check_update(false);
                }
                if self.update.checking {
                    ui.label(small("asking github...".into()));
                }
            });
            match &found {
                None => {}
                Some(Err(e)) => {
                    ui.label(e);
                }
                Some(Ok(r)) => {
                    let better = newer(&r.version, VERSION);
                    ui.label(if better {
                        RichText::new(format!("{} is out", r.version)).strong()
                    } else if newer(VERSION, &r.version) {
                        RichText::new(format!("the newest one there is {}, older than yours", r.version))
                    } else {
                        RichText::new(format!("{} is the newest one there: you are up to date", r.version))
                    });
                    if !r.notes.is_empty() {
                        egui::CollapsingHeader::new("what is new").id_salt("update_notes").show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| ui.label(small(r.notes.clone())));
                        });
                    }
                    ui.horizontal(|ui| {
                        if r.asset.is_some() {
                            let label = if better { RichText::new(format!("install {}", r.version)).strong() } else { RichText::new(format!("install {} anyway", r.version)) };
                            install = ui.button(label).on_hover_text(format!("replaces this copy with the one from {}", r.repo)).clicked();
                        } else {
                            ui.label(small("it has no download for this kind of computer".into()));
                        }
                        if ui.button("open its page").clicked() {
                            crate::sys::open_url(&r.page);
                        }
                    });
                    if r.asset.is_some() && update::exe().is_some_and(|e| update::built_here(&e)) {
                        ui.label(small("this copy was built from source. installing replaces it only until you build again; your code is not touched.".into()));
                    }
                }
            }
            if install {
                self.install_update();
            }
        });
        ui.add_space(8.0);
    }

    fn settings_help(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        self.section("shortcuts").closed().show(ui, |ui| {
            for line in [
                "space: play / pause",
                "ctrl + left / right: previous / next",
                "ctrl + up / down, or scroll over the volume slider: volume",
                "click, ctrl+click, shift+click: select songs. drag to a playlist or the queue",
                "double click a row: play from there",
                "right click a row: more actions",
                "click a synced lyric line: seek to it",
                "F11: fullscreen (esc leaves)",
                "esc: close the window on top, or cancel a panel drag",
                "media keys and playerctl work through mpris",
            ] {
                ui.label(RichText::new(line).color(muted));
            }
        });
    }
}
