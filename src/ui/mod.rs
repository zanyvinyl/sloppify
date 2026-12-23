mod bar;
mod edit;
mod fontpick;
mod fullscreen;
mod glow;
mod icons;
mod lyricmaker;
mod main_view;
mod matchwin;
mod metaedit;
mod profile;
mod right;
mod settings;
mod skin;
mod songinfo;
mod sidebar;
mod tools;
mod topbar;
mod widgets;
pub use songinfo::{shareable, Share, SongInfo};

use crate::app::{art_request, App, ArtJob, ArtSrc, DragRows, Region, Act};
use crate::library::Track;
use crate::theme::c;
use eframe::egui::{self, Color32, RichText, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

pub use fullscreen::FsRuntime;
pub use tools::ToolsState;

pub use icons::{set_icon_pack, ICON_NAMES, ICON_PACKS};

pub fn thumb(
    ui: &mut egui::Ui,
    art: &HashMap<String, egui::TextureHandle>,
    pending: &mut HashSet<String>,
    tx: &Sender<ArtJob>,
    t: &Track,
    size: f32,
    rounding: f32,
    placeholder: Color32,
    sense: egui::Sense,
) -> egui::Response {
    let key = t.art_key();
    match art.get(&key) {
        Some(tex) => ui.add(egui::Image::new((tex.id(), Vec2::splat(size))).rounding(rounding).sense(sense)),
        None => {
            art_request(pending, tx, &key, ArtSrc::Audio(t.path.clone()));
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), sense);
            ui.painter().rect_filled(rect, rounding, placeholder);
            resp
        }
    }
}

const UI_DRAFT: &str = "draft_look.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct UiDraft {
    ui: crate::config::UiProfile,
}

/// Unfinished work from last time, and what is being kept for next time.
pub struct Resume {
    loaded: bool,
    ui: Option<crate::config::UiProfile>,
    maker: Option<lyricmaker::MakerDraft>,
    editing: bool,
    last: Option<crate::config::UiProfile>,
    written: std::time::SystemTime,
}

impl Default for Resume {
    fn default() -> Self {
        Resume { loaded: false, ui: None, maker: None, editing: false, last: None, written: std::time::UNIX_EPOCH }
    }
}

impl App {
    pub fn panel_fill(&self, rgb: [u8; 3]) -> Color32 {
        let col = c(rgb);
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (self.ui.panel_opacity.clamp(0.0, 1.0) * 255.0) as u8)
    }

    /// Lets stickers snap to a horizontal line at the current cursor position of `ui`.
    pub fn mark_divider(&mut self, ui: &egui::Ui) {
        let y = ui.cursor().top() + ui.spacing().item_spacing.y * 0.5;
        self.extra_dividers.push((false, y));
    }

    pub fn draw(&mut self, ctx: &egui::Context) {
        self.extra_dividers.clear();
        self.sync_cover_colors();
        self.update_glow_color(ctx);
        self.regions.clear();
        ctx.data_mut(|d| d.remove::<(egui::Rect, f32)>(egui::Id::new(EDGE_FADE)));
        if !self.ui.show_sidebar {
            self.anchor_rects.remove("sidebar");
        }
        if !self.right_open || self.ui.split_panels {
            self.anchor_rects.remove("right_panel");
        }
        for (i, n) in ["queue_panel", "lyrics_panel", "info_panel"].iter().enumerate() {
            if !self.ui.split_panels || !self.open_panels[i] {
                self.anchor_rects.remove(*n);
            }
        }
        self.playlist_rects.clear();
        self.sticker_rects.clear();
        if self.fs_open {
            // the fullscreen player replaces the whole interface (it has its own background and layout)
            self.draw_fullscreen(ctx);
            self.apply_button_images(ctx);
        } else {
            self.draw_background(ctx);
            self.draw_playlist_wash(ctx);
            self.draw_stickers(ctx, false);
            self.draw_topbar(ctx);
            self.draw_bar(ctx);
            if self.ui.show_sidebar {
                self.draw_sidebar(ctx);
            }
            self.draw_right(ctx);
            self.draw_center(ctx);
            self.panel_drop_overlay(ctx);
            self.apply_button_images(ctx);
            self.draw_stickers(ctx, true);
        }
        self.draw_match_window(ctx);
        self.draw_meta_window(ctx);
        self.draw_drop_window(ctx);
        self.draw_drag_ghost(ctx);
        self.draw_confirm_delete(ctx);
        self.draw_resume(ctx);
        self.draw_song_windows(ctx);
        self.draw_toast(ctx);
        if self.edit_mode {
            self.draw_edit(ctx);
        }
        self.force_panel_width = false;
        self.apply_text_fx(ctx);
    }

    /// Messages (errors, "downloading...") as a small pill at the bottom, above the player bar.
    fn draw_toast(&mut self, ctx: &egui::Context) {
        if self.status.is_empty() {
            return;
        }
        let t = self.status_at.elapsed().as_secs_f32();
        let life = 4.5;
        if t > life {
            return;
        }
        // quick fade in, slow fade out
        let alpha = (t / 0.15).min(1.0) * ((life - t) / 0.5).clamp(0.0, 1.0);
        let lift = (1.0 - (t / 0.15).min(1.0)) * 8.0;
        let (bg, text) = (c(self.ui.surface), c(self.ui.text));
        let fade = |c: egui::Color32| c.gamma_multiply(alpha);
        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -(self.ui.bar_height + 18.0) + lift])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(fade(egui::Color32::from_rgb(bg.r().saturating_add(14), bg.g().saturating_add(14), bg.b().saturating_add(14))))
                    .stroke(egui::Stroke::new(1.0_f32, fade(egui::Color32::from_white_alpha(28))))
                    .rounding(self.ui.rounding.max(14.0))
                    .inner_margin(egui::Margin::symmetric(16.0, 9.0))
                    .shadow(egui::Shadow { offset: [0.0, 4.0].into(), blur: 14.0, spread: 0.0, color: egui::Color32::from_black_alpha((90.0 * alpha) as u8) })
                    .show(ui, |ui| {
                        ui.set_max_width(460.0);
                        ui.add(egui::Label::new(egui::RichText::new(&self.status).color(fade(text)).size(13.5)).wrap());
                    });
            });
        ctx.request_repaint();
    }

    fn draw_drop_window(&mut self, ctx: &egui::Context) {
        if self.dropped.is_empty() {
            return;
        }
        let mut close = false;
        let mut add: Option<usize> = None;
        egui::Window::new("songs added")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("{} song(s) added to your library. add them to a playlist?", self.dropped.len()));
                for (i, l) in self.playlists.lists.iter().enumerate() {
                    if ui.button(&l.name).clicked() {
                        add = Some(i);
                    }
                }
                if ui.button("no thanks").clicked() {
                    close = true;
                }
            });
        if let Some(pl) = add {
            let idx: Vec<usize> = self.dropped.iter().filter_map(|p| self.by_path.get(p).copied()).collect();
            self.apply(Act::AddToPlaylist(pl, idx));
            close = true;
        }
        if close {
            self.dropped.clear();
        }
    }

    fn draw_drag_ghost(&mut self, ctx: &egui::Context) {
        let Some(p) = egui::DragAndDrop::payload::<DragRows>(ctx) else { return };
        let Some(pos) = ctx.pointer_latest_pos() else { return };
        let n = p.0.len();
        let label = if n == 1 {
            self.library.get(p.0[0]).map(|t| t.title.clone()).unwrap_or_default()
        } else {
            format!("{n} songs")
        };
        egui::Area::new(egui::Id::new("drag_ghost"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + Vec2::new(14.0, 10.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(RichText::new(label).strong());
                });
            });
    }

    pub fn reg(&mut self, r: Region, rect: egui::Rect) {
        let name = match &r {
            Region::TopBar => Some("top_bar"),
            Region::Sidebar => Some("sidebar"),
            Region::PlayerBar => Some("player_bar"),
            Region::RightPanel => Some("right_panel"),
            Region::QueuePanel => Some("queue_panel"),
            Region::LyricsPanel => Some("lyrics_panel"),
            Region::InfoPanel => Some("info_panel"),
            Region::Main => Some("main"),
            _ => None,
        };
        if let Some(n) = name {
            self.anchor_rects.insert(n.to_string(), rect);
        }
        self.regions.push((r, rect));
    }

    /// Writes the look being edited, so closing the app in the middle does not lose it.
    pub fn keep_ui_draft(&mut self, now: bool) {
        if self.edit_mode {
            self.resume.editing = true;
            if now || self.resume.written.elapsed().map_or(true, |t| t.as_secs_f32() > 1.0) {
                let draft = UiDraft { ui: self.ui_for_save() };
                if self.resume.last.as_ref() != Some(&draft.ui) {
                    crate::config::save(UI_DRAFT, &draft);
                    self.resume.last = Some(draft.ui);
                }
                self.resume.written = std::time::SystemTime::now();
            }
        } else if self.resume.editing {
            // "done" was pressed
            self.resume.editing = false;
            self.resume.last = None;
            let _ = std::fs::remove_file(crate::config::dir().join(UI_DRAFT));
        }
    }

    /// Asks once after a start whether to carry on with unfinished work.
    fn draw_resume(&mut self, ctx: &egui::Context) {
        if !self.resume.loaded {
            self.resume.loaded = true;
            self.resume.ui = std::fs::read_to_string(crate::config::dir().join(UI_DRAFT)).ok().and_then(|s| serde_json::from_str::<UiDraft>(&s).ok()).map(|d| d.ui);
            let m: lyricmaker::MakerDraft = crate::config::load(lyricmaker::MAKER_DRAFT);
            self.resume.maker = Some(m).filter(|m| !m.song.is_empty());
        }
        self.keep_ui_draft(false);
        // one question at a time: the lyrics first
        let question = if self.resume.maker.is_some() {
            "you were making lyrics. continue where you left off?"
        } else if self.resume.ui.is_some() {
            "you were customizing the app. continue where you left off?"
        } else {
            return;
        };
        let (mut yes, mut no) = (false, false);
        egui::Window::new("welcome back")
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(question);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    yes = ui.button(egui::RichText::new("continue").strong()).clicked();
                    no = ui.button("no thanks").clicked();
                });
            });
        if !yes && !no {
            return;
        }
        if let Some(d) = self.resume.maker.take() {
            if yes {
                self.maker_resume(d);
            } else {
                let _ = std::fs::remove_file(crate::config::dir().join(lyricmaker::MAKER_DRAFT));
            }
        } else if let Some(look) = self.resume.ui.take() {
            if yes {
                self.right_open = look.show_right_panel;
                self.profile_name = look.name.clone();
                self.ui = look;
                self.color_base.clear();
                self.theme_dirty = true;
                self.force_panel_width = true;
                self.view = crate::app::View::Songs;
                self.edit_mode = true;
            } else {
                let _ = std::fs::remove_file(crate::config::dir().join(UI_DRAFT));
            }
        }
    }

    fn draw_confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(i) = self.confirm_delete else { return };
        let name = self.playlists.lists.get(i).map(|l| l.name.clone()).unwrap_or_default();
        let (mut yes, mut no) = (false, false);
        egui::Window::new("delete playlist")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("delete \"{name}\"? the songs stay in your library."));
                ui.horizontal(|ui| {
                    if ui.button("delete").clicked() {
                        yes = true;
                    }
                    if ui.button("cancel").clicked() {
                        no = true;
                    }
                });
            });
        if yes {
            self.delete_playlist(i);
            self.confirm_delete = None;
        } else if no {
            self.confirm_delete = None;
        }
    }

    fn apply_text_fx(&self, ctx: &egui::Context) {
        let fx = self.ui.text_fx.clone();
        if !fx.shadow && !fx.outline {
            return;
        }
        let col = |rgb: [u8; 3], a: f32| Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * 255.0) as u8);
        let shadow = col(fx.shadow_color, fx.shadow_alpha);
        let outline = col(fx.outline_color, fx.outline_alpha);
        let w = fx.outline_width.max(0.3);
        let d = w * 0.7;
        let ring = [(w, 0.0), (-w, 0.0), (0.0, w), (0.0, -w), (d, d), (-d, d), (d, -d), (-d, -d)];
        let mut ids: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
        ids.push(egui::LayerId::background());
        let fading: Option<(egui::Rect, f32)> = ctx.data(|d| d.get_temp(egui::Id::new(EDGE_FADE)));
        ctx.graphics_mut(|g| {
            for id in ids {
                let Some(list) = g.get_mut(id) else { continue };
                let n = list.all_entries().len();
                for i in 0..n {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        if let egui::Shape::Text(t) = &cs.shape {
                            // faded lines get a faded outline and shadow, or they turn dark before they disappear.
                            // Squared, because the overlapping copies of an outline add up.
                            // Text that is only dimmed keeps its full outline
                            let k = match fading {
                                Some((area, edge)) if area.expand(12.0).contains_rect(cs.clip_rect) => edge_fade(area, edge, t.pos.y + t.galley.size().y / 2.0).powi(2),
                                _ => 1.0,
                            };
                            let (shadow, outline) = (shadow.gamma_multiply(k), outline.gamma_multiply(k));
                            let mut v: Vec<egui::Shape> = Vec::new();
                            if fx.shadow {
                                let mut s = t.clone();
                                s.pos += Vec2::new(fx.shadow_dx, fx.shadow_dy);
                                s.override_text_color = Some(shadow);
                                v.push(egui::Shape::Text(s));
                            }
                            if fx.outline {
                                for (dx, dy) in ring {
                                    let mut s = t.clone();
                                    s.pos += Vec2::new(dx, dy);
                                    s.override_text_color = Some(outline);
                                    v.push(egui::Shape::Text(s));
                                }
                            }
                            v.push(cs.shape.clone());
                            cs.shape = egui::Shape::Vec(v);
                        }
                    });
                }
            }
        });
    }
}


/// Set by a list whose text fades out towards its top and bottom: (its area, height of the fading band).
/// The text outline and shadow follow that fade.
pub(super) const EDGE_FADE: &str = "edge_fade";

/// How visible a line at height `y` is inside such a list, 0 to 1.
pub(super) fn edge_fade(area: egui::Rect, edge: f32, y: f32) -> f32 {
    let k = ((y - area.top()).min(area.bottom() - y) / edge).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// A row whose items (label next to a button, ...) are all centred on one line.
/// A plain `ui.horizontal` leaves items that were added before a taller one
/// stuck to the top, which looks off with big buttons or wide fonts.
pub fn centered_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let h = (ui.text_style_height(&egui::TextStyle::Button) + ui.spacing().button_padding.y * 2.0 + 4.0)
        .max(ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), h),
        egui::Layout::left_to_right(egui::Align::Center),
        add,
    )
}

/// Colour of the little line that marks grouped songs: the one picked for the group, or an automatic one.
pub fn group_color(flags: &crate::config::SongFlags, groups: &[Vec<String>], g: usize) -> egui::Color32 {
    if let Some(c) = groups.get(g).and_then(|m| m.first()).and_then(|k| flags.group_color.get(k)) {
        return egui::Color32::from_rgb(c[0], c[1], c[2]);
    }
    egui::ecolor::Hsva::new((g as f32 * 0.17) % 1.0, 0.6, 0.9, 1.0).into()
}

/// Colours offered when picking the colour of a group line.
pub const GROUP_PALETTE: [[u8; 3]; 10] = [
    [239, 83, 80], [255, 167, 38], [255, 238, 88], [102, 187, 106], [38, 198, 218],
    [66, 165, 245], [126, 87, 194], [236, 64, 122], [255, 255, 255], [158, 158, 158],
];

/// The "spinning cover / private / group colour" entries of a song's right-click menu.
/// Returns the actions to apply.
pub fn song_flag_menu(
    ui: &mut egui::Ui,
    flags: &crate::config::SongFlags,
    groups: &[Vec<String>],
    paths: &[String],
    group: Option<usize>,
) -> Vec<FlagAct> {
    let mut out = Vec::new();
    let all = |set: &std::collections::BTreeSet<String>| paths.iter().all(|p| set.contains(p));
    let mut spin = all(&flags.spin);
    if ui.checkbox(&mut spin, "spinning album cover").clicked() {
        out.push(FlagAct::Spin);
        ui.close_menu();
    }
    let mut private = all(&flags.private);
    if ui.checkbox(&mut private, "private").clicked() {
        out.push(FlagAct::Private);
        ui.close_menu();
    }
    if let Some(g) = group {
        ui.menu_button("group line color", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(150.0);
                for col in GROUP_PALETTE {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(col[0], col[1], col[2]));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(FlagAct::GroupColor(g, Some(col)));
                        ui.close_menu();
                    }
                }
            });
            let cur = group_color(flags, groups, g);
            let mut rgb = [cur.r(), cur.g(), cur.b()];
            ui.horizontal(|ui| {
                ui.label("custom");
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    out.push(FlagAct::GroupColor(g, Some(rgb)));
                }
            });
            if ui.button("automatic color").clicked() {
                out.push(FlagAct::GroupColor(g, None));
                ui.close_menu();
            }
        });
    }
    out
}

pub enum FlagAct {
    Spin,
    Private,
    GroupColor(usize, Option<[u8; 3]>),
}
