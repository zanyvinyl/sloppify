use crate::app::{art_request, Act, App, ArtSrc, DragRows, Region, View};
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align, Align2, FontId, Layout, Rect, RichText, Sense};

/// The same left-to-right fading highlight as a selected song row, eased in and out.
pub(super) fn fade_highlight(ui: &egui::Ui, rect: Rect, col: egui::Color32, id: egui::Id, selected: bool, hovered: bool) {
    let sel = ui.ctx().animate_bool_with_time(id.with("fade_sel"), selected, 0.18);
    let hov = ui.ctx().animate_bool_with_time(id.with("fade_hov"), hovered, 0.12);
    let a = (0.62 * sel + hov * if selected { 0.1 } else { 0.24 }).min(0.8);
    if a <= 0.01 {
        return;
    }
    let lc = egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (a * 255.0) as u8);
    let rc = egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), lc);
    mesh.colored_vertex(rect.right_top(), rc);
    mesh.colored_vertex(rect.right_bottom(), rc);
    mesh.colored_vertex(rect.left_bottom(), lc);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

impl App {
    pub fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::same(12.0));
        let side = if self.ui.sidebar_right {
            egui::SidePanel::right("sidebar")
        } else {
            egui::SidePanel::left("sidebar")
        };
        let w = self.ui.sidebar_width;
        let side = if self.panel_width_forced {
            side.exact_width(w)
        } else {
            side.resizable(true).default_width(w).width_range(140.0..=520.0)
        };
        let accent = self.accent_c();
        let muted = c(self.ui.muted);
        let text = c(self.ui.text);
        let surface = c(self.ui.surface);
        let rounding = self.ui.rounding;
        let font = self.ui.font_size;
        let cover = self.ui.sidebar_cover;
        let mut acts: Vec<Act> = Vec::new();

        let out = side.frame(frame).show(ctx, |ui| {
            egui::TopBottomPanel::bottom("sidebar_bottom")
                .frame(egui::Frame::none())
                .show_inside(ui, |ui| {
                    ui.add_space(6.0);
                    if self.scanning {
                        ui.label(RichText::new(format!("scanning... {}", super::count(self.scan_count, "song"))).small().color(muted));
                    }
                });

            ui.add_space(4.0);
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                // colour behind the selected tab: one of the theme colours or the album cover
                let nav_col = match self.ui.nav_highlight.as_str() {
                    "accent" => Some(c(self.ui.accent)),
                    "surface" => Some(c(self.ui.surface)),
                    "text" => Some(c(self.ui.text).gamma_multiply(0.35)),
                    "muted" => Some(c(self.ui.muted).gamma_multiply(0.5)),
                    "cover" => Some(self.cover_color.map(c).unwrap_or(c(self.ui.accent))),
                    _ => None,
                };
                let hl = nav_col.unwrap_or(ui.visuals().selection.bg_fill);
                let (text_c, accent_c) = (c(self.ui.text), self.accent_c());
                let nav = [
                    ("songs", View::Songs),
                    ("albums", View::Albums),
                    ("artists", View::Artists),
                    ("liked songs", View::Liked),
                ];
                for (label, view) in nav {
                    let sel = self.view == view
                        || (view == View::Albums && matches!(self.view, View::Album(_)))
                        || (view == View::Artists && matches!(self.view, View::Artist(_)));
                    let pad = ui.spacing().button_padding;
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let h = font.size + pad.y * 2.0 + 4.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                    fade_highlight(ui, rect, hl, resp.id, sel, resp.hovered());
                    ui.painter().text(
                        pos2(rect.left() + pad.x, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        font,
                        if sel { accent_c } else { text_c },
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        acts.push(Act::Goto(view));
                    }
                }
            });

            if !self.ui.show_playlists_in_sidebar {
                return;
            }
            ui.add_space(10.0);
            self.mark_divider(ui); // the line between the library list and the playlists
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("playlists").color(muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.icon_button(ui, "plus", 24.0, muted).on_hover_text("new playlist").clicked() {
                        self.new_playlist = Some(String::new());
                    }
                });
            });

            if let Some(mut name) = self.new_playlist.take() {
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("playlist name"));
                if esc {
                } else if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.create_playlist(&name);
                    }
                } else {
                    r.request_focus();
                    self.new_playlist = Some(name);
                }
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, l) in self.playlists.lists.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (cover + 8.0).max(32.0)), Sense::click());
                    let sel = self.view == View::Playlist(i);
                    let dropping = resp.dnd_hover_payload::<DragRows>().is_some();
                    let own = (self.ui.dynamic_color && !l.image.is_empty())
                        .then(|| self.art_color.get(&format!("pl:{}", l.image)))
                        .flatten()
                        .map(|col| c(crate::gfx::vibrant(*col)));
                    fade_highlight(ui, rect, own.unwrap_or(ui.visuals().selection.bg_fill), resp.id, sel, resp.hovered() || dropping);
                    let img = Rect::from_min_size(rect.min + vec2(4.0, (rect.height() - cover) / 2.0), vec2(cover, cover));
                    let key = format!("pl:{}", l.image);
                    match (l.image.is_empty(), self.art.get(&key)) {
                        (false, Some(tex)) => {
                            egui::Image::new((tex.id(), vec2(cover, cover))).rounding(4.0).paint_at(ui, img);
                        }
                        (false, None) => {
                            art_request(&mut self.art_pending, &self.art_tx, &key, ArtSrc::Image(l.image.clone()));
                            ui.painter().rect_filled(img, 4.0, surface);
                        }
                        _ => {
                            ui.painter().rect_filled(img, 4.0, surface);
                            let ch = l.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                            ui.painter().text(img.center(), Align2::CENTER_CENTER, ch, FontId::proportional(13.0), muted);
                        }
                    }
                    let name_col = if sel { own.unwrap_or(accent) } else { text };
                    if !self.ui.hide_playlist_names {
                        ui.painter().text(
                            pos2(rect.left() + cover + 12.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &l.name,
                            FontId::proportional(font),
                            name_col,
                        );
                    } else if resp.hovered() {
                        egui::Area::new(egui::Id::new("playlist_name_tip"))
                            .order(egui::Order::Tooltip)
                            .interactable(false)
                            .pivot(if self.ui.sidebar_right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER })
                            .fixed_pos(if self.ui.sidebar_right {
                                pos2(img.left() - 10.0, img.center().y)
                            } else {
                                pos2(img.right() + 10.0, img.center().y)
                            })
                            .show(ui.ctx(), |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    ui.add(egui::Label::new(RichText::new(&l.name)).extend());
                                });
                            });
                    }
                    if dropping {
                        ui.painter().rect_stroke(rect, rounding, egui::Stroke::new(2.0_f32, accent));
                    }
                    // (egui drops a payload of another type when asked for it, so check the type first)
                    if resp.dnd_hover_payload::<DragRows>().is_some() {
                        if let Some(payload) = resp.dnd_release_payload::<DragRows>() {
                            acts.push(Act::AddToPlaylist(i, payload.0.clone()));
                        }
                    }
                    if resp.clicked() {
                        acts.push(Act::Goto(View::Playlist(i)));
                    }
                    let has_image = !l.image.is_empty();
                    resp.context_menu(|ui| {
                        if ui.button("rename").clicked() {
                            acts.push(Act::RenamePlaylist(i));
                            ui.close_menu();
                        }
                        if ui.button("set image...").clicked() {
                            acts.push(Act::PlaylistImage(i));
                            ui.close_menu();
                        }
                        if has_image && ui.button("remove image").clicked() {
                            acts.push(Act::ClearPlaylistImage(i));
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("delete playlist").clicked() {
                            acts.push(Act::DeletePlaylist(i));
                            ui.close_menu();
                        }
                    });
                    self.playlist_rects.push((i, rect));
                }
            });
        });
        if !self.panel_width_forced && !self.force_panel_width {
            let nw = out.response.rect.width();
            if (nw - w).abs() > 1.0 {
                self.ui.sidebar_width = nw;
            }
        }
        self.reg(Region::Sidebar, out.response.rect);
        for a in acts {
            self.apply(a);
        }
    }
}
