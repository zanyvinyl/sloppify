//! The editor: one window with a list of pages, the settings of the chosen page, undo and redo.
//! What is clicked in the app itself (and the elements on top of it) is handled in `edit.rs`.
use super::controls::{self as ctl, choice, color, group, hint, icon_button, page_tab, pill, slide, toggle, Follow, Picked, muted, text};
use super::edit::label_of;
use crate::app::{App, Region};
use crate::config::{Glow, Sticker, UiProfile};
use crate::dialog::Kind;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Id, Key, LayerId, Layout, Modifiers, Order, Pos2, Rect, RichText, Sense, Ui, Vec2};

const SMALLEST: Vec2 = vec2(420.0, 300.0);
const HEADER: f32 = 46.0;
const FOOTER: f32 = 46.0;
const LIST: f32 = 128.0;
/// how many steps can be undone
const STEPS: usize = 100;

/// What the editor remembers while the app runs (nothing here is saved).
pub struct Editor {
    /// where its corner is; None: at the right edge
    at: Option<Pos2>,
    size: Vec2,
    /// the width of the window it was placed in
    screen: f32,
    collapsed: bool,
    history: History,
}

impl Default for Editor {
    fn default() -> Self {
        Self { at: None, size: vec2(490.0, 660.0), screen: 0.0, collapsed: false, history: History::default() }
    }
}

impl Editor {
    /// Customizing is over: the steps are forgotten.
    pub fn finish(&mut self) {
        if self.history.current.is_some() {
            self.history = History::default();
        }
    }
}

/// The looks before and after the current one.
#[derive(Default)]
struct History {
    past: Vec<UiProfile>,
    current: Option<UiProfile>,
    future: Vec<UiProfile>,
}

/// Whether two looks are the same to the user: the name does not count, and neither does the fraction of a pixel
/// that the panels round their widths by.
fn same(a: &UiProfile, b: &UiProfile) -> bool {
    if a == b {
        return true;
    }
    let mut b = b.clone();
    b.name.clone_from(&a.name);
    for (x, y) in [
        (a.sidebar_width, &mut b.sidebar_width),
        (a.right_panel_width, &mut b.right_panel_width),
        (a.queue_width, &mut b.queue_width),
        (a.lyrics_width, &mut b.lyrics_width),
        (a.info_width, &mut b.info_width),
        (a.topbar_height, &mut b.topbar_height),
    ] {
        if (x - *y).abs() < 1.0 {
            *y = x;
        }
    }
    *a == b
}

impl History {
    /// Notes a finished change.
    fn note(&mut self, now: &UiProfile) {
        match &self.current {
            Some(c) if same(c, now) => {}
            Some(_) => {
                self.past.extend(self.current.replace(now.clone()));
                self.future.clear();
                if self.past.len() > STEPS {
                    self.past.remove(0);
                }
            }
            None => self.current = Some(now.clone()),
        }
    }

    fn undo(&mut self, now: &UiProfile) -> Option<UiProfile> {
        self.note(now);
        let to = self.past.pop()?;
        self.future.extend(self.current.replace(to.clone()));
        Some(to)
    }

    fn redo(&mut self, now: &UiProfile) -> Option<UiProfile> {
        self.note(now);
        let to = self.future.pop()?;
        self.past.extend(self.current.replace(to.clone()));
        Some(to)
    }
}

/// The pages: (what they edit, icon, name).
const LOOK: [(Region, &str, &str); 6] = [
    (Region::Global, "palette", "colors"),
    (Region::Buttons, "button", "buttons"),
    (Region::Text, "type", "text"),
    (Region::Background, "image", "background"),
    (Region::AllIcons, "star", "icons"),
    (Region::Stickers, "shapes", "elements"),
];
const PARTS: [(Region, &str, &str); 6] = [
    (Region::TopBar, "top", "top bar"),
    (Region::Sidebar, "left", "sidebar"),
    (Region::Main, "list", "main area"),
    (Region::RightPanel, "right", "panels"),
    (Region::PlayerBar, "bottom", "player bar"),
    (Region::SeekBar, "sliders", "seek bar"),
];
const FULLSCREEN: [(Region, &str, &str); 9] = [
    (Region::FsGlobal, "layout", "layout"),
    (Region::FsBackground, "image", "background"),
    (Region::FsCover, "cover", "cover"),
    (Region::FsText, "type", "song name"),
    (Region::FsLyrics, "lyrics", "lyrics"),
    (Region::FsBar, "bottom", "player bar"),
    (Region::SeekBar, "sliders", "seek bar"),
    (Region::AllIcons, "star", "icons"),
    (Region::Stickers, "shapes", "elements"),
];

/// The page something is edited on.
fn page_of(r: &Region) -> Region {
    match r {
        Region::Icon(_) => Region::AllIcons,
        Region::QueuePanel | Region::LyricsPanel | Region::InfoPanel => Region::RightPanel,
        r => r.clone(),
    }
}

/// The switch, size, strength and colour of a glow.
fn glow(ui: &mut Ui, id: &str, label: &str, g: &mut Glow, open: &mut Option<String>) {
    let d = Glow::default();
    toggle(ui, label, &mut g.on);
    if g.on {
        slide(ui, "size", &mut g.radius, 2.0..=60.0, d.radius);
        slide(ui, "strength", &mut g.strength, 0.1..=1.0, d.strength);
        color(ui, &format!("{id}_glow"), "color", &mut g.color, open, Follow::Flag(&mut g.from_cover));
    }
}

impl App {
    /// Everything that has to follow when the look was changed.
    fn look_changed(&mut self, before: &UiProfile) {
        self.theme_dirty = true;
        if self.ui.show_right_panel != before.show_right_panel {
            self.right_open = self.ui.show_right_panel;
        }
        let sizes = |p: &UiProfile| [p.sidebar_width, p.right_panel_width, p.queue_width, p.lyrics_width, p.info_width, p.topbar_height];
        if sizes(&self.ui) != sizes(before) {
            self.force_panel_width = true;
        }
        if self.ui.split_panels != before.split_panels {
            let on = self.ui.split_panels;
            self.ui.split_panels = before.split_panels;
            self.set_split(on);
        }
    }

    /// Goes one step back or forward.
    fn step(&mut self, back: bool) {
        let now = self.ui_for_save();
        let history = &mut self.editor.history;
        let Some(mut to) = (if back { history.undo(&now) } else { history.redo(&now) }) else { return };
        to.name = now.name;
        let before = std::mem::replace(&mut self.ui, to);
        self.color_base.clear();
        self.drag_sticker = None;
        let kept = self.sel_sticker.filter(|id| self.stickers().iter().any(|s| s.id == *id));
        self.sel_sticker = kept;
        self.look_changed(&before);
    }

    fn editor_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let both = Modifiers::COMMAND | Modifiers::SHIFT;
        // (the longer combination first, or it would count as the shorter one)
        let (redo, undo) = ctx.input_mut(|i| (i.consume_key(both, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y), i.consume_key(Modifiers::COMMAND, Key::Z)));
        if undo || redo {
            self.step(undo);
        }
        let Some(id) = self.sel_sticker.filter(|_| self.edit_target == Region::Stickers) else { return };
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            self.stickers_mut().retain(|s| s.id != id);
            self.sel_sticker = None;
            return;
        }
        let by = ctx.input_mut(|i| {
            let mut by = Vec2::ZERO;
            for (key, x, y) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
                if i.consume_key(Modifiers::SHIFT, key) {
                    by += vec2(x, y) * 10.0;
                } else if i.consume_key(Modifiers::NONE, key) {
                    by += vec2(x, y);
                }
            }
            by
        });
        if by != Vec2::ZERO {
            if let Some(s) = self.stickers_mut().iter_mut().find(|s| s.id == id) {
                s.off_x += by.x;
                s.off_y += by.y;
            }
        }
    }

    pub(super) fn draw_editor(&mut self, ctx: &egui::Context) {
        self.editor_keys(ctx);
        // the panels are one page or three, depending on whether they are separate
        self.edit_target = match (&self.edit_target, self.ui.split_panels) {
            (Region::RightPanel, true) => Region::QueuePanel,
            (Region::QueuePanel | Region::LyricsPanel | Region::InfoPanel, false) => Region::RightPanel,
            (r, _) => r.clone(),
        };
        let now = self.ui_for_save();
        let resting = !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input();
        if resting || self.editor.history.current.is_none() {
            self.editor.history.note(&now);
        }
        let saved = self.profiles.iter().find(|p| p.name == self.ui.name).is_some_and(|p| same(p, &now));

        let screen = ctx.screen_rect();
        let room = (screen.size() - vec2(16.0, 16.0)).max(vec2(200.0, 100.0));
        let mut size = self.editor.size.min(room);
        if self.editor.collapsed {
            size.y = HEADER;
        }
        let mut at = self.editor.at.unwrap_or(pos2(screen.right() - size.x - 14.0, screen.top() + 62.0));
        // it keeps its distance to the right edge when the window changes its size (or goes fullscreen)
        if self.editor.at.is_some() && at.x + size.x / 2.0 > self.editor.screen / 2.0 {
            at.x += screen.width() - self.editor.screen;
        }
        self.editor.screen = screen.width();
        // the same background as the app, and it changes along while the colour is being picked
        ctl::follow_theme(self.ui.background, self.ui.text, self.ui.muted);
        let accent = ctl::accent(self.ui.accent);
        let before = self.ui.clone();
        // above the elements that are in front of everything, but below hints
        let area = egui::Area::new(Id::new("editor"))
            .order(Order::Foreground)
            .movable(true)
            .current_pos(at)
            .show(ctx, |ui| {
                ctl::dress(ui, accent);
                let shadow = egui::Shadow { offset: vec2(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(130) };
                egui::Frame::none().fill(ctl::bg()).rounding(12.0).stroke(egui::Stroke::new(1.0_f32, ctl::line())).shadow(shadow).show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
                    self.editor_header(&mut part(ui, head.shrink2(vec2(12.0, 8.0)), true), !saved);
                    if self.editor.collapsed {
                        return;
                    }
                    let line = egui::Stroke::new(1.0_f32, ctl::line());
                    ui.painter().hline(rect.x_range(), head.bottom(), line);
                    let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - FOOTER), rect.max);
                    ui.painter().hline(rect.x_range(), foot.top(), line);
                    let body = Rect::from_min_max(head.left_bottom(), foot.right_top());
                    // only the header and footer move the window
                    ui.interact(body, Id::new("editor_body"), Sense::click_and_drag());

                    let list = Rect::from_min_size(body.min, vec2(LIST, body.height()));
                    ui.painter().vline(list.right(), body.y_range(), line);
                    egui::ScrollArea::vertical().id_salt("editor_pages").show(&mut part(ui, list.shrink(8.0), false), |ui| self.editor_pages(ui));

                    let page = Rect::from_min_max(pos2(list.right() + 1.0, body.top() + 1.0), body.max);
                    let mut page = part(ui, page, false);
                    egui::ScrollArea::vertical().id_salt(("editor_page", label_of(&page_of(&self.edit_target)))).auto_shrink(false).show(&mut page, |ui| {
                        egui::Frame::none().inner_margin(egui::Margin { left: 12.0, right: 14.0, top: 10.0, bottom: 12.0 }).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.editor_page(ui);
                        });
                    });
                    self.editor_footer(&mut part(ui, foot.shrink2(vec2(12.0, 8.0)), true), !saved);

                    // the corner to resize it with
                    let corner = Rect::from_min_max(rect.max - vec2(18.0, 18.0), rect.max);
                    let grip = ui.interact(corner, Id::new("editor_grip"), Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe);
                    if let (true, Some(p)) = (grip.dragged(), grip.interact_pointer_pos()) {
                        self.editor.size = (p - rect.min + vec2(5.0, 5.0)).clamp(SMALLEST.min(room), room);
                    }
                    let stroke = egui::Stroke::new(1.5_f32, if grip.hovered() || grip.dragged() { text() } else { muted() });
                    for d in [5.0, 9.0] {
                        ui.painter().line_segment([rect.max - vec2(d + 4.0, 5.0), rect.max - vec2(5.0, d + 4.0)], stroke);
                    }
                });
            });
        ctx.move_to_top(area.response.layer_id);
        self.editor.at = Some(area.response.rect.min);
        if self.ui != before {
            self.look_changed(&before);
        }
    }

    /// The layer the editor is drawn on.
    pub(super) fn editor_layer() -> LayerId {
        LayerId::new(Order::Foreground, Id::new("editor"))
    }

    fn editor_header(&mut self, ui: &mut Ui, unsaved: bool) {
        ui.label(RichText::new("customize").heading().strong());
        let name = if self.ui.name.is_empty() { "unnamed" } else { &self.ui.name };
        let note = if unsaved { format!("{name}, not saved") } else { name.to_string() };
        let room = ui.available_width() - 178.0;
        if room > 40.0 {
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(note).small().color(muted())).truncate());
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let fill = ui.visuals().selection.bg_fill;
            if ui.add(egui::Button::new(RichText::new("done").strong().color(ctl::ink(fill))).fill(fill)).clicked() {
                self.edit_mode = false;
                self.open_picker = None;
            }
            let (icon, tip) = if self.editor.collapsed { ("down", "show the settings") } else { ("up", "hide the settings") };
            if icon_button(ui, icon, 28.0, true, tip).clicked() {
                self.editor.collapsed = !self.editor.collapsed;
            }
            let h = &self.editor.history;
            let (back, forward) = (!h.past.is_empty(), !h.future.is_empty());
            if icon_button(ui, "redo", 28.0, forward, "redo (ctrl + shift + Z)").clicked() {
                self.step(false);
            }
            if icon_button(ui, "undo", 28.0, back, "undo (ctrl + Z)").clicked() {
                self.step(true);
            }
        });
    }

    fn editor_pages(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let page = page_of(&self.edit_target);
        let mut go = None;
        let mut list = |ui: &mut Ui, title: &str, pages: &[(Region, &str, &str)]| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).small().color(muted()));
            for (target, icon, label) in pages {
                if page_tab(ui, page == *target, icon, label) {
                    go = Some(target.clone());
                }
            }
            ui.add_space(4.0);
        };
        if self.fs_open {
            list(ui, "fullscreen", &FULLSCREEN);
        } else {
            list(ui, "look", &LOOK);
            list(ui, "parts", &PARTS);
        }
        if let Some(target) = go {
            self.edit_target = target;
            self.open_picker = None;
        }
        ui.add_space(4.0);
        hint(ui, "or click anything in the app to edit it");
        if self.fs_open {
            ui.add_space(6.0);
            if ui.button(RichText::new("leave fullscreen").small()).clicked() {
                self.set_fs(false);
            }
        }
    }

    fn editor_footer(&mut self, ui: &mut Ui, unsaved: bool) {
        ui.label(RichText::new("profile").color(muted()));
        ui.add(egui::TextEdit::singleline(&mut self.profile_name).id(Id::new("editor_profile")).hint_text("name").desired_width(150.0).margin(vec2(8.0, 5.0)));
        let new = !self.profiles.iter().any(|p| p.name == self.profile_name.trim());
        if pill(ui, unsaved || new, if new { "save as new" } else { "save" }).clicked() {
            self.save_profile();
        }
        let name = self.ui.name.clone();
        if unsaved && self.profiles.iter().any(|p| p.name == name) && ui.button("revert").on_hover_text("go back to the saved profile").clicked() {
            self.load_profile(&name);
        }
    }

    fn editor_page(&mut self, ui: &mut Ui) {
        let title = LOOK.iter().chain(&PARTS).chain(&FULLSCREEN).find(|p| p.0 == page_of(&self.edit_target)).map(|p| p.2).unwrap_or("customize");
        ui.label(RichText::new(title).heading().strong());
        ui.add_space(2.0);
        let d = UiProfile::default();
        match self.edit_target.clone() {
            Region::Global => self.page_colors(ui, &d),
            Region::Buttons => self.page_buttons(ui, &d),
            Region::Text => self.page_text(ui, &d),
            Region::Background => self.page_background(ui, &d),
            Region::Stickers => self.page_elements(ui),
            Region::AllIcons => self.page_icons(ui, &d, None),
            Region::Icon(name) => self.page_icons(ui, &d, Some(name)),
            Region::TopBar => group(ui, "size", |ui| {
                slide(ui, "height", &mut self.ui.topbar_height, 34.0..=130.0, d.topbar_height);
                slide(ui, "icon size", &mut self.ui.topbar_icon, 20.0..=90.0, d.topbar_icon);
            }),
            Region::Sidebar => self.page_sidebar(ui, &d),
            Region::Main => self.page_main(ui, &d),
            Region::PlayerBar => self.page_bar(ui, &d),
            Region::SeekBar => self.page_seek(ui, &d),
            Region::RightPanel | Region::QueuePanel | Region::LyricsPanel | Region::InfoPanel => self.page_panels(ui, &d),
            Region::FsGlobal | Region::FsBackground | Region::FsCover | Region::FsText | Region::FsLyrics | Region::FsBar => self.fs_page(ui),
        }
    }

    fn page_colors(&mut self, ui: &mut Ui, d: &UiProfile) {
        let open = &mut self.open_picker;
        let p = &mut self.ui;
        group(ui, "theme", |ui| {
            for (key, label, col) in [
                ("accent", "accent", &mut p.accent),
                ("background", "background", &mut p.background),
                ("panel", "panels", &mut p.panel),
                ("surface", "surfaces", &mut p.surface),
                ("text", "text", &mut p.text),
                ("muted", "quiet text", &mut p.muted),
            ] {
                color(ui, key, label, col, open, Follow::Key(&mut p.cover_colors, key));
            }
        });
        group(ui, "album cover", |ui| {
            toggle(ui, "highlights follow the cover", &mut p.dynamic_color);
            toggle(ui, "icons follow the cover", &mut p.dynamic_accent);
        });
        group(ui, "see-through", |ui| slide(ui, "panel opacity", &mut p.panel_opacity, 0.0..=1.0, d.panel_opacity));
    }

    fn page_buttons(&mut self, ui: &mut Ui, d: &UiProfile) {
        let p = &mut self.ui;
        let (mut all, mut play) = (Picked::Nothing, Picked::Nothing);
        group(ui, "style", |ui| {
            let styles = ["default", "flat", "outline", "soft", "pill"].map(|k| (k.to_string(), k));
            choice(ui, "", &mut p.button_style, &styles);
            slide(ui, "opacity", &mut p.button_opacity, 0.0..=1.0, d.button_opacity);
            all = ctl::file(ui, "picture", &p.button_image, "none");
        });
        group(ui, "play button", |ui| {
            let shapes = ["circle", "rounded", "square"].map(|k| (k.to_string(), k));
            choice(ui, "", &mut p.play_shape, &shapes);
            play = ctl::file(ui, "picture", &p.play_image, "none");
        });
        group(ui, "shape", |ui| {
            slide(ui, "rounded corners", &mut p.rounding, 0.0..=20.0, d.rounding);
            slide(ui, "spacing", &mut p.spacing, 2.0..=14.0, d.spacing);
        });
        group(ui, "animation", |ui| {
            let a = &mut p.anim;
            toggle(ui, "animate buttons", &mut a.enabled);
            if a.enabled {
                slide(ui, "size on hover", &mut a.hover_scale, 0.8..=1.5, d.anim.hover_scale);
                slide(ui, "size when pressed", &mut a.press_scale, 0.5..=1.2, d.anim.press_scale);
                slide(ui, "length (ms)", &mut a.speed_ms, 10.0..=500.0, d.anim.speed_ms);
            }
        });
        match all {
            Picked::Choose => self.pick_then(Kind::Image, |a, p| {
                a.ui.button_image = p;
                a.theme_dirty = true;
            }),
            Picked::Clear => self.ui.button_image.clear(),
            Picked::Nothing => {}
        }
        match play {
            Picked::Choose => self.pick_then(Kind::Image, |a, p| a.ui.play_image = p),
            Picked::Clear => self.ui.play_image.clear(),
            Picked::Nothing => {}
        }
    }

    fn page_text(&mut self, ui: &mut Ui, d: &UiProfile) {
        group(ui, "", |ui| {
            self.font_picker(ui);
            slide(ui, "size", &mut self.ui.font_size, 10.0..=22.0, d.font_size);
        });
        let open = &mut self.open_picker;
        let p = &mut self.ui;
        let (fx, d) = (&mut p.text_fx, &d.text_fx);
        group(ui, "", |ui| {
            toggle(ui, "shadow", &mut fx.shadow);
            if fx.shadow {
                color(ui, "shadow_color", "color", &mut fx.shadow_color, open, Follow::Key(&mut p.cover_colors, "shadow_color"));
                slide(ui, "opacity", &mut fx.shadow_alpha, 0.0..=1.0, d.shadow_alpha);
                slide(ui, "to the right", &mut fx.shadow_dx, -6.0..=6.0, d.shadow_dx);
                slide(ui, "down", &mut fx.shadow_dy, -6.0..=6.0, d.shadow_dy);
            }
        });
        group(ui, "", |ui| {
            toggle(ui, "outline", &mut fx.outline);
            if fx.outline {
                color(ui, "outline_color", "color", &mut fx.outline_color, open, Follow::Key(&mut p.cover_colors, "outline_color"));
                slide(ui, "width", &mut fx.outline_width, 0.3..=3.0, d.outline_width);
                slide(ui, "opacity", &mut fx.outline_alpha, 0.0..=1.0, d.outline_alpha);
            }
        });
    }

    fn page_background(&mut self, ui: &mut Ui, d: &UiProfile) {
        let p = &mut self.ui;
        let mut picked = Picked::Nothing;
        group(ui, "picture", |ui| {
            toggle(ui, "use the album cover", &mut p.bg_cover);
            picked = ctl::file(ui, "file", &p.bg_path, "none");
            hint(ui, "an image, gif or video. videos need ffmpeg and play as a small loop of their first 15 seconds.");
        });
        group(ui, "effects", |ui| {
            slide(ui, "blur", &mut p.bg_blur, 0.0..=40.0, d.bg_blur);
            slide(ui, "darken", &mut p.bg_dim, 0.0..=0.9, d.bg_dim);
            slide(ui, "pixel art", &mut p.bg_pixel, 0.0..=40.0, d.bg_pixel);
            if p.bg_pixel > 1.0 {
                slide(ui, "colors (0 = all)", &mut p.bg_pixel_colors, 0..=64, d.bg_pixel_colors);
            }
        });
        group(ui, "panels", |ui| {
            slide(ui, "opacity", &mut p.panel_opacity, 0.0..=1.0, d.panel_opacity);
            hint(ui, "lower it to let the background show through.");
        });
        match picked {
            Picked::Choose => self.pick_then(Kind::Media, |a, p| {
                a.ui.bg_path = p;
                a.theme_dirty = true;
            }),
            Picked::Clear => self.ui.bg_path.clear(),
            Picked::Nothing => {}
        }
    }

    fn page_sidebar(&mut self, ui: &mut Ui, d: &UiProfile) {
        let open = &mut self.open_picker;
        let p = &mut self.ui;
        group(ui, "", |ui| {
            toggle(ui, "show the sidebar", &mut p.show_sidebar);
            toggle(ui, "on the right side", &mut p.sidebar_right);
            toggle(ui, "show playlists", &mut p.show_playlists_in_sidebar);
        });
        group(ui, "size", |ui| {
            slide(ui, "width", &mut p.sidebar_width, 0.0..=400.0, d.sidebar_width);
            slide(ui, "playlist pictures", &mut p.sidebar_cover, 16.0..=64.0, d.sidebar_cover);
            hint(ui, "a narrow sidebar shows only the pictures.");
        });
        group(ui, "color", |ui| {
            color(ui, "sb_color", "panels", &mut p.panel, open, Follow::Key(&mut p.cover_colors, "panel"));
            let names = [("", "automatic"), ("accent", "accent"), ("surface", "surface"), ("text", "text"), ("muted", "quiet text"), ("cover", "album cover")].map(|(k, l)| (k.to_string(), l));
            choice(ui, "selected tab", &mut p.nav_highlight, &names);
        });
    }

    fn page_main(&mut self, ui: &mut Ui, d: &UiProfile) {
        let open = &mut self.open_picker;
        let p = &mut self.ui;
        group(ui, "song list", |ui| {
            slide(ui, "row height", &mut p.row_height, 22.0..=72.0, d.row_height);
            toggle(ui, "covers", &mut p.show_row_covers);
            if p.show_row_covers {
                slide(ui, "cover size (0 = auto)", &mut p.row_cover, 0.0..=90.0, d.row_cover);
            }
            toggle(ui, "track numbers", &mut p.show_track_numbers);
            toggle(ui, "album column", &mut p.show_album_column);
            toggle(ui, "duration column", &mut p.show_duration_column);
        });
        group(ui, "albums", |ui| slide(ui, "tile size", &mut p.album_tile_size, 100.0..=280.0, d.album_tile_size));
        group(ui, "color", |ui| {
            color(ui, "main_bg", "background", &mut p.background, open, Follow::Key(&mut p.cover_colors, "background"));
            toggle(ui, "playlist color across the whole top", &mut p.playlist_fade_full);
        });
        group(ui, "switching tabs", |ui| {
            toggle(ui, "fade", &mut p.view_fade);
            if p.view_fade {
                slide(ui, "length (ms)", &mut p.view_fade_ms, 60.0..=600.0, d.view_fade_ms);
            }
        });
    }

    fn page_bar(&mut self, ui: &mut Ui, d: &UiProfile) {
        let open = &mut self.open_picker;
        let p = &mut self.ui;
        group(ui, "", |ui| {
            slide(ui, "height", &mut p.bar_height, 64.0..=140.0, d.bar_height);
            color(ui, "pb_color", "panels", &mut p.panel, open, Follow::Key(&mut p.cover_colors, "panel"));
        });
        group(ui, "album cover", |ui| {
            toggle(ui, "show", &mut p.show_cover_in_bar);
            if p.show_cover_in_bar {
                slide(ui, "size", &mut p.cover_size, 32.0..=100.0, d.cover_size);
                toggle(ui, "round", &mut p.bar_cover_round);
                slide(ui, "spin (degrees / s)", &mut p.bar_cover_spin, -180.0..=180.0, d.bar_cover_spin);
            }
        });
        group(ui, "glow", |ui| {
            for (key, label) in [("bar_cover", "album cover"), ("play", "play button"), ("title", "song title"), ("artist", "artist")] {
                // (only stored once it was changed, so looking at this page changes nothing)
                let old = p.glow.get(key).cloned().unwrap_or_default();
                let mut g = old.clone();
                glow(ui, &format!("pg_{key}"), label, &mut g, open);
                if g != old {
                    p.glow.insert(key.to_string(), g);
                }
            }
        });
    }

    fn page_seek(&mut self, ui: &mut Ui, d: &UiProfile) {
        let open = &mut self.open_picker;
        let (k, d) = (&mut self.ui.knob, &d.knob);
        group(ui, "", |ui| {
            toggle(ui, "show the song's waveform", &mut k.wave);
            if k.wave {
                slide(ui, "height", &mut k.wave_height, 12.0..=60.0, d.wave_height);
            } else {
                slide(ui, "thickness", &mut k.thickness, 2.0..=14.0, d.thickness);
            }
        });
        if k.wave {
            return;
        }
        group(ui, "dot", |ui| {
            choice(ui, "", &mut k.show, &[(0, "on hover"), (1, "always"), (2, "never")]);
            if k.show == 2 {
                return;
            }
            choice(ui, "shape", &mut k.shape, &[(0, "circle"), (1, "square"), (2, "diamond"), (3, "pill")]);
            slide(ui, "size", &mut k.size, 2.0..=16.0, d.size);
            let mut own = k.color.is_some();
            if toggle(ui, "own color", &mut own).changed() {
                k.color = own.then_some([255, 255, 255]);
            }
            if let Some(col) = k.color.as_mut() {
                color(ui, "knob_color", "color", col, open, Follow::None);
            }
            slide(ui, "outline", &mut k.outline, 0.0..=4.0, d.outline);
            if k.outline > 0.0 {
                color(ui, "knob_outline", "outline color", &mut k.outline_color, open, Follow::None);
            }
        });
    }

    fn page_panels(&mut self, ui: &mut Ui, d: &UiProfile) {
        let p = &mut self.ui;
        group(ui, "", |ui| {
            toggle(ui, "separate panels", &mut p.split_panels);
            hint(ui, "the queue, the lyrics and the song info: together in one panel with tabs, or each in its own.");
        });
        let which = match self.edit_target {
            Region::QueuePanel => 0,
            Region::LyricsPanel => 1,
            Region::InfoPanel => 2,
            _ => {
                group(ui, "", |ui| {
                    toggle(ui, "open when the app starts", &mut p.show_right_panel);
                    slide(ui, "width", &mut p.right_panel_width, 140.0..=560.0, d.right_panel_width);
                    slide(ui, "queue covers", &mut p.queue_cover, 20.0..=90.0, d.queue_cover);
                });
                return;
            }
        };
        let mut left = p.panel_sides[which];
        group(ui, "", |ui| {
            choice(ui, "", &mut self.edit_target, &[(Region::QueuePanel, "queue"), (Region::LyricsPanel, "lyrics"), (Region::InfoPanel, "info")]);
            let (width, usual) = match which {
                0 => (&mut p.queue_width, d.queue_width),
                1 => (&mut p.lyrics_width, d.lyrics_width),
                _ => (&mut p.info_width, d.info_width),
            };
            slide(ui, "width", width, 140.0..=560.0, usual);
            if which == 0 {
                slide(ui, "covers", &mut p.queue_cover, 20.0..=90.0, d.queue_cover);
            }
            choice(ui, "side", &mut left, &[(true, "left"), (false, "right")]);
        });
        if left != p.panel_sides[which] {
            self.set_column_side(which, left);
        }
    }

    fn page_icons(&mut self, ui: &mut Ui, d: &UiProfile, chosen: Option<String>) {
        if let Some(name) = &chosen {
            let own = self.ui.icons.get(name).cloned().unwrap_or_default();
            let mut picked = Picked::Nothing;
            group(ui, &name.replace('_', " "), |ui| {
                picked = ctl::file(ui, "picture", &own, "built in");
                hint(ui, "any image or gif can take the place of this icon.");
            });
            match picked {
                Picked::Choose => {
                    let name = name.clone();
                    self.pick_then(Kind::Image, move |a, p| {
                        a.ui.icons.insert(name, p);
                        a.theme_dirty = true;
                    });
                }
                Picked::Clear => {
                    self.ui.icons.remove(name);
                }
                Picked::Nothing => {}
            }
        }
        group(ui, "style", |ui| {
            let accent = ui.visuals().selection.bg_fill;
            let across = super::ICON_PACKS.len() as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let width = (ui.available_width() - 6.0 * (across - 1.0)) / across;
                for (key, label) in super::ICON_PACKS {
                    let on = self.ui.icon_pack == key;
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
                    let fill = ui.style().interact(&resp).bg_fill;
                    let ring = if on { egui::Stroke::new(2.0_f32, accent) } else { egui::Stroke::NONE };
                    ui.painter().rect(rect, 7.0, fill, ring);
                    for (i, name) in ["play", "settings"].into_iter().enumerate() {
                        let at = pos2(rect.center().x + (i as f32 - 0.5) * 21.0, rect.top() + 19.0);
                        super::icons::paint_in(ui.painter(), key, name, at, 7.5, text());
                    }
                    ui.painter().text(pos2(rect.center().x, rect.bottom() - 5.0), Align2::CENTER_BOTTOM, label, FontId::proportional(11.0), if on { text() } else { muted() });
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.ui.icon_pack = key.to_string();
                    }
                }
            });
            slide(ui, "size", &mut self.ui.icon_scale, 0.6..=1.6, d.icon_scale);
            slide(ui, "opacity when off", &mut self.ui.icon_inactive_alpha, 0.0..=1.0, d.icon_inactive_alpha);
        });
        group(ui, "your own pictures", |ui| {
            let time = ui.input(|i| i.time);
            let accent = ui.visuals().selection.bg_fill;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for name in super::ICON_NAMES {
                    let (rect, resp) = ui.allocate_exact_size(vec2(35.0, 35.0), Sense::click());
                    let fill = ui.style().interact(&resp).bg_fill;
                    let ring = if chosen.as_deref() == Some(name) { egui::Stroke::new(2.0_f32, accent) } else { egui::Stroke::NONE };
                    ui.painter().rect(rect, 7.0, fill, ring);
                    let own = self.ui.icons.get(name).cloned();
                    match own.and_then(|p| self.anim(&p, 128, 0.0)).map(|a| (a.at(time).id(), a.size)) {
                        Some((id, [w, h])) => {
                            let fit = 25.0 / w.max(h).max(1) as f32;
                            let size = vec2(w as f32 * fit, h as f32 * fit);
                            egui::Image::new((id, size)).paint_at(ui, Rect::from_center_size(rect.center(), size));
                        }
                        None => super::icons::paint_icon(ui.painter(), name, rect.center(), 8.5, text()),
                    }
                    if resp.on_hover_text(name.replace('_', " ")).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.edit_target = Region::Icon(name.to_string());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("import pack...").on_hover_text("a .zico file").clicked() {
                    self.pick_then(Kind::IconPack, |a, p| a.import_icon_pack(&p));
                }
                if ui.button("export pack...").clicked() {
                    let (style, icons) = (self.ui.icon_pack.clone(), self.ui.icons.clone());
                    self.pick_then(Kind::SaveIconPack, move |a, dest| match crate::zico::export(&style, &icons, &dest) {
                        Ok(saved) => a.say(format!("icon pack saved to {saved}")),
                        Err(e) => a.say(format!("export failed: {e}")),
                    });
                }
                if ui.button("load a folder...").clicked() {
                    self.pick_then(Kind::Folder, |a, dir| a.load_icon_pack(&dir));
                }
                if !self.ui.icons.is_empty() && ui.button("remove all").clicked() {
                    self.ui.icons.clear();
                }
            });
            hint(ui, "pictures in a folder are matched by their names: play.png, next.gif...");
        });
    }

    fn import_icon_pack(&mut self, path: &str) {
        match crate::zico::import(path, &super::ICON_NAMES) {
            Ok(pack) => {
                self.say(format!("icon pack loaded ({} pictures)", pack.icons.len()));
                self.ui.icon_pack = pack.style;
                self.ui.icons = pack.icons;
                self.theme_dirty = true;
            }
            Err(e) => self.say(format!("could not load that pack: {e}")),
        }
    }

    /// Takes every picture in a folder that is named after an icon.
    fn load_icon_pack(&mut self, dir: &str) {
        let mut found = 0;
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let part = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let (name, ext) = (part(path.file_stem()), part(path.extension()));
            if crate::zico::PICTURES.contains(&ext.as_str()) && super::ICON_NAMES.contains(&name.as_str()) {
                self.ui.icons.insert(name, path.to_string_lossy().to_string());
                found += 1;
            }
        }
        self.theme_dirty = true;
        self.say(if found == 0 { "no pictures in that folder are named after an icon".to_string() } else { format!("loaded {found} icons") });
    }

    fn page_elements(&mut self, ui: &mut Ui) {
        group(ui, "add", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                if ui.button("image or gif...").clicked() {
                    self.pick_then(Kind::Image, |a, p| a.add_element(Sticker { path: p, ..Default::default() }));
                }
                for (kind, label) in super::widgets::WIDGET_KINDS {
                    if ui.button(label).clicked() {
                        self.add_widget(kind);
                    }
                }
            });
            hint(ui, "all but the image move with the music. drag an element to place it: it sticks to the part it is dropped on. hold shift to place it freely, use the arrow keys for small steps.");
        });
        let mut delete = None;
        if !self.stickers().is_empty() {
            group(ui, "on this screen", |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for s in self.stickers().to_vec() {
                    let name = if s.kind == "image" {
                        std::path::Path::new(&s.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                    } else {
                        super::widgets::kind_label(&s.kind).to_string()
                    };
                    ui.push_id(s.id, |ui| {
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 27.0), Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, "trash", 26.0, true, "delete").clicked() {
                                delete = Some(s.id);
                            }
                            if page_tab(ui, self.sel_sticker == Some(s.id), if s.kind == "image" { "image" } else { "shapes" }, &name) {
                                self.sel_sticker = Some(s.id);
                            }
                        });
                    });
                }
            });
        }
        let mut attach = None;
        if let Some(id) = self.sel_sticker {
            let open = &mut self.open_picker;
            let (list, parts): (_, &[&str]) = if self.fs_open {
                (&mut self.ui.fs.stickers, &["window", "player_bar"])
            } else {
                (&mut self.ui.stickers, &["window", "top_bar", "sidebar", "main", "right_panel", "queue_panel", "lyrics_panel", "info_panel", "player_bar"])
            };
            if let Some(s) = list.iter_mut().find(|s| s.id == id) {
                element_look(ui, s, open);
                element_place(ui, s, parts, &mut attach);
                group(ui, "", |ui| glow(ui, &format!("el{id}"), "glow", &mut s.glow, open));
                element_dance(ui, s, self.bpm);
            }
            if let Some(to) = attach {
                self.attach_element(id, &to, ui.ctx().screen_rect());
            }
        }
        if let Some(id) = delete {
            self.stickers_mut().retain(|s| s.id != id);
            if self.sel_sticker == Some(id) {
                self.sel_sticker = None;
            }
        }
    }
}

/// A piece of the window to put things in, one below the other or in a `line`.
fn part(ui: &mut Ui, rect: Rect, line: bool) -> Ui {
    let layout = if line { Layout::left_to_right(Align::Center) } else { Layout::top_down(Align::Min) };
    let mut part = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    part.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
    part
}

fn element_look(ui: &mut Ui, s: &mut Sticker, open: &mut Option<String>) {
    let id = s.id;
    let kind = s.kind.clone();
    let is = |kinds: &[&str]| kinds.contains(&kind.as_str());
    let d = super::widgets::widget_defaults(&kind);
    if is(&["image"]) {
        group(ui, "filters", |ui| {
            slide(ui, "blur", &mut s.blur, 0.0..=20.0, d.blur);
            slide(ui, "pixel art", &mut s.pixelate, 0.0..=40.0, d.pixelate);
            if s.pixelate > 1.0 {
                slide(ui, "colors (0 = all)", &mut s.pixel_colors, 0..=64, d.pixel_colors);
            }
            toggle(ui, "grayscale", &mut s.grayscale);
            let mut tint = s.tint.is_some();
            if toggle(ui, "color tint", &mut tint).changed() {
                s.tint = tint.then_some([255, 160, 255]);
            }
            if let Some(tc) = s.tint.as_mut() {
                color(ui, &format!("el{id}_tint"), "tint", tc, open, Follow::Key(&mut s.cover_follow, "tint"));
            }
        });
        return;
    }
    group(ui, super::widgets::kind_label(&kind), |ui| {
        if is(&["text"]) {
            ui.add(egui::TextEdit::singleline(&mut s.text).hint_text("{title} - {artist}").desired_width(f32::INFINITY).margin(vec2(8.0, 5.0)));
            slide(ui, "font size", &mut s.font_size, 8.0..=120.0, d.font_size);
        } else {
            slide(ui, "width", &mut s.w, 20.0..=1400.0, d.w);
            slide(ui, "height", &mut s.h, 6.0..=900.0, d.h);
        }
        color(ui, &format!("el{id}_c1"), "color", &mut s.color, open, Follow::Key(&mut s.cover_follow, "color"));
        if !is(&["cover"]) {
            toggle(ui, "gradient", &mut s.gradient);
            if s.gradient {
                color(ui, &format!("el{id}_c2"), "second color", &mut s.color2, open, Follow::Key(&mut s.cover_follow, "color2"));
            }
            toggle(ui, "rainbow", &mut s.rainbow);
        }
        if is(&["bars", "radial", "mountain", "dots"]) {
            slide(ui, "count", &mut s.count, 4..=128, d.count);
        }
        if is(&["bars", "radial"]) {
            slide(ui, "gap", &mut s.gap, 0.0..=0.9, d.gap);
        }
        if is(&["bars", "wave"]) {
            toggle(ui, "mirror", &mut s.mirror);
        }
        if is(&["bars", "cover"]) {
            toggle(ui, if is(&["bars"]) { "rounded tips" } else { "round (vinyl)" }, &mut s.rounded);
        }
        if is(&["wave", "ring", "mountain"]) {
            slide(ui, "line thickness", &mut s.thickness, 1.0..=14.0, d.thickness);
        }
        if is(&["radial", "cover"]) {
            slide(ui, "spin (degrees / s)", &mut s.spin, -180.0..=180.0, d.spin);
        }
        if !is(&["text", "cover"]) {
            slide(ui, "sensitivity", &mut s.gain, 0.2..=4.0, d.gain);
        }
        if is(&["bars", "mountain", "radial", "dots"]) {
            slide(ui, "smoothing", &mut s.smooth, 0.0..=1.0, d.smooth);
        }
    });
}

fn element_place(ui: &mut Ui, s: &mut Sticker, parts: &[&str], attach: &mut Option<String>) {
    let d = super::widgets::widget_defaults(&s.kind);
    group(ui, "placement", |ui| {
        slide(ui, "scale", &mut s.scale, 0.05..=4.0, d.scale);
        if s.kind != "text" {
            slide(ui, "rotation", &mut s.rotation, -180.0..=180.0, d.rotation);
        }
        slide(ui, "opacity", &mut s.opacity, 0.0..=1.0, d.opacity);
        slide(ui, "move right", &mut s.off_x, -600.0..=600.0, d.off_x);
        slide(ui, "move down", &mut s.off_y, -600.0..=600.0, d.off_y);
        toggle(ui, "in front of everything", &mut s.front);
        toggle(ui, "snap to centers and edges", &mut s.snap);
        choice(ui, "grows from its", &mut s.origin, &[(0, "bottom"), (1, "center"), (2, "top")]);
        ui.label("attached to");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for &a in parts {
                if pill(ui, s.anchor == a, &a.replace('_', " ")).clicked() {
                    *attach = Some(a.to_string());
                }
            }
        });
    });
}

fn element_dance(ui: &mut Ui, s: &mut Sticker, bpm: f32) {
    let d = super::widgets::widget_defaults(&s.kind);
    group(ui, "dance", |ui| {
        choice(ui, "", &mut s.dance, &[(0, "off"), (1, "beat"), (2, "volume"), (3, "bass"), (4, "vocals"), (5, "high sounds")]);
        if s.dance != 0 {
            slide(ui, "height", &mut s.dance_amount, 0.0..=0.6, d.dance_amount);
            slide(ui, "bounce", &mut s.dance_bounce, 0.0..=1.0, d.dance_bounce);
            slide(ui, "squash", &mut s.dance_squash, 0.0..=1.0, d.dance_squash);
            hint(ui, &if bpm > 0.0 { format!("detected tempo: about {bpm:.0} bpm") } else { "play a song to detect the tempo".to_string() });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(rounding: f32) -> UiProfile {
        UiProfile { rounding, ..Default::default() }
    }

    #[test]
    fn steps_back_and_forward() {
        let mut h = History::default();
        h.note(&look(1.0));
        assert_eq!(h.undo(&look(1.0)), None);
        h.note(&look(2.0));
        // a change that was not noted yet is a step too
        assert_eq!(h.undo(&look(3.0)), Some(look(2.0)));
        assert_eq!(h.undo(&look(2.0)), Some(look(1.0)));
        assert_eq!(h.undo(&look(1.0)), None);
        assert_eq!(h.redo(&look(1.0)), Some(look(2.0)));
        assert_eq!(h.redo(&look(2.0)), Some(look(3.0)));
        assert_eq!(h.redo(&look(3.0)), None);
        // something new after going back: what was undone is gone
        assert_eq!(h.undo(&look(3.0)), Some(look(2.0)));
        h.note(&look(9.0));
        assert_eq!(h.redo(&look(9.0)), None);
        assert_eq!(h.undo(&look(9.0)), Some(look(2.0)));
        for i in 0..300 {
            h.note(&look(20.0 + i as f32));
        }
        assert_eq!(h.past.len(), STEPS);
    }

    #[test]
    fn rounding_of_panels_is_no_step() {
        let a = UiProfile::default();
        let b = UiProfile { name: "other".into(), sidebar_width: a.sidebar_width + 0.4, ..a.clone() };
        assert!(same(&a, &b));
        assert!(!same(&a, &UiProfile { sidebar_width: a.sidebar_width + 2.0, ..a.clone() }));
    }

    #[test]
    fn every_page_has_an_icon() {
        for (region, icon, name) in LOOK.iter().chain(&PARTS).chain(&FULLSCREEN) {
            let mut drawn = false;
            super::super::iconshape::with(icon, |lines| drawn = !lines.is_empty());
            assert!(drawn, "{name}: {icon}");
            assert_eq!(page_of(region), *region, "{name} is its own page");
        }
    }
}
