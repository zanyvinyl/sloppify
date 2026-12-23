//! The fullscreen player: big album cover, song name, lyrics (when there are any) and the player bar,
//! over a background that is the animated album cover, the blurred cover, your normal background or
//! anything you pick. It has its own layout (`UiProfile::fs`) that is edited separately in edit mode,
//! while icons, colours and fonts come from the current theme like everywhere else.
use crate::app::{run, App, Region};
use crate::config::FsLayout;
use crate::dialog::Kind;
use crate::gfx::Fx;
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Id, LayerId, Layout, Order, Rect, RichText, Shadow};
use egui_extras::{Size, StripBuilder};
use std::time::Duration;

/// What is known about the animated cover of the song that is playing.
pub enum AnimState {
    Idle,
    Loading,
    Missing,
    Ready(crate::animcover::Found),
}

impl Default for AnimState {
    fn default() -> Self {
        AnimState::Idle
    }
}

/// Things the fullscreen player keeps between frames (nothing here is saved).
#[derive(Default)]
pub struct FsRuntime {
    /// the song the animated cover state belongs to
    pub anim_track: String,
    pub state: AnimState,
    pub video: Option<crate::animcover::Video>,
    pub video_tex: Option<egui::TextureHandle>,
    pub video_blur: f32,
    /// the blurred still cover, with the cover / blur it was made for
    pub cover_bg: Option<(String, egui::TextureHandle)>,
    /// lyrics hidden with the button in the bar (without touching the layout)
    pub hide_lyrics: bool,
    /// the window was made fullscreen by this player, so it is the one to undo it
    pub window_set: bool,
    pub last_lyric: Option<usize>,
    /// a hidden player bar is showing because the pointer went to the bottom
    pub bar_peek: bool,
}

/// Where everything goes.
struct Geo {
    cover: Option<Rect>,
    text: Rect,
    center_text: bool,
    lyr: Option<Rect>,
}

/// Edit targets that belong to the fullscreen player (icons and the seek bar are shared with the normal one).
fn target_ok(r: &Region) -> bool {
    matches!(
        r,
        Region::FsGlobal | Region::FsBackground | Region::FsCover | Region::FsText | Region::FsLyrics | Region::FsBar | Region::Icon(_) | Region::AllIcons | Region::SeekBar | Region::Stickers
    )
}

pub fn is_fs_region(r: &Region) -> bool {
    matches!(r, Region::FsGlobal | Region::FsBackground | Region::FsCover | Region::FsText | Region::FsLyrics | Region::FsBar)
}

/// Rows of text under (or next to) the cover: (text, size, brightness).
fn text_rows(t: &crate::library::Track, fs: &FsLayout) -> Vec<(String, f32, f32)> {
    let mut v = Vec::new();
    if fs.show_title && !t.title.trim().is_empty() {
        v.push((t.title.clone(), fs.title_size, 1.0));
    }
    if fs.show_artist && !t.artist.trim().is_empty() {
        v.push((t.artist.clone(), fs.artist_size, 0.78));
    }
    if fs.show_album && !t.album.trim().is_empty() {
        v.push((t.album.clone(), fs.artist_size * 0.8, 0.55));
    }
    v
}

fn rows_height(rows: &[(String, f32, f32)]) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    rows.iter().map(|r| r.1 * 1.3).sum::<f32>() + 4.0 * (rows.len() as f32 - 1.0)
}

fn geometry(fs: &FsLayout, area: Rect, lyrics_on: bool, th: f32) -> Geo {
    let gap = 18.0;
    let mut geo = if lyrics_on && fs.layout == "lyrics" {
        // a small cover and the song name in the top-left corner, the lyrics fill the rest
        let s = if fs.show_cover { (fs.cover_size * 0.3).clamp(64.0, 160.0) } else { 0.0 };
        let header_h = s.max(th);
        let tx = area.left() + if s > 0.0 { s + 20.0 } else { 0.0 };
        let lw = area.width().min(1000.0);
        Geo {
            cover: (s > 0.0).then(|| Rect::from_min_size(pos2(area.left(), area.top() + (header_h - s) / 2.0), vec2(s, s))),
            text: Rect::from_min_size(pos2(tx, area.top() + (header_h - th) / 2.0), vec2((area.right() - tx).max(120.0), th)),
            center_text: false,
            lyr: Some(Rect::from_min_max(pos2(area.center().x - lw / 2.0, area.top() + header_h + 20.0), area.max)),
        }
    } else {
        let (col, lyr, centered) = if lyrics_on && fs.layout == "center" {
            let top_h = area.height() * 0.5;
            let lw = area.width().min(900.0);
            (
                Rect::from_min_size(area.min, vec2(area.width(), top_h)),
                Some(Rect::from_min_max(pos2(area.center().x - lw / 2.0, area.top() + top_h + 16.0), area.max)),
                true,
            )
        } else if lyrics_on {
            (
                Rect::from_min_size(area.min, vec2(area.width() * 0.46, area.height())),
                Some(Rect::from_min_max(pos2(area.left() + area.width() * 0.52, area.top()), area.max)),
                false,
            )
        } else {
            (area, None, true)
        };
        let avail_h = col.height() - th - if th > 0.0 { gap } else { 0.0 };
        let s = if fs.show_cover { fs.cover_size.min(col.width()).min(avail_h).max(60.0) } else { 0.0 };
        let block_h = s + if s > 0.0 && th > 0.0 { gap } else { 0.0 } + th;
        let top = col.center().y - block_h / 2.0;
        let w = s.max(280.0).min(col.width().max(1.0));
        let text_x = if centered || s <= 0.0 { col.center().x - w / 2.0 } else { col.center().x - s / 2.0 };
        Geo {
            cover: (s > 0.0).then(|| Rect::from_min_size(pos2(col.center().x - s / 2.0, top), vec2(s, s))),
            text: Rect::from_min_size(pos2(text_x, top + if s > 0.0 { s + gap } else { 0.0 }), vec2(w, th)),
            center_text: centered,
            lyr,
        }
    };
    if let Some(r) = geo.cover.as_mut() {
        *r = r.translate(vec2(fs.off_cover[0], fs.off_cover[1]));
    }
    geo.text = geo.text.translate(vec2(fs.off_text[0], fs.off_text[1]));
    if let Some(r) = geo.lyr.as_mut() {
        *r = r.translate(vec2(fs.off_lyrics[0], fs.off_lyrics[1]));
    }
    geo
}

impl App {
    /// Opens or closes the fullscreen player.
    pub fn set_fs(&mut self, on: bool) {
        if on == self.fs_open {
            return;
        }
        self.fs_open = on;
        // the two screens have their own elements
        self.sel_sticker = None;
        self.drag_sticker = None;
        if on {
            self.fs_rt.hide_lyrics = false;
            self.fs_rt.last_lyric = None;
            if self.ui.fs.window_fullscreen {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                self.fs_rt.window_set = true;
            }
            if self.edit_mode {
                self.edit_target = Region::FsGlobal;
            }
        } else {
            if self.fs_rt.window_set {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                self.fs_rt.window_set = false;
            }
            // stops ffmpeg and frees the pictures
            self.fs_rt.video = None;
            self.fs_rt.video_tex = None;
            self.fs_rt.cover_bg = None;
            self.fs_rt.state = AnimState::Idle;
            self.fs_rt.anim_track.clear();
            if is_fs_region(&self.edit_target) || self.edit_target == Region::Stickers {
                self.edit_target = Region::Global;
            }
        }
    }

    /// Keeps the animated cover in step with the song: looks it up, downloads it and starts playing it.
    fn fs_anim_update(&mut self, ctx: &egui::Context) {
        let pref = self
            .queue
            .current
            .as_ref()
            .and_then(|t| self.settings.anim_pref.get(&crate::animcover::album_id(&t.first_artist(), &t.album)).copied());
        let anim_ok = pref.unwrap_or(self.ui.fs.use_animated);
        let want = anim_ok && matches!(self.ui.fs.bg_mode.as_str(), "auto" | "cover");
        let cur = self.queue.current.as_ref().map(|t| t.path.clone()).unwrap_or_default();
        if !want || cur.is_empty() {
            if self.fs_rt.video.is_some() || self.fs_rt.video_tex.is_some() || !matches!(self.fs_rt.state, AnimState::Idle) {
                self.fs_rt.video = None;
                self.fs_rt.video_tex = None;
                self.fs_rt.state = AnimState::Idle;
            }
            self.fs_rt.anim_track.clear();
            return;
        }
        if self.fs_rt.anim_track != cur {
            self.fs_rt.video = None;
            self.fs_rt.video_tex = None;
            self.fs_rt.state = AnimState::Idle;
            self.fs_rt.anim_track = cur.clone();
        }
        if matches!(self.fs_rt.state, AnimState::Idle) {
            self.fs_start_lookup();
        }
        let ready = match &self.fs_rt.state {
            AnimState::Ready(f) => Some(f.clone()),
            _ => None,
        };
        if let Some(f) = ready {
            let blur = self.ui.fs.anim_blur;
            // while a slider is being dragged the video is not restarted for every step
            let dragging = ctx.input(|i| i.pointer.any_down());
            let need = self.fs_rt.video.is_none() || ((self.fs_rt.video_blur - blur).abs() > 0.4 && !dragging);
            if need {
                match crate::animcover::play(ctx, &f, blur) {
                    Some(v) => {
                        self.fs_rt.video = Some(v);
                        self.fs_rt.video_blur = blur;
                    }
                    None => {
                        self.fs_rt.state = AnimState::Missing;
                        self.say("animated covers need ffmpeg installed");
                    }
                }
            }
        }
    }

    fn fs_start_lookup(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        let (artist, title, album) = self.meta(&t);
        if album.trim().is_empty() {
            self.fs_rt.state = AnimState::Missing;
            return;
        }
        self.fs_rt.state = AnimState::Loading;
        let path = t.path.clone();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = crate::animcover::lookup(&artist, &album, &title).and_then(|i| crate::animcover::ensure_file(&artist, &album, &i));
            run(&tx, &ctx, move |a| {
                // the song may have changed while this was working
                if a.fs_rt.anim_track != path {
                    return;
                }
                a.fs_rt.state = match found {
                    Some(f) => AnimState::Ready(f),
                    None => AnimState::Missing,
                };
            });
        });
    }

    fn fs_recheck(&mut self) {
        if let Some(t) = self.queue.current.clone() {
            let (artist, _, album) = self.meta(&t);
            crate::animcover::forget(&artist, &album);
        }
        self.fs_rt.video = None;
        self.fs_rt.video_tex = None;
        self.fs_rt.state = AnimState::Idle;
    }

    fn fs_status(&self) -> String {
        if !self.ui.fs.use_animated {
            return "animated covers are switched off".into();
        }
        match &self.fs_rt.state {
            AnimState::Idle => "waiting for a song".into(),
            AnimState::Loading => "looking for an animated cover...".into(),
            AnimState::Missing => "no animated cover for this song (it needs an album tag, and ffmpeg installed)".into(),
            AnimState::Ready(_) => "playing the animated cover".into(),
        }
    }

    /// The animated cover, covering the whole window. False while there is none (yet).
    fn fs_paint_video(&mut self, ctx: &egui::Context, screen: Rect) -> bool {
        let new = match &self.fs_rt.video {
            Some(v) => v.slot.lock().ok().and_then(|mut s| s.take()),
            None => None,
        };
        let size = self.fs_rt.video.as_ref().map(|v| v.size);
        if let Some(img) = new {
            if let Some(t) = self.fs_rt.video_tex.as_mut() {
                t.set(img, egui::TextureOptions::LINEAR);
            } else {
                self.fs_rt.video_tex = Some(ctx.load_texture("fs_video", img, egui::TextureOptions::LINEAR));
            }
        }
        let (Some(tex), Some(sz)) = (self.fs_rt.video_tex.as_ref(), size) else { return false };
        let uv = super::skin::cover_uv(screen, sz[0] as f32, sz[1] as f32);
        ctx.layer_painter(LayerId::background()).image(tex.id(), screen, uv, Color32::WHITE);
        ctx.request_repaint_after(Duration::from_millis(16));
        true
    }

    /// The still album cover, blurred, covering the whole window.
    fn fs_paint_cover(&mut self, ctx: &egui::Context, screen: Rect) -> bool {
        if self.cover_image.is_none() {
            return false;
        }
        let blur = self.ui.fs.bg_blur;
        let key = format!("{}|{:.1}", self.cover_gen, blur);
        if self.fs_rt.cover_bg.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
            let Some(ci) = self.cover_image.as_ref() else { return false };
            let bytes: Vec<u8> = ci.pixels.iter().flat_map(|p| p.to_array()).collect();
            let Some(img) = image::RgbaImage::from_raw(ci.size[0] as u32, ci.size[1] as u32, bytes) else { return false };
            // a small copy is blurred (cheap) and stretched over the window, which looks just as soft
            let k = (192.0 / img.width().max(img.height()).max(1) as f32).min(1.0);
            let (w, h) = (((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1));
            let mut small = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
            let sigma = blur * k;
            if sigma > 0.3 {
                small = image::imageops::blur(&small, sigma);
            }
            let out = egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
            let tex = ctx.load_texture("fs_cover_bg", out, egui::TextureOptions::LINEAR);
            self.fs_rt.cover_bg = Some((key, tex));
        }
        let Some((_, tex)) = &self.fs_rt.cover_bg else { return false };
        let sz = tex.size();
        let uv = super::skin::cover_uv(screen, sz[0] as f32, sz[1] as f32);
        ctx.layer_painter(LayerId::background()).image(tex.id(), screen, uv, Color32::WHITE);
        true
    }

    /// A picture, gif or video chosen for the fullscreen player.
    fn fs_paint_custom(&mut self, ctx: &egui::Context, screen: Rect, path: &str) -> bool {
        let t = ctx.input(|i| i.time);
        let Some(a) = self.anim_fx(path, Fx::plain(1280, 0.0)) else { return false };
        let tex = a.at(t).id();
        let uv = super::skin::cover_uv(screen, a.size[0] as f32, a.size[1] as f32);
        let animated = a.animated();
        ctx.layer_painter(LayerId::background()).image(tex, screen, uv, Color32::WHITE);
        if animated {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        true
    }

    /// Paints the background. Returns true when a picture is behind everything (the text is then light).
    fn fs_background(&mut self, ctx: &egui::Context) -> bool {
        let r = self.fs_background_inner(ctx);
        let fs = &self.ui.fs;
        if fs.bg_border_alpha > 0.01 && fs.bg_border > 0.1 {
            let col = c(self.ui.accent);
            let col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (fs.bg_border_alpha.clamp(0.0, 1.0) * 255.0) as u8);
            let rect = ctx.screen_rect().shrink(fs.bg_border / 2.0);
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("fs_border")))
                .rect_stroke(rect, 0.0, egui::Stroke::new(fs.bg_border, col));
        }
        r
    }

    fn fs_background_inner(&mut self, ctx: &egui::Context) -> bool {
        let screen = ctx.screen_rect();
        let fs = self.ui.fs.clone();
        let painter = ctx.layer_painter(LayerId::background());
        let base = if fs.bg_mode == "color" { c(fs.bg_color) } else { c(self.ui.background) };
        painter.rect_filled(screen, 0.0, base);
        if fs.bg_mode == "color" {
            return false;
        }
        let dim = Color32::from_black_alpha((fs.bg_dim.clamp(0.0, 1.0) * 255.0) as u8);
        if matches!(fs.bg_mode.as_str(), "auto" | "cover") {
            // the animated cover wins, then the blurred cover; with neither, the normal background below
            if self.fs_paint_video(ctx, screen) {
                painter.rect_filled(screen, 0.0, dim);
                return true;
            }
            if self.fs_paint_cover(ctx, screen) {
                painter.rect_filled(screen, 0.0, dim);
                return true;
            }
        }
        if fs.bg_mode == "custom" && !fs.bg_path.is_empty() {
            if self.fs_paint_custom(ctx, screen, &fs.bg_path) {
                painter.rect_filled(screen, 0.0, dim);
                return true;
            }
            return false;
        }
        // your normal background (a picture, gif, video or the album cover, as set in the main window)
        self.draw_background(ctx);
        (self.ui.bg_cover && self.cover_image.is_some()) || !self.ui.bg_path.is_empty()
    }

    pub fn draw_fullscreen(&mut self, ctx: &egui::Context) {
        if self.edit_mode && !target_ok(&self.edit_target) {
            self.edit_target = Region::FsGlobal;
        }
        self.fs_anim_update(ctx);
        let image_bg = self.fs_background(ctx);
        let screen = ctx.screen_rect();
        self.reg(Region::FsBackground, screen);
        let fs = self.ui.fs.clone();
        let fg = if image_bg { Color32::WHITE } else { c(self.ui.text) };
        // only what is on this screen can be snapped to
        self.anchor_rects.clear();
        self.draw_stickers(ctx, false);
        if fs.show_bar {
            self.fs_bar(ctx, &fs);
        } else {
            self.fs_peek_bar(ctx, &fs);
        }
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            let rect = ui.max_rect();
            self.fs_content(ui, rect, &fs, fg);
        });
        self.draw_stickers(ctx, true);
        self.fs_corner(ctx);
    }

    fn fs_bar_frame(&self, fs: &FsLayout) -> egui::Frame {
        let p = c(self.ui.panel);
        let fill = Color32::from_rgba_unmultiplied(p.r(), p.g(), p.b(), (fs.bar_opacity.clamp(0.0, 1.0) * 255.0) as u8);
        egui::Frame::none().fill(fill).inner_margin(egui::Margin::symmetric(14.0, 8.0))
    }

    fn fs_bar_contents(&mut self, ui: &mut egui::Ui) {
        StripBuilder::new(ui)
            .size(Size::relative(0.28).at_least(160.0))
            .size(Size::remainder())
            .size(Size::relative(0.30).at_least(220.0))
            .horizontal(|mut strip| {
                strip.cell(|ui| self.fs_bar_left(ui));
                // the same controls and seek bar as the normal player bar, with the same icons
                strip.cell(|ui| self.bar_center(ui));
                strip.cell(|ui| self.fs_bar_right(ui));
            });
    }

    fn fs_bar(&mut self, ctx: &egui::Context, fs: &FsLayout) {
        let out = egui::TopBottomPanel::bottom("fs_bar")
            .exact_height(fs.bar_height)
            .frame(self.fs_bar_frame(fs))
            .show_separator_line(false)
            .show(ctx, |ui| self.fs_bar_contents(ui));
        self.anchor_rects.insert("player_bar".into(), out.response.rect);
        self.reg(Region::FsBar, out.response.rect);
    }

    /// The hidden player bar slides up over the page while the pointer is at the very bottom.
    fn fs_peek_bar(&mut self, ctx: &egui::Context, fs: &FsLayout) {
        let screen = ctx.screen_rect();
        let (pointer, down) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down()));
        // opens at the bottom edge, stays while the pointer is over it (or a slider is being dragged)
        let reach = if self.fs_rt.bar_peek { fs.bar_height + 4.0 } else { 6.0 };
        self.fs_rt.bar_peek = pointer.map_or(false, |p| p.y >= screen.bottom() - reach) || (self.fs_rt.bar_peek && down);
        let t = ctx.animate_bool_with_time(Id::new("fs_peek"), self.fs_rt.bar_peek, 0.18);
        if t <= 0.0 {
            return;
        }
        let frame = self.fs_bar_frame(fs);
        let out = egui::Area::new(Id::new("fs_peek_bar"))
            .order(Order::Middle)
            .constrain(false)
            .fixed_pos(pos2(screen.left(), screen.bottom() - fs.bar_height * t))
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    let size = vec2(screen.width() - 28.0, fs.bar_height - 16.0);
                    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(size);
                        self.fs_bar_contents(ui);
                    });
                });
            });
        self.anchor_rects.insert("player_bar".into(), out.response.rect);
        self.reg(Region::FsBar, out.response.rect);
    }

    fn fs_bar_left(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let Some(t) = self.queue.current.clone() else { return };
        let liked = self.playlists.is_liked(&t.path);
        ui.horizontal_centered(|ui| {
            ui.add_space(6.0);
            if self.icon_button(ui, "like", 32.0, if liked { accent } else { muted }).on_hover_text("like").clicked() {
                self.playlists.toggle_like(&t.path);
                self.playlists_dirty = true;
                self.data_version += 1;
            }
            let dc = self.settings.activity_enabled;
            if self.icon_button(ui, "discord", 28.0, if dc { accent } else { muted }).on_hover_text("toggle activity").clicked() {
                self.set_activity(!dc);
            }
        });
    }

    fn fs_bar_right(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let mut leave = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // the leave button is the last thing on the right, like the fullscreen button in the normal bar
            if self.icon_button(ui, "fullscreen_exit", 28.0, muted).on_hover_text("leave fullscreen").clicked() {
                leave = true;
            }
            ui.add_space(6.0);
            ui.spacing_mut().slider_width = 90.0;
            let mut vol = self.settings.volume;
            let slider = ui.add(egui::Slider::new(&mut vol, 0.0..=1.0).show_value(false));
            if slider.changed() {
                self.set_volume(vol);
            }
            let pct = ui.add_sized(
                [38.0, 18.0],
                egui::Label::new(RichText::new(format!("{}%", (self.settings.volume * 100.0).round() as i32)).small().color(muted)),
            );
            let icon = self.icon_button(ui, "volume", 26.0, muted);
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
            if self.ui.fs.show_lyrics {
                let on = !self.fs_rt.hide_lyrics;
                if self.icon_button(ui, "lyrics", 28.0, if on { accent } else { muted }).on_hover_text("lyrics").clicked() {
                    self.fs_rt.hide_lyrics = !self.fs_rt.hide_lyrics;
                }
            }
        });
        if leave {
            self.set_fs(false);
        }
    }

    /// The pencil and the leave button in the corner (the top bar is not shown in fullscreen).
    fn fs_corner(&mut self, ctx: &egui::Context) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let mut leave = false;
        egui::Area::new(Id::new("fs_corner"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_TOP, [-16.0, 12.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.icon_button(ui, "edit", 34.0, if self.edit_mode { accent } else { muted }).on_hover_text("customize").clicked() {
                        self.edit_mode = !self.edit_mode;
                    }
                    if self.icon_button(ui, "fullscreen_exit", 34.0, muted).on_hover_text("leave fullscreen (esc)").clicked() {
                        leave = true;
                    }
                });
            });
        if leave {
            self.set_fs(false);
        }
    }

    fn fs_content(&mut self, ui: &mut egui::Ui, rect: Rect, fs: &FsLayout, fg: Color32) {
        let Some(t) = self.queue.current.clone() else {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "nothing playing", FontId::proportional(22.0), fg.linear_multiply(0.6));
            return;
        };
        let area = rect.shrink(fs.margin.max(0.0));
        let lyrics_on = fs.show_lyrics && !self.fs_rt.hide_lyrics && self.lyrics.as_ref().map(|l| !l.lines.is_empty()).unwrap_or(false);
        let rows = text_rows(&t, fs);
        let geo = geometry(fs, area, lyrics_on, rows_height(&rows));

        if let Some(cr) = geo.cover {
            let r = fs.cover_round.clamp(0.0, cr.width() / 2.0);
            if fs.cover_shadow {
                let shadow = Shadow { offset: vec2(0.0, 10.0), blur: 40.0, spread: 0.0, color: Color32::from_black_alpha(140) };
                ui.painter().add(shadow.as_shape(cr, r));
            }
            match &self.cover {
                Some(tex) => {
                    egui::Image::new((tex.id(), cr.size())).rounding(r).paint_at(ui, cr);
                }
                None => {
                    ui.painter().rect_filled(cr, r, c(self.ui.surface));
                }
            }
            self.reg(Region::FsCover, cr);
        }

        if !rows.is_empty() {
            let (tx, tw) = (geo.text.left(), geo.text.width());
            let mut y = geo.text.top();
            for (text, size, bright) in &rows {
                let col = fg.linear_multiply(*bright);
                let mut job = egui::text::LayoutJob::single_section(text.clone(), egui::text::TextFormat::simple(FontId::proportional(*size), col));
                job.wrap.max_width = tw;
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                job.wrap.overflow_character = Some('…');
                let g = ui.fonts(|f| f.layout_job(job));
                let x = if geo.center_text { tx + (tw - g.size().x) / 2.0 } else { tx };
                let h = g.size().y;
                ui.painter().galley(pos2(x, y), g, col);
                y += h + 4.0;
            }
            self.reg(Region::FsText, Rect::from_min_size(pos2(tx, geo.text.top()), vec2(tw, (y - geo.text.top()).max(10.0))));
        }

        if let Some(lr) = geo.lyr {
            self.fs_lyrics(ui, lr, fs, fg);
        }
    }

    fn fs_lyrics(&mut self, ui: &mut egui::Ui, rect: Rect, fs: &FsLayout, fg: Color32) {
        self.reg(Region::FsLyrics, rect);
        // taken out for the time of drawing (no copy of every line); put back below
        let Some(l) = self.lyrics.take() else { return };
        let pos = self.position() + 0.05;
        let playing = !self.paused;
        let cur = if l.synced { l.lines.partition_point(|ln| ln.t <= pos).checked_sub(1) } else { None };
        if l.word_synced && playing {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        let size = fs.lyrics_size;
        let last = self.fs_rt.last_lyric;
        let mut seek_to: Option<f32> = None;
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
        cui.set_clip_rect(rect);
        let sid = egui::Id::new("fs_glide");
        let mut area = egui::ScrollArea::vertical()
            .id_salt("fs_lyrics")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(y) = super::right::glide(&cui, sid, last != cur) {
            area = area.vertical_scroll_offset(y);
        }
        let mut target = None;
        let out = area.show(&mut cui, |ui| {
                // where the scrolled content starts (the padding below is part of it)
                let top = ui.min_rect().top();
                // half a screen of room, so even the first and last line can sit in the middle
                ui.add_space(rect.height() * 0.5);
                // lines turn transparent towards the top and bottom edge
                let edge = (rect.height() * 0.24).max(1.0);
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(super::EDGE_FADE), (rect, edge)));
                let fade = |y: f32| super::edge_fade(rect, edge, y);
                for (i, line) in l.lines.iter().enumerate() {
                    if !l.synced {
                        let a = fade(ui.cursor().top() + size * 0.5);
                        ui.add(egui::Label::new(RichText::new(&line.text).size(size * 0.8).color(fg.linear_multiply(0.85 * a))));
                        ui.add_space(8.0);
                        continue;
                    }
                    let active = Some(i) == cur;
                    // lines get dimmer the further they are from the one being sung
                    let dist = cur.map(|c| (i as f32 - c as f32).abs()).unwrap_or(1.0);
                    let dim = (0.55 - dist * 0.06).max(0.22);
                    let dim = ui.ctx().animate_value_with_time(egui::Id::new(("fs_dim", i)), dim, 0.4);
                    let on = ui.ctx().animate_bool_with_time(egui::Id::new(("fs_on", i)), active, 0.4);
                    let a = fade(ui.cursor().top() + size * 0.6);
                    let r = ui
                        .scope(|ui| {
                            ui.set_opacity(a);
                            super::right::lyric_line(ui, line, pos, size, on, fg, fg.linear_multiply(dim), fg.linear_multiply(0.45))
                        })
                        .inner;
                    if active {
                        target = Some(r.rect.center().y - top - rect.height() / 2.0);
                    }
                    if r.clicked() {
                        seek_to = Some(line.t);
                    }
                    ui.add_space(size * 0.35);
                }
                ui.add_space(rect.height() * 0.5);
        });
        super::right::glide_store(&cui, sid, out.state.offset.y, out.content_size.y - out.inner_rect.height(), target);
        self.fs_rt.last_lyric = cur;
        self.lyrics = Some(l);
        if let Some(t) = seek_to {
            self.seek(t);
        }
    }

    /// The edit-mode panel for everything in the fullscreen player.
    pub(super) fn fs_inspector(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let status = self.fs_status();
        let mut pick_bg = false;
        let mut leave = false;
        let mut recheck = false;
        let mut reset = false;
        match self.edit_target.clone() {
            Region::FsBackground => {
                let open = &mut self.open_picker;
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("fullscreen background").strong());
                for (k, l) in [
                    ("auto", "automatic"),
                    ("cover", "blurred album cover"),
                    ("normal", "my normal background"),
                    ("custom", "a picture, gif or video"),
                    ("color", "one color"),
                ] {
                    ui.radio_value(&mut fs.bg_mode, k.to_string(), l);
                }
                let mode = fs.bg_mode.clone();
                match mode.as_str() {
                    "auto" => {
                        ui.label(
                            RichText::new("the animated album cover when there is one, else the blurred cover, and when the song has no cover your normal background.")
                                .small()
                                .color(muted),
                        );
                    }
                    "normal" => {
                        ui.label(RichText::new("the background from the main window (edit mode > background).").small().color(muted));
                    }
                    "custom" => {
                        ui.label(RichText::new(if fs.bg_path.is_empty() { "nothing chosen yet" } else { &fs.bg_path }).small().color(muted));
                        ui.horizontal(|ui| {
                            if ui.button("choose image, gif or video...").clicked() {
                                pick_bg = true;
                            }
                            if ui.button("remove").clicked() {
                                fs.bg_path.clear();
                            }
                        });
                    }
                    "color" => color_pick(ui, "fs_bg_color", "color", &mut fs.bg_color, open),
                    _ => {}
                }
                if matches!(mode.as_str(), "auto" | "cover") {
                    ui.separator();
                    ui.checkbox(&mut fs.use_animated, "animated cover");
                    ui.label(RichText::new(&status).small().color(muted));
                    if fs.use_animated {
                        if ui.button("check again for this song").clicked() {
                            recheck = true;
                        }
                        ui.add(egui::Slider::new(&mut fs.anim_blur, 0.0..=40.0).text("blur of the animated cover"));
                    }
                    ui.add(egui::Slider::new(&mut fs.bg_blur, 0.0..=60.0).text("blur of the still cover"));
                }
                ui.add(egui::Slider::new(&mut fs.bg_dim, 0.0..=0.9).text("darken"));
                ui.add(egui::Slider::new(&mut fs.bg_border, 0.0..=16.0).text("border width"));
                ui.add(egui::Slider::new(&mut fs.bg_border_alpha, 0.0..=1.0).text("border opacity"));
                ui.label(RichText::new("animated covers need ffmpeg.").small().color(muted));
            }
            Region::FsCover => {
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("album cover").strong());
                ui.checkbox(&mut fs.show_cover, "cover");
                ui.add(egui::Slider::new(&mut fs.cover_size, 120.0..=900.0).text("size"));
                ui.add(egui::Slider::new(&mut fs.cover_round, 0.0..=450.0).text("rounding"));
                ui.checkbox(&mut fs.cover_shadow, "shadow");
                ui.add(egui::Slider::new(&mut fs.off_cover[0], -600.0..=600.0).text("move right (px)"));
                ui.add(egui::Slider::new(&mut fs.off_cover[1], -600.0..=600.0).text("move down (px)"));
            }
            Region::FsText => {
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("song name, artist and album").strong());
                ui.checkbox(&mut fs.show_title, "song name");
                ui.checkbox(&mut fs.show_artist, "artist");
                ui.checkbox(&mut fs.show_album, "album");
                ui.add(egui::Slider::new(&mut fs.title_size, 12.0..=90.0).text("song name size"));
                ui.add(egui::Slider::new(&mut fs.artist_size, 10.0..=60.0).text("artist size"));
                ui.add(egui::Slider::new(&mut fs.off_text[0], -600.0..=600.0).text("move right (px)"));
                ui.add(egui::Slider::new(&mut fs.off_text[1], -600.0..=600.0).text("move down (px)"));
                ui.label(RichText::new("the font and text effects (shadow, outline) are the ones from global style.").small().color(muted));
            }
            Region::FsLyrics => {
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("lyrics").strong());
                ui.checkbox(&mut fs.show_lyrics, "lyrics");
                ui.add(egui::Slider::new(&mut fs.lyrics_size, 14.0..=80.0).text("size"));
                ui.add(egui::Slider::new(&mut fs.off_lyrics[0], -600.0..=600.0).text("move right (px)"));
                ui.add(egui::Slider::new(&mut fs.off_lyrics[1], -600.0..=600.0).text("move down (px)"));
                ui.label(RichText::new("lyrics come from the same places as the lyrics panel. a song without lyrics shows the cover in the middle.").small().color(muted));
            }
            Region::FsBar => {
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("player bar").strong());
                ui.checkbox(&mut fs.show_bar, "player bar");
                ui.add(egui::Slider::new(&mut fs.bar_height, 64.0..=160.0).text("height"));
                ui.add(egui::Slider::new(&mut fs.bar_opacity, 0.0..=1.0).text("opacity"));
                ui.label(
                    RichText::new("the buttons use the icons of your theme: click one in the bar to change it (it changes everywhere). the bar color is the one from global style.")
                        .small()
                        .color(muted),
                );
            }
            _ => {
                let fs = &mut self.ui.fs;
                ui.label(RichText::new("fullscreen player").strong());
                ui.label(
                    RichText::new("this layout is separate from the main window. click the cover, the song name, the lyrics, the player bar or the background to change them. icons, colors and fonts come from your theme.")
                        .small()
                        .color(muted),
                );
                ui.separator();
                ui.label("layout");
                for (k, l) in [("side", "cover on the left, lyrics on the right"), ("center", "cover on top, lyrics below"), ("lyrics", "big lyrics, small cover")] {
                    ui.radio_value(&mut fs.layout, k.to_string(), l);
                }
                ui.separator();
                ui.checkbox(&mut fs.show_cover, "album cover");
                ui.checkbox(&mut fs.show_title, "song name");
                ui.checkbox(&mut fs.show_artist, "artist");
                ui.checkbox(&mut fs.show_album, "album");
                ui.checkbox(&mut fs.show_lyrics, "lyrics");
                ui.checkbox(&mut fs.show_bar, "player bar");
                ui.separator();
                ui.checkbox(&mut fs.window_fullscreen, "also make the window itself fullscreen");
                ui.add(egui::Slider::new(&mut fs.margin, 0.0..=160.0).text("margin"));
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("reset this layout").clicked() {
                        reset = true;
                    }
                    if ui.button("leave fullscreen").clicked() {
                        leave = true;
                    }
                });
            }
        }
        if pick_bg {
            self.pick_then(Kind::Media, |a, p| {
                a.ui.fs.bg_path = p;
                a.theme_dirty = true;
            });
        }
        if reset {
            // the added elements are not part of the layout being reset
            let stickers = std::mem::take(&mut self.ui.fs.stickers);
            self.ui.fs = FsLayout::default();
            self.ui.fs.stickers = stickers;
        }
        if recheck {
            self.fs_recheck();
        }
        if leave {
            self.set_fs(false);
        }
    }
}

/// A colour swatch that opens the colour picker (no "from cover" option).
fn color_pick(ui: &mut egui::Ui, id: &str, label: &str, col: &mut [u8; 3], open: &mut Option<String>) {
    super::edit::color_row(ui, id, label, col, open, super::edit::Follow::None);
}
