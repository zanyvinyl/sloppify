use crate::app::{art_request, Act, App, ArtSrc, DragRows, Region, View};
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align, Align2, FontId, Layout, Rect, RichText, Sense};

/// A rounded rectangle whose colour runs from `left` on one side to `right` on the other.
pub(super) fn rounded_fade(painter: &egui::Painter, rect: Rect, rounding: f32, left: egui::Color32, right: egui::Color32) {
    let r = rounding.min(rect.height() / 2.0).min(rect.width() / 2.0).max(0.0);
    let at = |x: f32| {
        let t = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        egui::Color32::from_rgba_premultiplied(mix(left.r(), right.r()), mix(left.g(), right.g()), mix(left.b(), right.b()), mix(left.a(), right.a()))
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), at(rect.center().x));
    // the outline, clockwise from the top left corner, fanned out from the middle
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), 2),
        (pos2(rect.right() - r, rect.top() + r), 3),
        (pos2(rect.right() - r, rect.bottom() - r), 0),
        (pos2(rect.left() + r, rect.bottom() - r), 1),
    ];
    let steps = 6;
    for (centre, quarter) in corners {
        for k in 0..=steps {
            let a = (quarter as f32 + k as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
            let p = centre + vec2(a.cos(), a.sin()) * r;
            mesh.colored_vertex(p, at(p.x));
        }
    }
    let n = 4 * (steps + 1);
    for k in 0..n {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The same left-to-right fading highlight as a selected song row, eased in and out.
pub(super) fn fade_highlight(ui: &egui::Ui, rect: Rect, col: egui::Color32, id: egui::Id, selected: bool, hovered: bool) {
    let sel = ui.ctx().animate_bool_with_time(id.with("fade_sel"), selected, 0.18);
    let hov = ui.ctx().animate_bool_with_time(id.with("fade_hov"), hovered, 0.12);
    let a = (0.62 * sel + hov * if selected { 0.1 } else { 0.24 }).min(0.8);
    if a <= 0.01 {
        return;
    }
    let lc = egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (a * 255.0) as u8);
    let rounding = ui.visuals().widgets.inactive.rounding.nw.min(10.0);
    rounded_fade(ui.painter(), rect, rounding, lc, egui::Color32::TRANSPARENT);
}

/// Below this width the sidebar is only as wide as its covers.
const COMPACT_BELOW: f32 = 150.0;

impl App {
    pub fn draw_sidebar(&mut self, ctx: &egui::Context) {
        // "names only on hover" used to be a setting; it is now what a narrow sidebar does
        if self.ui.hide_playlist_names {
            self.ui.hide_playlist_names = false;
            self.ui.sidebar_width = 0.0;
            self.theme_dirty = true;
            self.panel_width_forced = true;
        }
        let compact = self.ui.sidebar_width < COMPACT_BELOW;
        // as narrow as the covers, or the longest of the (smaller) tab names
        let nav_font = |ctx: &egui::Context| {
            let f = egui::TextStyle::Button.resolve(&ctx.style());
            FontId::new(f.size * 0.82, f.family)
        };
        let small_font = nav_font(ctx);
        let longest = ["songs", "albums", "artists", "liked"]
            .iter()
            .map(|l| ctx.fonts(|f| f.layout_no_wrap(l.to_string(), small_font.clone(), egui::Color32::WHITE).size().x))
            .fold(0.0f32, f32::max);
        let margin = if compact { 8.0 } else { 12.0 };
        let compact_w = (self.ui.sidebar_cover + 8.0).max(longest + 8.0).ceil() + margin * 2.0;
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::same(margin));
        let side = if self.ui.sidebar_right {
            egui::SidePanel::right("sidebar")
        } else {
            egui::SidePanel::left("sidebar")
        };
        let w = if compact { compact_w } else { self.ui.sidebar_width };
        // never so wide that a narrow (vertical) window has no room left for the songs
        let widest = (ctx.screen_rect().width() * 0.4).clamp(compact_w, 520.0);
        let side = if self.panel_width_forced {
            side.exact_width(w.min(widest))
        } else {
            side.resizable(true).default_width(w).width_range(compact_w..=widest)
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
                    if self.scanning && !compact {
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
                    ("liked", View::Liked),
                ];
                for (label, view) in nav {
                    let sel = self.view == view
                        || (view == View::Albums && matches!(self.view, View::Album(_)))
                        || (view == View::Artists && matches!(self.view, View::Artist(_)));
                    let pad = ui.spacing().button_padding;
                    let font = if compact { small_font.clone() } else { egui::TextStyle::Button.resolve(ui.style()) };
                    let h = font.size + pad.y * 2.0 + 4.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                    fade_highlight(ui, rect, hl, resp.id, sel, resp.hovered());
                    let (at, align) = if compact {
                        (rect.center(), Align2::CENTER_CENTER)
                    } else {
                        (pos2(rect.left() + pad.x, rect.center().y), Align2::LEFT_CENTER)
                    };
                    ui.painter().text(
                        at,
                        align,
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
            if compact {
                ui.vertical_centered(|ui| {
                    if self.icon_button(ui, "plus", 24.0, muted).on_hover_text("new playlist").clicked() {
                        self.new_playlist = Some(String::new());
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("playlists").color(muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.icon_button(ui, "plus", 24.0, muted).on_hover_text("new playlist").clicked() {
                            self.new_playlist = Some(String::new());
                        }
                        if ui.small_button("import").on_hover_text(super::IMPORT_TIP).clicked() {
                            self.import_playlist_dialog();
                        }
                    });
                });
            }

            if let Some(mut name) = self.new_playlist.take() {
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("playlist name").desired_width(f32::INFINITY));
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

            let images: Vec<String> = self.playlists.lists.iter().map(|l| l.image.clone()).collect();
            let moving: Vec<_> = images.iter().map(|image| self.playlist_gif(image)).collect();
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
                    let inset = if compact { (rect.width() - cover) / 2.0 } else { 4.0 };
                    let img = Rect::from_min_size(rect.min + vec2(inset, (rect.height() - cover) / 2.0), vec2(cover, cover));
                    let key = format!("pl:{}", l.image);
                    let gif = moving.get(i).copied().flatten();
                    match (l.image.is_empty(), self.art.get(&key)) {
                        (false, _) if gif.is_some() => {
                            if let Some((id, sz)) = gif {
                                let uv = super::skin::cover_uv(img, sz[0] as f32, sz[1] as f32);
                                egui::Image::new((id, vec2(cover, cover))).uv(uv).rounding(4.0).paint_at(ui, img);
                            }
                        }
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
                    if !compact {
                        // long names are cut at the edge; tall rows also say how many songs there are
                        let x = rect.left() + cover + 12.0;
                        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                        let mut job = egui::text::LayoutJob::simple_singleline(l.name.clone(), FontId::proportional(font), name_col);
                        job.wrap.max_width = (rect.right() - x - 4.0).max(10.0);
                        job.wrap.max_rows = 1;
                        job.wrap.break_anywhere = true;
                        let name = ui.fonts(|f| f.layout_job(job));
                        let two = cover >= 36.0;
                        let small = FontId::proportional(font * 0.8);
                        let total = name.size().y + if two { font * 0.8 + 4.0 } else { 0.0 };
                        let top = rect.center().y - total / 2.0;
                        let below = top + name.size().y + 2.0;
                        p.galley(pos2(x, top), name, name_col);
                        if two {
                            p.text(pos2(x, below), Align2::LEFT_TOP, super::count(l.tracks.len(), "song"), small, muted);
                        }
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
                        if ui.button("export...").clicked() {
                            acts.push(Act::ExportPlaylist(Some(i)));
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
            if ctx.input(|i| i.pointer.any_down()) {
                if (nw - w).abs() > 1.0 {
                    self.ui.sidebar_width = nw;
                }
            } else if self.ui.sidebar_width < COMPACT_BELOW && (nw - compact_w).abs() > 1.0 {
                // let go while narrow: snap to the covers, or back out to a full sidebar
                self.ui.sidebar_width = if nw > (compact_w + COMPACT_BELOW) / 2.0 { COMPACT_BELOW } else { compact_w };
                self.force_panel_width = true;
                ctx.request_repaint();
            }
        }
        self.reg(Region::Sidebar, out.response.rect);
        for a in acts {
            self.apply(a);
        }
    }
}
