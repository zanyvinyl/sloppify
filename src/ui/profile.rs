use crate::app::{now_unix, App};
use crate::theme::c;
use eframe::egui::{self, Align, Layout, RichText, Vec2};

fn ymd(ts: i64) -> String {
    let z = ts.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

fn ago(ts: i64) -> String {
    let d = (now_unix() - ts).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", d / 60),
        3600..=86399 => format!("{}h ago", d / 3600),
        _ => format!("{}d ago", d / 86400),
    }
}

impl App {
    pub fn profile_view(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        ui.label(RichText::new("profile").heading().strong());
        ui.add_space(8.0);
        if self.settings.lastfm_user.is_empty() {
            ui.label(RichText::new("connect last.fm in settings to see your listening history and stats here").color(muted));
            if ui.button("open settings").clicked() {
                self.view = crate::app::View::Settings;
            }
            return;
        }
        let mut refresh = false;
        let mut more = false;
        let mut open_url = None;
        ui.horizontal(|ui| {
            match self.art.get("avatar") {
                Some(tex) => {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(84.0))).rounding(42.0));
                }
                None => {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(84.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 42.0, c(self.ui.surface));
                }
            }
            ui.vertical(|ui| {
                let name = self.prof.info.as_ref().map(|i| i.name.clone()).unwrap_or_else(|| self.settings.lastfm_user.clone());
                ui.label(RichText::new(name).heading().strong());
                if let Some(i) = &self.prof.info {
                    if !i.realname.is_empty() {
                        ui.label(RichText::new(&i.realname).color(muted));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} scrobbles{}{}",
                            i.playcount,
                            if i.registered > 0 { format!(" · member since {}", ymd(i.registered)) } else { String::new() },
                            if i.country.is_empty() { String::new() } else { format!(" · {}", i.country) }
                        ))
                        .color(muted),
                    );
                    if !i.url.is_empty() && ui.small_button("open on last.fm").clicked() {
                        open_url = Some(i.url.clone());
                    }
                }
                if !self.prof.error.is_empty() {
                    ui.label(RichText::new(&self.prof.error).color(egui::Color32::LIGHT_RED));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!self.prof.loading, egui::Button::new("refresh")).clicked() {
                    refresh = true;
                }
                if self.prof.loading {
                    ui.spinner();
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for (i, l) in ["recent", "top artists", "top tracks", "top albums"].iter().enumerate() {
                if ui.selectable_label(self.prof_tab == i as u8, *l).clicked() {
                    self.prof_tab = i as u8;
                }
            }
            if self.prof_tab > 0 && !self.prof.public {
                ui.separator();
                let before = self.prof_period.clone();
                egui::ComboBox::from_id_salt("period")
                    .selected_text(&self.prof_period)
                    .show_ui(ui, |ui| {
                        for p in ["overall", "12month", "6month", "3month", "1month", "7day"] {
                            ui.selectable_value(&mut self.prof_period, p.to_string(), p);
                        }
                    });
                if before != self.prof_period {
                    refresh = true;
                }
            }
        });
        ui.separator();
        let note = match self.prof_tab {
            0 if self.prof.recent_here => "last.fm did not send your latest songs, so these are the ones played in this app",
            1.. if self.prof.public => "from your public last.fm page: the favourites of all time, without play counts",
            _ => "",
        };
        if !note.is_empty() && !self.prof.loading {
            ui.label(RichText::new(note).small().color(muted));
        }

        match self.prof_tab {
            0 => {
                let total = self.prof.recent.len();
                egui::ScrollArea::vertical().show_rows(ui, 40.0, total + 1, |ui, range| {
                    for i in range {
                        if i == total {
                            if self.prof.recent_page < self.prof.recent_pages
                                && ui.add_enabled(!self.prof.loading, egui::Button::new("load more history")).clicked()
                            {
                                more = true;
                            }
                            continue;
                        }
                        let r = &self.prof.recent[i];
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&r.title).strong().color(if r.now { accent } else { c(self.ui.text) }));
                                ui.label(RichText::new(format!("{} · {}", r.artist, r.album)).small().color(muted));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(if r.now { "now playing".to_string() } else { ago(r.ts) }).small().color(muted));
                            });
                        });
                    }
                });
            }
            tab => {
                let list = match tab {
                    1 => &self.prof.top_artists,
                    2 => &self.prof.top_tracks,
                    _ => &self.prof.top_albums,
                };
                let max = list.iter().map(|t| t.plays).max().unwrap_or(1).max(1) as f32;
                egui::ScrollArea::vertical().show_rows(ui, 40.0, list.len(), |ui, range| {
                    for i in range {
                        let t = &list[i];
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}", i + 1)).color(muted));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&t.name).strong());
                                if !t.sub.is_empty() {
                                    ui.label(RichText::new(&t.sub).small().color(muted));
                                }
                            });
                            // (0: not known)
                            if t.plays == 0 {
                                return;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} plays", t.plays)).small().color(muted));
                                ui.add(egui::ProgressBar::new(t.plays as f32 / max).desired_width(120.0).fill(accent));
                            });
                        });
                    }
                });
            }
        }
        if let Some(u) = open_url {
            crate::sys::open_url(&u);
        }
        if refresh {
            self.fetch_profile();
        }
        if more {
            self.fetch_more_recent();
        }
    }
}
