use crate::app::{fmt_time, App, Region, RightTab};
use crate::config::Repeat;
use crate::theme::c;
use eframe::egui::{self, vec2, Align, Layout, Rect, RichText, Sense, Vec2};
use egui_extras::{Size, StripBuilder};

/// Draws a cover as a disc whose picture can be turned (like a record).
fn paint_disc(painter: &egui::Painter, tex: egui::TextureId, center: egui::Pos2, r: f32, angle: f32) {
    let col = egui::Color32::WHITE;
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex { pos: center, uv: egui::pos2(0.5, 0.5), color: col });
    let n = 64;
    let (ss, cs) = angle.sin_cos();
    for k in 0..=n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let (vx, vy) = (a.cos() * 0.5, a.sin() * 0.5);
        let uv = egui::pos2(0.5 + vx * cs + vy * ss, 0.5 - vx * ss + vy * cs);
        mesh.vertices.push(egui::epaint::Vertex { pos: center + egui::vec2(a.cos() * r, a.sin() * r), uv, color: col });
    }
    for k in 0..n as u32 {
        mesh.indices.extend_from_slice(&[0, k + 1, k + 2]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

impl App {
    /// The waveform of the playing song, worked out in the background the first time.
    fn current_wave(&mut self) -> Option<std::sync::Arc<Vec<f32>>> {
        let path = self.player.as_ref()?.current_path()?;
        if let Some(w) = self.waves.get(&path) {
            return (!w.is_empty()).then(|| w.clone());
        }
        if self.waves.len() > 50 {
            self.waves.clear();
        }
        self.waves.insert(path.clone(), Default::default());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let w = std::sync::Arc::new(crate::engine::waveform(&path, 600));
            crate::app::run(&tx, &ctx, move |a| {
                a.waves.insert(path, w);
            });
        });
        None
    }

    pub fn draw_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::symmetric(14.0, 8.0));
        let out = egui::TopBottomPanel::bottom("player_bar")
            // never so short that the waveform would hang off the bottom
            .exact_height(if self.ui.knob.wave { self.ui.bar_height.max(44.0 + self.ui.knob.wave_height + 24.0) } else { self.ui.bar_height })
            .frame(frame)
            .show(ctx, |ui| {
                // The buttons on the right keep their room on a narrow (vertical) window;
                // the volume slider and then the song's name give way first.
                let total = ui.available_width();
                let slider = ((total - 800.0) / 4.0).clamp(36.0, 90.0);
                let right = (total * 0.30).max(300.0 + slider);
                let left = (total * 0.28).min(total - right - 270.0).max(130.0);
                StripBuilder::new(ui)
                    .size(Size::exact(left))
                    .size(Size::remainder())
                    .size(Size::exact(right))
                    .horizontal(|mut strip| {
                        strip.cell(|ui| self.bar_left(ui));
                        strip.cell(|ui| self.bar_center(ui));
                        strip.cell(|ui| self.bar_right(ui));
                    });
            });
        self.reg(Region::PlayerBar, out.response.rect);
    }

    fn bar_left(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let Some(t) = self.queue.current.clone() else {
            ui.add_space(8.0);
            ui.label(RichText::new("nothing playing").color(muted));
            return;
        };
        let liked = self.playlists.is_liked(&t.path);
        let mut open_info = false;
        let mut like = false;
        ui.horizontal_centered(|ui| {
            if self.ui.show_cover_in_bar {
                let s = self.ui.cover_size;
                // a spinning cover can be set for the whole profile or for single songs
                let song_spin = self.queue.current.as_ref().map(|t| self.flags.spin.contains(&t.path)).unwrap_or(false);
                let spin = if self.ui.bar_cover_spin != 0.0 { self.ui.bar_cover_spin } else if song_spin { 45.0 } else { 0.0 };
                let disc = self.ui.bar_cover_round || spin != 0.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(s), Sense::click());
                if spin != 0.0 && !self.paused {
                    self.bar_cover_angle += ui.input(|i| i.stable_dt).min(0.1) * spin.to_radians();
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
                }
                let tex = self.cover.as_ref().map(|t| t.id());
                if let Some(g) = self.player_glow("bar_cover") {
                    self.glow_rect(ui.painter(), rect, if disc { s / 2.0 } else { self.ui.rounding.min(10.0) }, &g);
                }
                match (tex, disc) {
                    (Some(id), true) => paint_disc(ui.painter(), id, rect.center(), s / 2.0, self.bar_cover_angle),
                    (Some(id), false) => {
                        egui::Image::new((id, Vec2::splat(s))).rounding(self.ui.rounding.min(10.0)).paint_at(ui, rect);
                    }
                    (None, true) => {
                        ui.painter().circle_filled(rect.center(), s / 2.0, c(self.ui.surface));
                    }
                    (None, false) => {
                        ui.painter().rect_filled(rect, 4.0, c(self.ui.surface));
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open_info = true;
                }
            }
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 40.0).max(40.0));
                ui.add_space(4.0);
                for (key, text, strong, small) in [("title", &t.title, true, false), ("artist", &t.artist, false, true)] {
                    let mut rt = RichText::new(text);
                    if strong {
                        rt = rt.strong();
                    }
                    if small {
                        rt = rt.small().color(muted);
                    }
                    if let Some(g) = self.player_glow(key) {
                        // draw the halo first, at the spot where the label is about to go
                        let font = if small {
                            egui::TextStyle::Small.resolve(ui.style())
                        } else {
                            egui::TextStyle::Body.resolve(ui.style())
                        };
                        let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::text::TextFormat::simple(font, egui::Color32::WHITE));
                        job.wrap.max_width = ui.available_width();
                        job.wrap.max_rows = 1;
                        job.wrap.break_anywhere = true;
                        job.wrap.overflow_character = Some('…');
                        let galley = ui.fonts(|f| f.layout_job(job));
                        let pos = ui.cursor().min;
                        self.glow_text(ui.painter(), &galley, pos, &g);
                    }
                    ui.add(egui::Label::new(rt).truncate());
                }
            });
            let heart = self.icon_button(ui, "like", 30.0, if liked { accent } else { muted });
            if heart.on_hover_text(if liked { "remove from liked" } else { "like" }).clicked() {
                like = true;
            }
        });
        if open_info {
            self.show_panel(RightTab::Info);
        }
        if like {
            self.playlists.toggle_like(&t.path);
            self.playlists_dirty = true;
            self.data_version += 1;
        }
    }

    pub(super) fn bar_center(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let text = c(self.ui.text);
        let bg = c(self.ui.background);
        ui.vertical(|ui| {
            let w = ui.available_width();
            ui.spacing_mut().item_spacing.y = 2.0;
            let knob = &self.ui.knob;
            let below = if knob.wave { knob.wave_height + 4.0 } else { (knob.thickness.max(knob.size * 2.0 + knob.outline * 2.0) + 10.0).max(18.0) };
            ui.add_space(((ui.available_height() - 44.0 - 2.0 - below) / 2.0).max(0.0));
            ui.allocate_ui_with_layout(Vec2::new(w, 44.0), Layout::left_to_right(Align::Center), |ui| {
                let gap = 12.0;
                ui.spacing_mut().item_spacing.x = gap;
                let total = 30.0 + 34.0 + 42.0 + 34.0 + 30.0 + gap * 4.0;
                ui.add_space(((w - total) / 2.0).max(0.0));
                let sh = self.queue.shuffle;
                if self.icon_button(ui, "shuffle", 30.0, if sh { accent } else { muted }).on_hover_text("shuffle").clicked() {
                    self.set_shuffle(!sh);
                }
                if self.icon_button(ui, "prev", 34.0, text).on_hover_text("previous").clicked() {
                    self.prev_track();
                }
                let glyph = if self.paused { "play" } else { "pause" };
                if self.icon_button_ex(ui, glyph, 42.0, bg, Some(text)).on_hover_text(glyph).clicked() {
                    self.toggle_pause();
                }
                if self.icon_button(ui, "next", 34.0, text).on_hover_text("next").clicked() {
                    self.next_track(true);
                }
                let (name, col) = match self.queue.repeat {
                    Repeat::Off => ("repeat", muted),
                    Repeat::All => ("repeat", accent),
                    Repeat::One => ("repeat_one", accent),
                };
                if self.icon_button(ui, name, 30.0, col).on_hover_text("repeat").clicked() {
                    self.cycle_repeat();
                }
            });
            let dur = self.duration();
            let pos = match self.seeking {
                Some(f) => f * dur,
                None => self.position().min(if dur > 0.0 { dur } else { f32::MAX }),
            };
            let knob = self.ui.knob.clone();
            let wave = if knob.wave { self.current_wave() } else { None };
            let row_h = if knob.wave { knob.wave_height + 4.0 } else { (knob.thickness.max(knob.size * 2.0 + knob.outline * 2.0) + 10.0).max(18.0) };
            ui.allocate_ui_with_layout(Vec2::new(w, row_h), Layout::left_to_right(Align::Center), |ui| {
                let side = vec2(40.0, row_h);
                ui.allocate_ui_with_layout(side, Layout::right_to_left(Align::Center), |ui| {
                    ui.set_min_size(side);
                    ui.label(RichText::new(fmt_time(pos)).small().color(muted));
                });
                let bar_w = (ui.available_width() - side.x - ui.spacing().item_spacing.x).max(50.0);
                let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(bar_w, row_h), Sense::click_and_drag());
                self.reg(Region::SeekBar, rect);
                let bar = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), knob.thickness));
                let hot = resp.hovered() || resp.dragged();
                let p = ui.painter();
                let r = knob.thickness * 0.5;
                let played = if hot { accent } else { text };
                if let Some(w) = wave.as_deref() {
                    paint_wave(p, rect, w, frac, played, c(self.ui.muted).gamma_multiply(0.45));
                } else {
                    p.rect_filled(bar, r, c(self.ui.surface));
                    let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac, knob.thickness));
                    p.rect_filled(fill, r, played);
                }
                // the waveform has no dot
                let show = if knob.wave { 2 } else { knob.show };
                let visible = match show {
                    1 => true,
                    2 => false,
                    _ => hot,
                };
                if visible {
                    let center = egui::pos2(bar.left() + bar.width() * frac, bar.center().y);
                    let col = knob.color.map(c).unwrap_or(text);
                    let s = knob.size;
                    let stroke = egui::Stroke::new(knob.outline, c(knob.outline_color));
                    match knob.shape {
                        1 => {
                            let rc = Rect::from_center_size(center, Vec2::splat(s * 2.0));
                            p.rect_filled(rc, 1.0, col);
                            if knob.outline > 0.0 {
                                p.rect_stroke(rc, 1.0, stroke);
                            }
                        }
                        2 => {
                            let pts = vec![
                                center + Vec2::new(0.0, -s * 1.3),
                                center + Vec2::new(s * 1.3, 0.0),
                                center + Vec2::new(0.0, s * 1.3),
                                center + Vec2::new(-s * 1.3, 0.0),
                            ];
                            p.add(egui::Shape::convex_polygon(pts, col, if knob.outline > 0.0 { stroke } else { egui::Stroke::NONE }));
                        }
                        3 => {
                            let rc = Rect::from_center_size(center, Vec2::new(s * 0.9, s * 2.6));
                            p.rect_filled(rc, s * 0.45, col);
                            if knob.outline > 0.0 {
                                p.rect_stroke(rc, s * 0.45, stroke);
                            }
                        }
                        _ => {
                            p.circle_filled(center, s, col);
                            if knob.outline > 0.0 {
                                p.circle_stroke(center, s, stroke);
                            }
                        }
                    }
                }
                let frac_at = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                if resp.dragged() {
                    if let Some(pp) = resp.interact_pointer_pos() {
                        self.seeking = Some(frac_at(pp.x));
                    }
                }
                if resp.drag_stopped() {
                    if let Some(f) = self.seeking.take() {
                        self.seek(f * dur);
                    }
                } else if resp.clicked() {
                    if let Some(pp) = resp.interact_pointer_pos() {
                        self.seek(frac_at(pp.x) * dur);
                    }
                }
                ui.allocate_ui_with_layout(side, Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_size(side);
                    ui.label(RichText::new(fmt_time(dur)).small().color(muted));
                });
            });
        });
    }

    fn bar_right(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // right to left: the first thing added ends up as the last thing on the right
            if self.icon_button(ui, "fullscreen", 28.0, muted).on_hover_text("fullscreen").clicked() {
                self.set_fs(true);
            }
            ui.add_space(6.0);
            // the same sum as in draw_bar
            ui.spacing_mut().slider_width = ((ui.ctx().screen_rect().width() - 828.0) / 4.0).clamp(36.0, 90.0);
            let mut vol = self.settings.volume;
            let slider = ui.add(egui::Slider::new(&mut vol, 0.0..=1.0).show_value(false));
            if slider.changed() {
                self.set_volume(vol);
            }
            let pct = ui.add_sized(
                [38.0, 18.0],
                egui::Label::new(RichText::new(format!("{}%", (self.settings.volume * 100.0).round() as i32)).small().color(muted)),
            );
            let silent = self.settings.volume <= 0.0;
            let icon = self.icon_button(ui, "volume", 26.0, muted).on_hover_text(if silent { "unmute" } else { "mute" });
            if icon.clicked() {
                if silent {
                    let back = if self.unmute_volume > 0.0 { self.unmute_volume } else { 0.5 };
                    self.set_volume(back);
                } else {
                    self.unmute_volume = self.settings.volume;
                    self.set_volume(0.0);
                }
            }
            let area = slider.rect.union(pct.rect).union(icon.rect);
            let over = ui.ctx().pointer_hover_pos().map(|p| area.contains(p)).unwrap_or(false);
            if over {
                let dy = ui.input(|i| i.raw_scroll_delta.y);
                if dy != 0.0 {
                    let v = self.settings.volume + dy * 0.001;
                    self.set_volume(v);
                }
            }
            ui.add_space(6.0);

            let dc = self.settings.activity_enabled;
            if self.icon_button(ui, "discord", 28.0, if dc { accent } else { muted }).on_hover_text("toggle activity").clicked() {
                self.set_activity(!dc);
            }
            let inf = self.panel_open(RightTab::Info);
            if self.icon_button(ui, "info", 28.0, if inf { accent } else { muted }).on_hover_text("song info").clicked() {
                self.toggle_right(RightTab::Info);
            }
            let lyr = self.panel_open(RightTab::Lyrics);
            if self.icon_button(ui, "lyrics", 28.0, if lyr { accent } else { muted }).on_hover_text("lyrics").clicked() {
                self.toggle_right(RightTab::Lyrics);
            }
            let q = self.panel_open(RightTab::Queue);
            if self.icon_button(ui, "queue", 28.0, if q { accent } else { muted }).on_hover_text("queue").clicked() {
                self.toggle_right(RightTab::Queue);
            }
        });
    }
}

/// Thin upright bars, as tall as the song is loud there; the played part is drawn in `played`.
fn paint_wave(p: &egui::Painter, rect: Rect, wave: &[f32], frac: f32, played: egui::Color32, rest: egui::Color32) {
    let step = 3.0;
    let n = (rect.width() / step).floor().max(1.0) as usize;
    let edge = rect.left() + rect.width() * frac;
    for i in 0..n {
        let a = i * wave.len() / n;
        let b = ((i + 1) * wave.len() / n).max(a + 1).min(wave.len());
        let loud = wave[a..b].iter().fold(0.0f32, |m, v| m.max(*v));
        let h = (loud * (rect.height() - 4.0)).max(2.0);
        let x = rect.left() + (rect.width() - (n as f32 * step - 1.0)) / 2.0 + i as f32 * step;
        let bar = Rect::from_min_size(egui::pos2(x, rect.center().y - h / 2.0), Vec2::new(2.0, h));
        p.rect_filled(bar, 1.0, if x < edge { played } else { rest });
    }
}
