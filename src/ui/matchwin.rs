use crate::app::{App, Msg};
use crate::config;
use crate::lastfm::{self, MatchEntry};
use eframe::egui;

impl App {
    pub fn draw_match_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.match_win.take() else { return };
        let has_key = true; // no key needed: lookups fall back to the last.fm website
        let mut open = true;
        let mut search = false;
        let mut save = false;
        let mut clear = false;

        egui::Window::new("match on last.fm")
            .open(&mut open)
            .collapsible(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(&w.path).small());
                ui.add_space(6.0);
                egui::Grid::new("match_grid").num_columns(2).show(ui, |ui| {
                    for (label, field) in [("artist", &mut w.artist), ("title", &mut w.title), ("album", &mut w.album)] {
                        ui.label(label);
                        let r = ui.text_edit_singleline(field);
                        // enter searches, like in other search boxes
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !w.searching {
                            search = true;
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(has_key && !w.searching, egui::Button::new("search last.fm"))
                        .clicked()
                    {
                        search = true;
                    }
                    if ui.button("save").clicked() {
                        save = true;
                    }
                    if ui.add_enabled(self.matches.contains_key(&w.path), egui::Button::new("clear override")).clicked() {
                        clear = true;
                    }
                });
                if !has_key {
                    ui.label("add a last.fm api key in settings to search");
                }
                if w.searching {
                    ui.label("searching...");
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    let mut pick = None;
                    for r in &w.results {
                        if ui
                            .selectable_label(false, format!("{} - {}", r.artist, r.title))
                            .clicked()
                        {
                            pick = Some(r.clone());
                        }
                    }
                    if let Some(r) = pick {
                        w.artist = r.artist;
                        w.title = r.title;
                    }
                });
            });

        if search {
            w.searching = true;
            let key = self.settings.lastfm_key.trim().to_string();
            let (a, t) = (w.artist.clone(), w.title.clone());
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let r = lastfm::search(&key, &a, &t);
                let _ = tx.send(Msg::Results(r));
                ctx.request_repaint();
            });
        }

        let mut keep = open;
        if save || clear {
            keep = false;
            if save {
                self.matches.insert(
                    w.path.clone(),
                    MatchEntry {
                        artist: w.artist.trim().to_string(),
                        title: w.title.trim().to_string(),
                        album: w.album.trim().to_string(),
                        manual: true,
                        cover_url: String::new(),
                    },
                );
            } else {
                self.matches.remove(&w.path);
            }
            config::save("matches.json", &self.matches);
            let is_current = self.queue.current.as_ref().map(|t| t.path == w.path).unwrap_or(false);
            self.cover_urls.remove(&w.path);
            if is_current {
                self.sync_media();
                self.sync_discord();
                self.refetch_lyrics();
                if let Some(t) = self.queue.current.clone() {
                    self.begin_track_refresh(t);
                }
            }
            self.say(if save { "last.fm match saved" } else { "override cleared" });
        }
        if keep {
            self.match_win = Some(w);
        }
    }
}
