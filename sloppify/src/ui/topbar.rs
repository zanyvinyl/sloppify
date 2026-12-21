use crate::app::{App, Region, View};
use crate::theme::c;
use eframe::egui::{self, Align, Layout, RichText, Sense, Vec2};

impl App {
    pub fn draw_topbar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::symmetric(12.0, 6.0));
        let accent = self.accent_c();
        let muted = c(self.ui.muted);
        let h = self.ui.topbar_height;
        let panel = egui::TopBottomPanel::top("topbar").frame(frame);
        let panel = if self.force_panel_width {
            panel.exact_height(h)
        } else {
            panel.resizable(true).default_height(h).height_range(34.0..=130.0)
        };
        let isz = self.ui.topbar_icon.min(h - 10.0).max(20.0);
        let out = panel.show(ctx, |ui| {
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
        });
        if !self.force_panel_width {
            let nh = out.response.rect.height();
            if (nh - h).abs() > 1.0 {
                self.ui.topbar_height = nh;
            }
        }
        self.reg(Region::TopBar, out.response.rect);
    }
}
