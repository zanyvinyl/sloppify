use super::thumb;
use crate::app::{art_request, fmt_time, Act, App, ArtSrc, DragRows, Region, Sort, View};
use crate::theme::c;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Vec2};
use egui_extras::{Column, TableBuilder};

fn tint(name: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    egui::ecolor::Hsva::new((h % 360) as f32 / 360.0, 0.4, 0.5, 1.0).into()
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut o: String = s.chars().take(n.saturating_sub(1)).collect();
        o.push('…');
        o
    }
}

/// A soft wash of colour from the top of `r`, fading out downwards.
fn wash(painter: &egui::Painter, r: Rect, depth: f32, col: Color32) {
    let top = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 55);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(egui::pos2(r.right(), r.top() + depth), Color32::TRANSPARENT);
    mesh.colored_vertex(egui::pos2(r.left(), r.top() + depth), Color32::TRANSPARENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

impl App {
    /// The colour of the open playlist's picture across the top of the window.
    /// Called before the panels are drawn, so everything lies on top of it.
    pub fn draw_playlist_wash(&mut self, ctx: &egui::Context) {
        let View::Playlist(i) = self.view else { return };
        if !self.ui.playlist_fade_full || !self.ui.dynamic_color {
            return;
        }
        let col = self
            .playlists
            .lists
            .get(i)
            .filter(|l| !l.image.is_empty())
            .and_then(|l| self.art_color.get(&format!("pl:{}", l.image)));
        if let Some(col) = col {
            let col = c(crate::gfx::vibrant(*col));
            let depth = self.ui.topbar_height + 260.0;
            wash(&ctx.layer_painter(egui::LayerId::background()), ctx.screen_rect(), depth, col);
        }
    }

    pub fn draw_center(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.background))
            .inner_margin(egui::Margin::same(18.0));
        // fade the new page in when the tab changes
        let now = ctx.input(|i| i.time);
        if self.view != self.last_view {
            self.last_view = self.view.clone();
            self.view_t0 = now;
        }
        let alpha = if self.ui.view_fade {
            let t = ((now - self.view_t0) / (self.ui.view_fade_ms as f64 / 1000.0).max(0.02)).clamp(0.0, 1.0) as f32;
            if t < 1.0 {
                ctx.request_repaint();
            }
            t * t * (3.0 - 2.0 * t)
        } else {
            1.0
        };
        let out = egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if alpha < 1.0 {
                ui.set_opacity(alpha);
            }
            match self.view.clone() {
                View::Settings => self.settings_view(ui),
                View::Profile => self.profile_view(ui),
                View::Tools => self.tools_view(ui),
                View::Home => self.home_view(ui),
                View::Albums => self.albums_view(ui),
                View::Artists => self.artists_view(ui),
                _ => self.tracks_view(ui),
            }
        });
        self.reg(Region::Main, out.response.rect);
    }

    fn search_box(&mut self, ui: &mut egui::Ui, with_sort: bool) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if with_sort {
                egui::ComboBox::from_id_salt("sort")
                    .selected_text(self.sort.label())
                    .show_ui(ui, |ui| {
                        for s in Sort::ALL {
                            ui.selectable_value(&mut self.sort, s, s.label());
                        }
                    });
                ui.label(RichText::new("sort").color(c(self.ui.muted)));
            }
            let field = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("search").desired_width(200.0).margin(super::SEARCH_MARGIN));
            super::search_icon(ui, field.rect, c(self.ui.muted));
        });
    }

    fn tracks_view(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let surface = c(self.ui.surface);
        let (title, subtitle) = match &self.view {
            View::Songs => ("songs".to_string(), String::new()),
            View::Liked => ("liked".to_string(), String::new()),
            View::Playlist(i) => (
                self.playlists.lists.get(*i).map(|l| l.name.clone()).unwrap_or_default(),
                "playlist".to_string(),
            ),
            View::Album(k) => {
                let a = self.album_at.get(k).and_then(|&i| self.albums.get(i));
                (a.map(|a| a.name.clone()).unwrap_or_default(), a.map(|a| a.artist.clone()).unwrap_or_default())
            }
            View::Artist(n) => (n.clone(), "artist".to_string()),
            _ => (String::new(), String::new()),
        };
        let mut acts: Vec<Act> = Vec::new();
        let pl_idx = if let View::Playlist(i) = self.view { Some(i) } else { None };

        // a playlist with a picture takes its colour, like songs take their cover's
        let pl_col = pl_idx
            .filter(|_| self.ui.dynamic_color)
            .and_then(|i| self.playlists.lists.get(i))
            .filter(|l| !l.image.is_empty())
            .and_then(|l| self.art_color.get(&format!("pl:{}", l.image)))
            .map(|col| c(crate::gfx::vibrant(*col)));
        let accent = pl_col.unwrap_or(accent);
        // across the whole window it is painted earlier, behind the panels (see draw_playlist_wash)
        if let Some(col) = pl_col.filter(|_| !self.ui.playlist_fade_full) {
            wash(ui.painter(), ui.max_rect().expand(18.0), 190.0, col);
        }

        // where the search box has no room beside the title, it goes underneath
        let wide = ui.available_width() >= 640.0;
        ui.horizontal(|ui| {
            if let Some(i) = pl_idx {
                let image = self.playlists.lists.get(i).map(|l| l.image.clone()).unwrap_or_default();
                let key = format!("pl:{image}");
                let size = Vec2::splat(88.0);
                let moving = self.playlist_gif(&image);
                match (image.is_empty(), self.art.get(&key)) {
                    (false, _) if moving.is_some() => {
                        if let Some((id, sz)) = moving {
                            let uv = super::skin::cover_uv(Rect::from_min_size(egui::Pos2::ZERO, size), sz[0] as f32, sz[1] as f32);
                            ui.add(egui::Image::new((id, size)).uv(uv).rounding(self.ui.rounding));
                        }
                    }
                    (false, Some(tex)) => {
                        ui.add(egui::Image::new((tex.id(), size)).rounding(self.ui.rounding));
                    }
                    (false, None) => {
                        art_request(&mut self.art_pending, &self.art_tx, &key, ArtSrc::Image(image.clone()));
                        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                        ui.painter().rect_filled(r, self.ui.rounding, surface);
                    }
                    _ => {
                        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                        ui.painter().rect_filled(r, self.ui.rounding, tint(&title));
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            title.chars().next().unwrap_or('?').to_uppercase().to_string(),
                            FontId::proportional(40.0),
                            Color32::from_white_alpha(190),
                        );
                    }
                }
            }
            ui.vertical(|ui| {
                let editing = pl_idx.is_some() && self.rename_playlist.as_ref().map(|r| r.0) == pl_idx;
                if editing {
                    if let Some((i, mut name)) = self.rename_playlist.take() {
                        let r = ui.add(egui::TextEdit::singleline(&mut name).font(egui::TextStyle::Heading).desired_width(320.0));
                        if r.lost_focus() {
                            let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if !cancelled && !name.trim().is_empty() {
                                if let Some(l) = self.playlists.lists.get_mut(i) {
                                    l.name = name.trim().to_string();
                                    self.playlists_dirty = true;
                                }
                            }
                        } else {
                            r.request_focus();
                            self.rename_playlist = Some((i, name));
                        }
                    }
                } else if let Some(i) = pl_idx {
                    // click the name to rename the playlist
                    let r = ui.add(egui::Label::new(RichText::new(&title).heading().strong()).selectable(false).sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::Text).on_hover_text("click to rename").clicked() {
                        self.rename_playlist = Some((i, title.clone()));
                    }
                } else {
                    ui.label(RichText::new(&title).heading().strong());
                }
                ui.label(
                    RichText::new(format!(
                        "{}{}{}",
                        subtitle,
                        if subtitle.is_empty() { "" } else { " · " },
                        super::count(self.visible.len(), "song")
                    ))
                    .color(muted),
                );
                if let Some(i) = pl_idx {
                    ui.horizontal(|ui| {
                        if ui.small_button("set image...").clicked() {
                            self.pick_playlist_image(i);
                        }
                        if self.playlists.lists.get(i).map(|l| !l.image.is_empty()).unwrap_or(false) && ui.small_button("remove image").clicked() {
                            if let Some(l) = self.playlists.lists.get_mut(i) {
                                l.image.clear();
                                self.playlists_dirty = true;
                            }
                        }
                        if ui.small_button("export...").on_hover_text("save as .m3u8 for other players").clicked() {
                            acts.push(Act::ExportPlaylist(Some(i)));
                        }
                    });
                } else if self.view == View::Liked && !self.playlists.liked.is_empty() && ui.small_button("export...").clicked() {
                    acts.push(Act::ExportPlaylist(None));
                }
            });
            if wide {
                self.search_box(ui, true);
            }
        });
        if !wide {
            ui.horizontal(|ui| self.search_box(ui, true));
        }
        ui.add_space(8.0);

        let all: Vec<usize> = self.visible.clone();
        ui.horizontal(|ui| {
            // the same play button and shuffle icon as the player bar (shape, picture, custom icons)
            let enabled = !all.is_empty();
            let glyph_col = c(self.ui.background);
            let play = ui
                .add_enabled_ui(enabled, |ui| self.icon_button_ex(ui, "play", 44.0, glyph_col, Some(accent)))
                .inner;
            if play.clicked() && enabled {
                acts.push(Act::PlayList(all.clone(), 0));
            }
            let soft = accent.gamma_multiply(0.22);
            let shuffle = ui
                .add_enabled_ui(enabled, |ui| self.icon_button_ex(ui, "shuffle", 44.0, accent, Some(soft)))
                .inner;
            if shuffle.on_hover_text("shuffle").clicked() && enabled {
                acts.push(Act::ShufflePlay(all.clone()));
            }

            if !self.selected.is_empty() {
                ui.label(RichText::new(format!("{} selected", self.selected.len())).color(muted));
                if ui.add(egui::Button::new("clear").min_size(Vec2::new(0.0, 32.0))).clicked() {
                    self.selected.clear();
                }
            }
            if let Some(i) = pl_idx {
                // delete sits alone at the far end, away from the play buttons
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.icon_button(ui, "trash", 32.0, muted).on_hover_text("delete playlist").clicked() {
                        acts.push(Act::DeletePlaylist(i));
                    }
                });
            }
        });
        ui.add_space(8.0);

        if self.library.is_empty() {
            ui.add_space(30.0);
            ui.label(RichText::new("no music found yet").heading());
            ui.label(RichText::new("add a music folder in settings, or drop song files onto this window").color(muted));
            if ui.button("open settings").clicked() {
                acts.push(Act::Goto(View::Settings));
            }
        } else if all.is_empty() {
            let none = if self.search.trim().is_empty() { "nothing here yet" } else { "no songs match the search" };
            ui.label(RichText::new(none).color(muted));
        } else {
            self.track_table(ui, &mut acts, pl_idx);
        }
        for a in acts {
            self.apply(a);
        }
    }

    fn track_table(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, in_playlist: Option<usize>) {
        let row_h = self.ui.row_height;
        // a narrow window drops the artist and album columns rather than squashing the titles
        let room = ui.available_width();
        let two_line = row_h >= 40.0 || (room < 460.0 && row_h >= 34.0);
        let show_num = self.ui.show_track_numbers;
        let show_album = self.ui.show_album_column && room >= 620.0;
        let show_dur = self.ui.show_duration_column;
        let show_cover = self.ui.show_row_covers;
        let accent = self.accent_c();
        let muted = c(self.ui.muted);
        let text = c(self.ui.text);
        let surface = c(self.ui.surface);
        let rounding = self.ui.rounding;
        let remote_prefix = crate::remote::cache_dir().to_string_lossy().to_string();
        let thumb_size = if self.ui.row_cover > 0.0 { self.ui.row_cover } else { (row_h - 8.0).clamp(18.0, 44.0) };
        let row_h = row_h.max(thumb_size + 8.0);
        let like_tex = self.icon_tex("like");
        let n = self.visible.len();
        let current = self.queue.current.as_ref().map(|t| t.path.clone());
        let mods = ui.input(|i| i.modifiers);
        let lib = &self.library;
        let visible = &self.visible;
        let playlists = &self.playlists;
        let selected = &self.selected;
        let queue = &self.queue;
        let art = &self.art;
        let pending = &mut self.art_pending;
        let art_tx = &self.art_tx;
        let liked_icon_size = 26.0;
        let (flags, groups_ref) = (&self.flags, &self.queue.groups);
        let (dyn_on, art_color, cover_color) = (self.ui.dynamic_color, &self.art_color, self.cover_color);
        // every song is highlighted in the colour of its own cover
        let row_color = |t: &crate::library::Track, cur: bool| -> Color32 {
            if dyn_on {
                if let Some(col) = art_color.get(&t.art_key()) {
                    return c(*col);
                }
                if cur {
                    if let Some(col) = cover_color {
                        return c(col);
                    }
                }
            }
            accent
        };
        let by_path = &self.by_path;
        // (the same for every selected row)
        let marked: Vec<usize> = if selected.is_empty() { Vec::new() } else { visible.iter().copied().filter(|i| selected.contains(i)).collect() };
        let table_outer = ui.available_rect_before_wrap();
        let clip_rect = Rect::from_min_max(
            egui::pos2(table_outer.left(), table_outer.top() + 28.0),
            table_outer.right_bottom(),
        );

        let mut tb = TableBuilder::new(ui)
            .sense(Sense::click_and_drag())
            .cell_layout(Layout::left_to_right(Align::Center))
            .resizable(false);
        // narrow gutter on the left: the group marker lives here so it never
        // overlaps the track number
        tb = tb.column(Column::exact(10.0));
        if show_num {
            tb = tb.column(Column::exact(40.0));
        }
        tb = tb.column(Column::remainder().at_least(160.0).clip(true));
        if !two_line {
            tb = tb.column(Column::initial(180.0).at_least(60.0).clip(true));
        }
        if show_album {
            tb = tb.column(Column::initial(200.0).at_least(60.0).clip(true));
        }
        tb = tb.column(Column::exact(liked_icon_size + 6.0));
        if show_dur {
            tb = tb.column(Column::exact(56.0));
        }

        tb.header(24.0, |mut h| {
            h.col(|_| {});
            if show_num {
                h.col(|ui| {
                    ui.label(RichText::new("#").color(muted));
                });
            }
            h.col(|ui| {
                ui.label(RichText::new("title").color(muted));
            });
            if !two_line {
                h.col(|ui| {
                    ui.label(RichText::new("artist").color(muted));
                });
            }
            if show_album {
                h.col(|ui| {
                    ui.label(RichText::new("album").color(muted));
                });
            }
            h.col(|_| {});
            if show_dur {
                h.col(|ui| {
                    ui.label(RichText::new("time").color(muted));
                });
            }
        })
        .body(|body| {
            body.rows(row_h, n, |mut row| {
                let vi = row.index();
                let li = visible[vi];
                let t = &lib[li];
                let is_cur = current.as_deref() == Some(t.path.as_str());
                let is_sel = selected.contains(&li);
                let liked = playlists.is_liked(&t.path);
                let group = queue.group_id(&t.path);
                let hl_color = row_color(t, is_cur);
                // the default per-cell hover paint is replaced by our own faded one
                row.set_hovered(false);
                row.col(|ui| {
                    let r = ui.max_rect();
                    let full = Rect::from_min_max(
                        egui::pos2(table_outer.left(), r.top()),
                        egui::pos2(table_outer.right(), r.bottom()),
                    );
                    let visible_part = full.intersect(clip_rect);
                    let hovered = ui.ctx().rect_contains_pointer(ui.layer_id(), visible_part);
                    let hov = ui.ctx().animate_bool_with_time(ui.id().with(("rowhover", li)), hovered, 0.12);
                    let a = if is_cur {
                        0.62
                    } else if is_sel {
                        0.42
                    } else {
                        0.0
                    };
                    let a = (a + hov * if a > 0.0 { 0.1 } else { 0.24 }).min(0.8);
                    if a > 0.01 {
                        let p = ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(visible_part);
                        let lc = Color32::from_rgba_unmultiplied(hl_color.r(), hl_color.g(), hl_color.b(), (a * 255.0) as u8);
                        let rc = Color32::from_rgba_unmultiplied(hl_color.r(), hl_color.g(), hl_color.b(), 0);
                        super::sidebar::rounded_fade(&p, full, rounding.min(10.0), lc, rc);
                    }
                    if let Some(g) = group {
                        let col: Color32 = super::group_color(flags, groups_ref, g);
                        // neighbours of the same group share one unbroken line
                        let same = |i: usize| visible.get(i).map(|&x| queue.group_id(&lib[x].path) == Some(g)).unwrap_or(false);
                        let above = vi > 0 && same(vi - 1);
                        let below = same(vi + 1);
                        let half = ui.spacing().item_spacing.y / 2.0 + 0.5;
                        let top = if above { r.top() - half } else { r.top() + 2.0 };
                        let bottom = if below { r.bottom() + half } else { r.bottom() - 2.0 };
                        let round = egui::Rounding {
                            nw: if above { 0.0 } else { 1.5 },
                            ne: if above { 0.0 } else { 1.5 },
                            sw: if below { 0.0 } else { 1.5 },
                            se: if below { 0.0 } else { 1.5 },
                        };
                        ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(clip_rect).rect_filled(
                            Rect::from_min_max(egui::pos2(r.left() + 2.0, top), egui::pos2(r.left() + 5.0, bottom)),
                            round,
                            col,
                        );
                    }
                });
                if show_num {
                    row.col(|ui| {
                        ui.label(RichText::new((vi + 1).to_string()).color(if is_cur { accent } else { muted }));
                    });
                }
                row.col(|ui| {
                    if show_cover {
                        let tr = thumb(ui, art, pending, art_tx, t, thumb_size, rounding.min(6.0), surface, Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if tr.clicked() {
                            acts.push(Act::PlayList(visible.clone(), vi));
                        }
                    }
                    let title = RichText::new(&t.title).color(if is_cur { accent } else { text });
                    if two_line {
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(title.strong()).truncate());
                            ui.add(egui::Label::new(RichText::new(&t.artist).small().color(muted)).truncate());
                        });
                    } else {
                        ui.add(egui::Label::new(title).truncate());
                    }
                });
                if !two_line {
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&t.artist).color(muted)).truncate());
                    });
                }
                if show_album {
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&t.album).color(muted)).truncate());
                    });
                }
                row.col(|ui| {
                    if liked {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(liked_icon_size), Sense::click());
                        match like_tex {
                            Some((id, sz, _)) => {
                                let fit = 16.0 / sz[0].max(sz[1]) as f32;
                                let size = Vec2::new(sz[0] as f32 * fit, sz[1] as f32 * fit);
                                egui::Image::new((id, size)).paint_at(ui, Rect::from_center_size(rect.center(), size));
                            }
                            None => crate::ui::icons::paint_icon(ui.painter(), "like", rect.center(), 7.0, accent),
                        }
                        if resp.clicked() {
                            acts.push(Act::Like(vec![li]));
                        }
                    }
                });
                if show_dur {
                    row.col(|ui| {
                        ui.label(RichText::new(fmt_time(t.duration as f32)).color(muted));
                    });
                }
                let resp = row.response();
                let mut own = vec![li];
                let targets: &[usize] = if is_sel {
                    &marked
                } else {
                    if let (Some(g), false) = (group, mods.ctrl) {
                        // a grouped song drags its whole group; hold ctrl to drag just this one
                        own = queue.groups[g].iter().filter_map(|p| by_path.get(p).copied()).collect();
                        if !own.contains(&li) {
                            own.push(li);
                        }
                    }
                    &own
                };
                if resp.clicked() {
                    acts.push(Act::Select { vi, ctrl: mods.ctrl, shift: mods.shift });
                }
                if resp.secondary_clicked() && !is_sel {
                    acts.push(Act::Select { vi, ctrl: false, shift: false });
                }
                if resp.double_clicked() {
                    acts.push(Act::PlayList(visible.clone(), vi));
                }
                if resp.drag_started() {
                    resp.dnd_set_drag_payload(DragRows(targets.to_vec()));
                }
                let many = targets.len() > 1;
                resp.context_menu(|ui| {
                    if ui.button("play").clicked() {
                        acts.push(Act::PlayList(visible.clone(), vi));
                        ui.close_menu();
                    }
                    if ui.button(if many { "play next (selected)" } else { "play next" }).clicked() {
                        acts.push(Act::PlayNext(targets.to_vec()));
                        ui.close_menu();
                    }
                    if ui.button(if many { "add selected to queue" } else { "add to queue" }).clicked() {
                        acts.push(Act::Enqueue(targets.to_vec()));
                        ui.close_menu();
                    }
                    if ui.button(if liked && !many { "remove from liked" } else { "like" }).clicked() {
                        acts.push(Act::Like(targets.to_vec()));
                        ui.close_menu();
                    }
                    ui.menu_button("add to playlist", |ui| {
                        if playlists.lists.is_empty() {
                            ui.label("no playlists yet");
                        }
                        for (pi, l) in playlists.lists.iter().enumerate() {
                            if ui.button(&l.name).clicked() {
                                acts.push(Act::AddToPlaylist(pi, targets.to_vec()));
                                ui.close_menu();
                            }
                        }
                    });
                    if many || group.is_some() {
                        ui.separator();
                    }
                    if many && ui.button("group selected songs").clicked() {
                        acts.push(Act::Group(targets.to_vec()));
                        ui.close_menu();
                    }
                    if group.is_some() && ui.button("ungroup").clicked() {
                        acts.push(Act::Ungroup(targets.to_vec()));
                        ui.close_menu();
                    }
                    ui.separator();
                    let paths: Vec<String> = targets.iter().filter_map(|&i| lib.get(i).map(|t| t.path.clone())).collect();
                    for fa in super::song_flag_menu(ui, flags, groups_ref, &paths, group) {
                        match fa {
                            super::FlagAct::Spin => acts.push(Act::ToggleSpin(targets.to_vec())),
                            super::FlagAct::Private => acts.push(Act::TogglePrivate(targets.to_vec())),
                            super::FlagAct::GroupColor(g, c) => acts.push(Act::GroupColor(g, c)),
                        }
                    }
                    ui.separator();
                    if let Some(t) = lib.get(li).filter(|_| !many) {
                        if ui.button("more info").clicked() {
                            acts.push(Act::Info(t.path.clone()));
                            ui.close_menu();
                        }
                        if super::shareable(t) && ui.button("share").clicked() {
                            acts.push(Act::Share(t.path.clone()));
                            ui.close_menu();
                        }
                    }
                    if targets.iter().any(|&i| lib[i].path.starts_with(&remote_prefix))
                        && ui.button(if many { "download selected" } else { "download" }).clicked()
                    {
                        acts.push(Act::SaveRemote(targets.to_vec()));
                        ui.close_menu();
                    }
                    if ui.button(if many { "edit tags (selected)..." } else { "edit tags..." }).clicked() {
                        acts.push(Act::EditMeta(targets.to_vec()));
                        ui.close_menu();
                    }
                    if !many && ui.button("match on last.fm...").clicked() {
                        acts.push(Act::OpenMatch(li));
                        ui.close_menu();
                    }
                    if let Some(pi) = in_playlist {
                        ui.separator();
                        if !many && ui.button("move up").clicked() {
                            acts.push(Act::MoveInPlaylist(pi, li, -1));
                            ui.close_menu();
                        }
                        if !many && ui.button("move down").clicked() {
                            acts.push(Act::MoveInPlaylist(pi, li, 1));
                            ui.close_menu();
                        }
                        if ui.button("remove from playlist").clicked() {
                            acts.push(Act::RemoveFromPlaylist(pi, targets.to_vec()));
                            ui.close_menu();
                        }
                    }
                });
            });
        });
    }

    fn albums_view(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let text = c(self.ui.text);
        ui.horizontal(|ui| {
            ui.label(RichText::new("albums").heading().strong());
            self.search_box(ui, false);
        });
        ui.add_space(8.0);
        let q = self.search.trim().to_lowercase();
        let s = self.ui.album_tile_size;
        let rounding = self.ui.rounding;
        let mut goto = None;
        let list: Vec<usize> = (0..self.albums.len())
            .filter(|&i| q.is_empty() || crate::library::has_words(&format!("{} {}", self.albums[i].name, self.albums[i].artist).to_lowercase(), &q.split_whitespace().collect::<Vec<_>>()))
            .collect();
        if list.is_empty() && !q.is_empty() {
            ui.label(RichText::new("no albums match the search").color(muted));
        }
        const GAP: f32 = 16.0;
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        // only the rows of tiles that are in view are laid out
        let per_row = (((ui.available_width() + GAP) / (s + GAP)) as usize).max(1);
        egui::ScrollArea::vertical().id_salt("albums_scroll").auto_shrink([false, true]).show_rows(ui, s + 46.0, list.len().div_ceil(per_row), |ui, rows| {
            for row in list.chunks(per_row).skip(rows.start).take(rows.len()) {
                ui.horizontal(|ui| for &i in row {
                    let a = &self.albums[i];
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(s, s + 46.0), Sense::click());
                    let art_rect = Rect::from_min_size(rect.min, Vec2::splat(s));
                    let key = format!("album:{}", a.key);
                    match self.art.get(&key) {
                        Some(tex) => {
                            egui::Image::new((tex.id(), Vec2::splat(s))).rounding(rounding).paint_at(ui, art_rect);
                        }
                        None => {
                            art_request(&mut self.art_pending, &self.art_tx, &key, ArtSrc::Audio(self.library[a.songs[0]].path.clone()));
                            let p = ui.painter_at(rect);
                            p.rect_filled(art_rect, rounding, tint(&a.name));
                            p.text(
                                art_rect.center(),
                                Align2::CENTER_CENTER,
                                a.name.chars().next().unwrap_or('?').to_uppercase().to_string(),
                                FontId::proportional(s * 0.4),
                                Color32::from_white_alpha(190),
                            );
                        }
                    }
                    let p = ui.painter_at(rect);
                    if resp.hovered() {
                        p.rect_stroke(art_rect, rounding, egui::Stroke::new(2.0_f32, accent));
                    }
                    let chars = (s / 7.5) as usize;
                    p.text(
                        egui::pos2(rect.left(), rect.top() + s + 6.0),
                        Align2::LEFT_TOP,
                        clip(&a.name, chars),
                        FontId::proportional(14.0),
                        text,
                    );
                    p.text(
                        egui::pos2(rect.left(), rect.top() + s + 26.0),
                        Align2::LEFT_TOP,
                        clip(&format!("{} · {}", a.artist, a.songs.len()), chars),
                        FontId::proportional(12.0),
                        muted,
                    );
                    if resp.clicked() {
                        goto = Some(View::Album(a.key.clone()));
                    }
                });
            }
        });
        if let Some(v) = goto {
            self.view = v;
        }
    }

    /// One square picture with a title and a line under it, used by the home screen. Returns true when clicked.
    fn home_tile(&mut self, ui: &mut egui::Ui, s: f32, key: &str, src: ArtSrc, letter: &str, title: &str, sub: &str) -> bool {
        let (muted, text, accent, rounding) = (c(self.ui.muted), c(self.ui.text), self.accent_c(), self.ui.rounding);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(s, s + 46.0), Sense::click());
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let art_rect = Rect::from_min_size(rect.min, Vec2::splat(s));
        let moving = key.strip_prefix("pl:").and_then(|image| self.playlist_gif(image));
        match self.art.get(key) {
            _ if moving.is_some() => {
                if let Some((id, sz)) = moving {
                    let uv = super::skin::cover_uv(art_rect, sz[0] as f32, sz[1] as f32);
                    egui::Image::new((id, Vec2::splat(s))).uv(uv).rounding(rounding).paint_at(ui, art_rect);
                }
            }
            Some(tex) => {
                egui::Image::new((tex.id(), Vec2::splat(s))).rounding(rounding).paint_at(ui, art_rect);
            }
            None => {
                art_request(&mut self.art_pending, &self.art_tx, key, src);
                let p = ui.painter_at(rect);
                p.rect_filled(art_rect, rounding, tint(title));
                match letter {
                    "♥" => super::icons::paint_icon(&p, "like", art_rect.center(), s * 0.18, Color32::from_white_alpha(190)),
                    _ => drop(p.text(art_rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(s * 0.4), Color32::from_white_alpha(190))),
                }
            }
        }
        let p = ui.painter_at(rect);
        if resp.hovered() {
            // drawn just inside the cover's edge, so nothing shows from behind it
            p.rect_stroke(art_rect.shrink(1.0), (rounding - 1.0).max(0.0), egui::Stroke::new(2.0_f32, accent));
        }
        let chars = (s / 7.5) as usize;
        p.text(egui::pos2(rect.left(), rect.top() + s + 6.0), Align2::LEFT_TOP, clip(title, chars), FontId::proportional(14.0), text);
        p.text(egui::pos2(rect.left(), rect.top() + s + 26.0), Align2::LEFT_TOP, clip(sub, chars), FontId::proportional(12.0), muted);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    /// The start page (click the app name): playlists and a few songs to jump into.
    fn home_view(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let s = (self.ui.album_tile_size * 0.8).max(110.0);
        let mut goto: Option<View> = None;
        let mut play: Option<usize> = None;
        ui.label(RichText::new(self.app_name()).heading().strong());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("home_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("playlists").strong().color(muted));
                if ui.small_button("import").on_hover_text(super::IMPORT_TIP).clicked() {
                    self.import_playlist_dialog();
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(16.0);
                let liked = self.playlists.liked.len();
                let first = self.playlists.liked.first().cloned();
                let (key, src) = match first {
                    Some(p) => (format!("song:{p}"), ArtSrc::Audio(p)),
                    None => ("home:liked".to_string(), ArtSrc::Image(String::new())),
                };
                if self.home_tile(ui, s, &key, src, "♥", "liked", &super::count(liked, "song")) {
                    goto = Some(View::Liked);
                }
                for i in 0..self.playlists.lists.len() {
                    let l = &self.playlists.lists[i];
                    let (key, src) = if !l.image.is_empty() {
                        (format!("pl:{}", l.image), ArtSrc::Image(l.image.clone()))
                    } else if let Some(p) = l.tracks.first() {
                        (format!("song:{p}"), ArtSrc::Audio(p.clone()))
                    } else {
                        (format!("home:pl{i}"), ArtSrc::Image(String::new()))
                    };
                    let letter = l.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                    let (name, count) = (l.name.clone(), super::count(l.tracks.len(), "song"));
                    if self.home_tile(ui, s, &key, src, &letter, &name, &count) {
                        goto = Some(View::Playlist(i));
                    }
                }
            });
            ui.add_space(14.0);
            ui.label(RichText::new("recently added").strong().color(muted));
            ui.add_space(4.0);
            let newest = self.newest.clone();
            if newest.is_empty() {
                ui.label(RichText::new("no music yet, add a folder in settings").color(muted));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(16.0);
                for i in newest {
                    let t = self.library[i].clone();
                    let letter = t.title.chars().next().unwrap_or('?').to_uppercase().to_string();
                    if self.home_tile(ui, s, &format!("song:{}", t.path), ArtSrc::Audio(t.path.clone()), &letter, &t.title, &t.artist) {
                        play = Some(i);
                    }
                }
            });
        });
        if let Some(v) = goto {
            self.view = v;
        }
        if let Some(i) = play {
            self.play_indices(&[i], 0);
        }
    }

    fn artists_view(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        ui.horizontal(|ui| {
            ui.label(RichText::new("artists").heading().strong());
            self.search_box(ui, false);
        });
        ui.add_space(8.0);
        let q = self.search.trim().to_lowercase();
        let list: Vec<usize> = (0..self.artists.len())
            .filter(|&i| q.is_empty() || self.artists[i].name.to_lowercase().contains(&q))
            .collect();
        let mut goto = None;
        if list.is_empty() && !q.is_empty() {
            ui.label(RichText::new("no artists match the search").color(muted));
        }
        let (text, accent) = (c(self.ui.text), self.accent_c());
        egui::ScrollArea::vertical().id_salt("artists_scroll").auto_shrink([false, false]).show_rows(ui, 30.0, list.len(), |ui, range| {
            for r in range {
                let a = &self.artists[list[r]];
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, self.ui.rounding.min(8.0), accent.gamma_multiply(0.22));
                }
                let n = ui.painter().text(
                    egui::pos2(rect.right() - 12.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    super::count(a.songs.len(), "song"),
                    FontId::proportional(12.0),
                    muted,
                );
                let name_area = Rect::from_min_max(rect.min, egui::pos2(n.left() - 8.0, rect.bottom()));
                ui.painter().with_clip_rect(name_area.intersect(ui.clip_rect())).text(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &a.name,
                    egui::TextStyle::Body.resolve(ui.style()),
                    text,
                );
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    goto = Some(View::Artist(a.name.clone()));
                }
            }
        });
        if let Some(v) = goto {
            self.view = v;
        }
    }
}
