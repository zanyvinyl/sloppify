use super::thumb;
use crate::app::{Act, App, Region, View};
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align, Layout, Rect, RichText, Sense, Vec2};

impl App {
    pub fn draw_topbar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::symmetric(12.0, 6.0));
        let accent = self.accent_c();
        let muted = c(self.ui.muted);
        let h = self.ui.topbar_height;
        let panel = egui::TopBottomPanel::top("topbar").frame(frame);
        let panel = if self.panel_width_forced {
            panel.exact_height(h)
        } else {
            panel.resizable(true).default_height(h).height_range(34.0..=130.0)
        };
        let isz = self.ui.topbar_icon.min(h - 10.0).max(20.0);
        let mut search_rect = Rect::NOTHING;
        let out = panel.show(ctx, |ui| {
            let full = ui.max_rect();
            ui.horizontal_centered(|ui| {
                if let Some(l) = &self.logo {
                    ui.add(egui::Image::new((l.id(), Vec2::splat(isz * 0.8))));
                }
                let name = self.app_name();
                let home = ui.add(egui::Label::new(RichText::new(name).size(isz * 0.55).strong().color(accent)).sense(Sense::click()));
                if home.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("home").clicked() {
                    self.view = View::Home;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(isz), Sense::click());
                    self.reg(Region::Icon("profile".into()), rect);
                    let on = self.view == View::Profile;
                    match self.art.get("avatar") {
                        Some(tex) => {
                            egui::Image::new((tex.id(), Vec2::splat(isz - 4.0))).rounding(isz / 2.0).paint_at(ui, rect.shrink(2.0));
                        }
                        None => {
                            ui.painter().circle_filled(rect.center(), isz / 2.0 - 2.0, c(self.ui.surface));
                            match self.icon_tex("profile") {
                                Some((id, sz, _)) => {
                                    let fit = (isz * 0.5) / sz[0].max(sz[1]) as f32;
                                    let size = Vec2::new(sz[0] as f32 * fit, sz[1] as f32 * fit);
                                    egui::Image::new((id, size)).paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
                                }
                                None => crate::ui::icons::paint_icon(ui.painter(), "profile", rect.center(), isz * 0.24, muted),
                            }
                        }
                    }
                    if on || resp.hovered() {
                        ui.painter().circle_stroke(rect.center(), isz / 2.0 - 0.5, egui::Stroke::new(2.0_f32, if on { accent } else { muted }));
                    }
                    if resp.on_hover_text("your last.fm profile").clicked() {
                        self.view = View::Profile;
                        if self.prof.loaded_for != self.settings.lastfm_user {
                            self.fetch_profile();
                        }
                    }
                    let on = self.view == View::Settings;
                    if self.icon_button(ui, "settings", isz, if on { accent } else { muted }).on_hover_text("settings").clicked() {
                        self.view = View::Settings;
                    }
                    let on = self.view == View::Tools;
                    if self.icon_button(ui, "tools", isz, if on { accent } else { muted }).on_hover_text("tools").clicked() {
                        self.view = View::Tools;
                    }
                    if self.icon_button(ui, "edit", isz, if self.edit_mode { accent } else { muted }).on_hover_text("customize").clicked() {
                        self.edit_mode = !self.edit_mode;
                    }
                });
            });
            // search over every song, in the middle of the bar
            let w = (full.width() - 2.0 * (isz * 4.0 + 90.0)).clamp(160.0, 420.0);
            let r = Rect::from_center_size(full.center(), vec2(w, (ui.text_style_height(&egui::TextStyle::Body) + 8.0).min(full.height())));
            let edit = ui.put(
                r,
                egui::TextEdit::singleline(&mut self.global_search)
                    .hint_text("search all songs")
                    .margin(super::SEARCH_MARGIN),
            );
            super::search_icon(ui, edit.rect, muted);
            if edit.changed() || edit.gained_focus() {
                self.global_open = true;
            }
            search_rect = edit.rect;
        });
        if !self.panel_width_forced && !self.force_panel_width {
            let nh = out.response.rect.height();
            if (nh - h).abs() > 1.0 {
                self.ui.topbar_height = nh;
            }
        }
        self.reg(Region::TopBar, out.response.rect);
        self.search_results(ctx, search_rect);
    }

    /// The list under the top search box. Clicking a song (or pressing enter) plays it.
    fn search_results(&mut self, ctx: &egui::Context, anchor: Rect) {
        let q = self.global_search.trim().to_lowercase();
        if !self.global_open || q.is_empty() {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.global_open = false;
            return;
        }
        // every typed word has to be in the title, artist or album
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut hits: Vec<usize> = (0..self.library.len()).filter(|&i| crate::library::has_words(&self.library[i].hay, &words)).collect();
        // titles that start with what was typed come first
        hits.sort_by_cached_key(|&i| !self.library[i].title.to_lowercase().starts_with(&q));
        hits.truncate(40);
        let mut chosen: Option<usize> = None;
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !hits.is_empty() {
            chosen = Some(0);
        }
        let muted = c(self.ui.muted);
        let surface = c(self.ui.surface);
        let width = anchor.width().max(360.0);
        let area = egui::Area::new(egui::Id::new("global_search_results"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor.center().x - width / 2.0, anchor.bottom() + 6.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    if hits.is_empty() {
                        ui.label(RichText::new("no songs found").color(muted));
                    }
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        ui.style_mut().interaction.selectable_labels = false;
                        for (n, &i) in hits.iter().enumerate() {
                            let t = &self.library[i];
                            let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(row, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
                            }
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink2(vec2(6.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
                            thumb(&mut child, &self.art, &mut self.art_pending, &self.art_tx, t, 40.0, 4.0, surface, Sense::hover());
                            child.vertical(|ui| {
                                ui.add(egui::Label::new(RichText::new(&t.title)).truncate());
                                ui.add(egui::Label::new(RichText::new(&t.artist).small().color(muted)).truncate());
                            });
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(n);
                            }
                        }
                    });
                });
            });
        if let Some(n) = chosen {
            self.global_open = false;
            self.apply(Act::PlayList(hits, n));
            return;
        }
        // a click anywhere else closes the list
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map_or(false, |p| !anchor.contains(p) && !area.response.rect.contains(p)));
        if outside {
            self.global_open = false;
        }
    }
}
