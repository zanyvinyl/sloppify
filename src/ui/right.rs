use super::dock::{Arrangement, DockTo};
use super::thumb;
use crate::app::{fmt_time, Act, App, ArtJob, DragRows, PanelDrag, QDrag, Region, RightTab};
use crate::library::Track;
use crate::playlists::Playlists;
use crate::queue::Queue;
use crate::lyrics::Line;
use crate::theme::c;
use eframe::egui::{self, vec2, Align, Color32, FontId, Rect, RichText, Sense, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

/// A small fixed-size button drawn with the painter ("more" = three dots, "close" = a cross).
fn mini_button(ui: &mut egui::Ui, kind: &str, muted: Color32, text: Color32, surface: Color32, rounding: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.painter().rect_filled(rect, rounding.min(8.0), surface);
    }
    let col = if hot { text } else { muted };
    let c = rect.center();
    match kind {
        "more" => {
            for dx in [-6.0_f32, 0.0, 6.0] {
                ui.painter().circle_filled(c + vec2(dx, 0.0), 1.8, col);
            }
        }
        _ => {
            let k = 4.5;
            let st = egui::Stroke::new(1.6_f32, col);
            ui.painter().line_segment([c + vec2(-k, -k), c + vec2(k, k)], st);
            ui.painter().line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What a drop square shows: the whole window or a panel, with the part that would be taken filled in.
fn drop_icon(p: &egui::Painter, rect: Rect, to: DockTo, col: Color32) {
    let frame = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.56, rect.height() * 0.5));
    let (w, h) = (frame.width(), frame.height());
    let fill = match to {
        DockTo::Left => Rect::from_min_size(frame.min, vec2(w * 0.34, h)),
        DockTo::Right => Rect::from_min_max(egui::pos2(frame.right() - w * 0.34, frame.top()), frame.max),
        DockTo::Above(_) => Rect::from_min_size(frame.min, vec2(w, h * 0.45)),
        DockTo::Below(_) => Rect::from_min_max(egui::pos2(frame.left(), frame.bottom() - h * 0.45), frame.max),
        DockTo::Beside(_, true) => Rect::from_min_size(frame.min, vec2(w * 0.45, h)),
        DockTo::Beside(_, false) => Rect::from_min_max(egui::pos2(frame.right() - w * 0.45, frame.top()), frame.max),
        DockTo::Unstack => frame,
    };
    p.rect_filled(fill, 1.5, col);
    p.rect_stroke(frame, 2.0, egui::Stroke::new(1.2_f32, col));
}

struct QCtx<'a> {
    art_color: &'a HashMap<String, [u8; 3]>,
    dynamic: bool,
    accent: Color32,
    art: &'a HashMap<String, egui::TextureHandle>,
    pending: &'a mut HashSet<String>,
    tx: &'a Sender<ArtJob>,
    queue: &'a Queue,
    flags: &'a crate::config::SongFlags,
    playlists: &'a Playlists,
    muted: Color32,
    text: Color32,
    surface: Color32,
    rounding: f32,
    cover: f32,
}

#[derive(Default)]
struct QOut {
    jump: Option<(bool, usize)>,
    remove: Option<(bool, usize)>,
    play_next: Option<(bool, usize)>,
    like: Option<String>,
    tags: Option<String>,
    find_match: Option<String>,
    info: Option<String>,
    share: Option<String>,
    add_pl: Option<(usize, String)>,
    enqueue: Option<Vec<usize>>,
    toggle_spin: Option<String>,
    toggle_private: Option<String>,
    group_color: Option<(usize, Option<[u8; 3]>)>,
    mv: Option<(QDrag, (bool, usize))>,
    /// every drawn queue row: (is the user list, index, rect), for working out the drop position
    slots: Vec<(bool, usize, Rect)>,
}

/// The songs next to `i` that belong to the same group, as (start, count).
fn group_run(list: &[&Track], i: usize, q: &Queue) -> (usize, usize) {
    let Some(g) = q.group_id(&list[i].path) else { return (i, 1) };
    let mut a = i;
    while a > 0 && q.group_id(&list[a - 1].path) == Some(g) {
        a -= 1;
    }
    let mut b = i;
    while b + 1 < list.len() && q.group_id(&list[b + 1].path) == Some(g) {
        b += 1;
    }
    (a, b - a + 1)
}

fn queue_row(ui: &mut egui::Ui, q: &mut QCtx, list: &[&Track], user: bool, i: usize, out: &mut QOut) {
    let t = list[i];
    let row_h = q.cover.max(24.0) + 8.0;
    // stay clear of the (floating) scroll bar so the buttons at the right edge can be clicked
    let w = (ui.available_width() - 16.0).max(80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, row_h), Sense::hover());
    out.slots.push((user, i, rect));
    let id = ui.id().with(("qrow", user, i));
    // a press only turns into a drag once the pointer actually moves
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let payload = egui::DragAndDrop::payload::<QDrag>(&ctx);
    let being_dragged = payload.as_ref().map(|d| d.user == user && i >= d.idx && i < d.idx + d.count).unwrap_or(false);
    // (the pointer position, so that moving onto the remove button does not end the hover)
    let hovered = payload.is_none() && ui.rect_contains_pointer(rect);
    let group = q.queue.group_id(&t.path);

    let own = if q.dynamic { q.art_color.get(&t.art_key()).map(|col| c(*col)) } else { None };
    super::sidebar::fade_highlight(ui, rect, own.unwrap_or(q.accent), id, false, hovered);
    if let Some(g) = group {
        let col: Color32 = super::group_color(q.flags, &q.queue.groups, g);
        let same = |k: usize| list.get(k).map(|t| q.queue.group_id(&t.path) == Some(g)).unwrap_or(false);
        let half = ui.spacing().item_spacing.y / 2.0 + 0.5;
        let top = if i > 0 && same(i - 1) { rect.top() - half } else { rect.top() + 3.0 };
        let bottom = if same(i + 1) { rect.bottom() + half } else { rect.bottom() - 3.0 };
        let round = if i > 0 && same(i - 1) || same(i + 1) { 0.0 } else { 1.5 };
        ui.painter().rect_filled(Rect::from_min_max(egui::pos2(rect.left(), top), egui::pos2(rect.left() + 3.0, bottom)), round, col);
    }
    let inner = Rect::from_min_max(rect.min + vec2(6.0, 4.0), rect.max - vec2(4.0, 4.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(Align::Center)));
    if being_dragged {
        cui.set_opacity(0.35);
    }
    thumb(&mut cui, q.art, q.pending, q.tx, t, q.cover, q.rounding.min(6.0), q.surface, Sense::hover());
    cui.vertical(|ui| {
        ui.set_max_width((inner.width() - q.cover - 40.0).max(40.0));
        ui.add(egui::Label::new(RichText::new(&t.title)).truncate());
        ui.add(egui::Label::new(RichText::new(&t.artist).small().color(q.muted)).truncate());
    });

    if hovered {
        let x_rect = Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), vec2(22.0, 22.0));
        let xr = ui.interact(x_rect, id.with("remove"), Sense::click());
        ui.painter().text(
            x_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            FontId::proportional(18.0),
            if xr.hovered() { q.text } else { q.muted },
        );
        if xr.on_hover_text("remove from queue").clicked() {
            out.remove = Some((user, i));
            return;
        }
    }

    if resp.drag_started() {
        // a grouped song brings its group along; hold ctrl to take only this one
        let (start, count) = if ui.input(|i| i.modifiers.ctrl) { (i, 1) } else { group_run(list, i, q.queue) };
        resp.dnd_set_drag_payload(QDrag { user, idx: start, count });
    }
    if resp.clicked() {
        out.jump = Some((user, i));
    }
    resp.context_menu(|ui| {
        if ui.button("play").clicked() {
            out.jump = Some((user, i));
            ui.close_menu();
        }
        if ui.button("play next").clicked() {
            out.play_next = Some((user, i));
            ui.close_menu();
        }
        let liked = q.playlists.is_liked(&t.path);
        if ui.button(if liked { "remove from liked" } else { "like" }).clicked() {
            out.like = Some(t.path.clone());
            ui.close_menu();
        }
        ui.menu_button("add to playlist", |ui| {
            if q.playlists.lists.is_empty() {
                ui.label("no playlists yet");
            }
            for (pi, l) in q.playlists.lists.iter().enumerate() {
                if ui.button(&l.name).clicked() {
                    out.add_pl = Some((pi, t.path.clone()));
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        for fa in super::song_flag_menu(ui, q.flags, &q.queue.groups, std::slice::from_ref(&t.path), group) {
            match fa {
                super::FlagAct::Spin => out.toggle_spin = Some(t.path.clone()),
                super::FlagAct::Private => out.toggle_private = Some(t.path.clone()),
                super::FlagAct::GroupColor(g, c) => out.group_color = Some((g, c)),
            }
        }
        ui.separator();
        if ui.button("more info").clicked() {
            out.info = Some(t.path.clone());
            ui.close_menu();
        }
        if super::shareable(t) && ui.button("share").clicked() {
            out.share = Some(t.path.clone());
            ui.close_menu();
        }
        if ui.button("edit tags...").clicked() {
            out.tags = Some(t.path.clone());
            ui.close_menu();
        }
        if ui.button("match on last.fm...").clicked() {
            out.find_match = Some(t.path.clone());
            ui.close_menu();
        }
        ui.separator();
        if ui.button("remove from queue").clicked() {
            out.remove = Some((user, i));
            ui.close_menu();
        }
    });
}

/// A box that accepts songs dragged from the song list (and queue rows) and puts them at `at`.
fn queue_drop_zone(ui: &mut egui::Ui, accent: Color32, muted: Color32, out: &mut QOut, at: usize) -> Rect {
    let width = (ui.available_width() - 2.0).max(60.0);
    // the text wraps inside the box, so wide fonts can never push it out of the frame
    let mut job = egui::text::LayoutJob::simple("drag songs here to queue them".to_string(), FontId::proportional(12.0), muted, width - 16.0);
    job.halign = Align::Center;
    let galley = ui.fonts(|f| f.layout_job(job));
    let height = (galley.size().y + 16.0).max(34.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let over = resp.dnd_hover_payload::<QDrag>().is_some() || resp.dnd_hover_payload::<DragRows>().is_some();
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        6.0,
        egui::Stroke::new(1.0_f32, if over { accent } else { muted.gamma_multiply(0.5) }),
    );
    // centred on the drawn letters themselves: fonts differ a lot in the room they leave around them
    let pos = rect.center() - galley.mesh_bounds.center().to_vec2();
    ui.painter().with_clip_rect(rect.shrink(2.0)).galley(pos, galley, muted);
    // only ask for a payload of the type that is really being dragged:
    // egui discards a payload of another type when it is asked for
    if resp.dnd_hover_payload::<QDrag>().is_some() {
        if let Some(d) = resp.dnd_release_payload::<QDrag>() {
            out.mv = Some((*d, (true, at)));
        }
    } else if resp.dnd_hover_payload::<DragRows>().is_some() {
        if let Some(d) = resp.dnd_release_payload::<DragRows>() {
            out.enqueue = Some(d.0.clone());
        }
    }
    rect
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(super) fn word_line(ui: &mut egui::Ui, line: &Line, pos: f32, size: f32, hi: Color32, muted: Color32) -> egui::Response {
    let width = ui.available_width();
    let font = FontId::proportional(size);
    let lh = ui.fonts(|f| f.row_height(&font));
    let mut places: Vec<(f32, f32)> = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let widths: Vec<f32> = line.words.iter().map(|w| ui.fonts(|f| f.layout_no_wrap(w.text.clone(), font.clone(), Color32::WHITE).size().x)).collect();
    let space = ui.fonts(|f| f.glyph_width(&font, ' '));
    let mut word_start = true;
    for (i, (w, &gw)) in line.words.iter().zip(&widths).enumerate() {
        // the parts of one word have no space between them: the whole word moves to the next row together
        let mut need = gw;
        if word_start {
            let mut k = i;
            while k + 1 < widths.len() && !line.words[k].text.ends_with(char::is_whitespace) {
                k += 1;
                need += widths[k];
            }
            if line.words[k].text.ends_with(char::is_whitespace) {
                need -= space;
            }
        }
        // inside a word, only break when the word alone is wider than a whole row
        let fits_later = word_start || x + gw - if w.text.ends_with(char::is_whitespace) { space } else { 0.0 } > width;
        if x > 0.0 && x + need > width && fits_later {
            x = 0.0;
            y += lh * 1.2;
        }
        places.push((x, y));
        x += gw;
        word_start = w.text.ends_with(char::is_whitespace);
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(width, y + lh + 6.0), Sense::click());
    let painter = ui.painter().with_clip_rect(rect.expand2(vec2(0.0, 8.0)));
    for (w, (px, py)) in line.words.iter().zip(places) {
        let prog = ((pos - w.t) / (w.end - w.t).max(0.05)).clamp(0.0, 1.0);
        let done = pos >= w.end;
        let active = pos >= w.t && !done;
        let lift = if active {
            3.5 * smooth(prog / 0.45)
        } else if done {
            3.5 * (1.0 - smooth((pos - w.end) / 0.6))
        } else {
            0.0
        };
        let origin = rect.min + vec2(px, py + 3.0 - lift);
        let text = w.text.trim_end();
        let base = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), muted));
        let bw = base.size().x;
        painter.galley(origin, base, muted);
        let lit = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), hi));
        if done {
            painter.galley(origin, lit, hi);
        } else if active {
            // a soft leading edge: a faint copy reaching a little further than the solid one
            for (extra, a) in [(7.0, 0.35), (0.0, 1.0)] {
                let right = origin.x - 1.0 + (bw + 2.0) * prog + extra * (prog * (1.0 - prog) * 4.0);
                let clip = Rect::from_min_max(egui::pos2(origin.x - 1.0, origin.y - 8.0), egui::pos2(right, origin.y + lh + 8.0));
                painter.with_clip_rect(clip).galley_with_override_text_color(origin, lit.clone(), hi.gamma_multiply(a));
            }
        }
    }
    resp
}

/// One line of synced lyrics. `on` runs from 0 (waiting) to 1 (being sung) and only drives the colour:
/// the size stays the same, so nothing re-wraps or moves while a line changes.
pub(super) fn lyric_line(ui: &mut egui::Ui, line: &Line, pos: f32, size: f32, on: f32, hi: Color32, idle: Color32, muted: Color32) -> egui::Response {
    let on = smooth(on);
    let blend = |a: Color32, b: Color32| {
        let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * on).round() as u8;
        Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
    };
    if line.words.is_empty() {
        let text = if line.text.is_empty() { "♪".to_string() } else { line.text.clone() };
        let width = ui.available_width();
        let galley = ui.fonts(|f| f.layout(text, FontId::proportional(size), Color32::PLACEHOLDER, width));
        let (rect, resp) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::click());
        ui.painter().galley(rect.min, galley, blend(idle, hi));
        return resp;
    }
    let unsung = blend(idle, muted);
    // once the line is over, the lit words fade back together with the rest
    word_line(ui, line, pos, size, blend(unsung, hi), unsung)
}

/// Where a lyrics list is, how fast it moves and where it is going.
#[derive(Clone, Copy)]
struct Glide {
    at: f32,
    speed: f32,
    target: f32,
    on: bool,
}

impl Default for Glide {
    fn default() -> Self {
        Glide { at: 0.0, speed: 0.0, target: 0.0, on: true }
    }
}

/// Glides a lyrics list to the line being sung. Returns the offset to force, while gliding.
pub(super) fn glide(ui: &egui::Ui, id: egui::Id, line_changed: bool) -> Option<f32> {
    let mut g: Glide = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    g.on |= line_changed;
    // the wheel takes over
    if ui.rect_contains_pointer(ui.available_rect_before_wrap()) && ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
        g.on = false;
        g.speed = 0.0;
    }
    if g.on {
        const STIFF: f32 = 9.0;
        let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
        g.speed += (STIFF * STIFF * (g.target - g.at) - 2.0 * STIFF * g.speed) * dt;
        g.at += g.speed * dt;
        if (g.target - g.at).abs() < 0.5 && g.speed.abs() < 4.0 && !line_changed {
            g.at = g.target;
            g.speed = 0.0;
            g.on = false;
        }
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(id, g));
    g.on.then_some(g.at)
}

/// Remembers where the list is and where it should go next.
pub(super) fn glide_store(ui: &egui::Ui, id: egui::Id, offset: f32, max: f32, target: Option<f32>) {
    let mut g: Glide = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if !g.on {
        g.at = offset;
    }
    g.target = target.unwrap_or(g.target).clamp(0.0, max.max(0.0));
    ui.data_mut(|d| d.insert_temp(id, g));
}

impl App {
    pub fn tab_index(tab: RightTab) -> usize {
        match tab {
            RightTab::Queue => 0,
            RightTab::Lyrics => 1,
            RightTab::Info => 2,
        }
    }

    pub fn panel_open(&self, tab: RightTab) -> bool {
        if self.ui.split_panels {
            self.open_panels[Self::tab_index(tab)]
        } else {
            self.right_open && self.right_tab == tab
        }
    }

    pub fn toggle_right(&mut self, tab: RightTab) {
        if self.ui.split_panels {
            let i = Self::tab_index(tab);
            self.open_panels[i] = !self.open_panels[i];
        } else if self.right_open && self.right_tab == tab {
            self.right_open = false;
        } else {
            self.right_open = true;
            self.right_tab = tab;
        }
    }

    pub fn show_panel(&mut self, tab: RightTab) {
        if self.ui.split_panels {
            self.open_panels[Self::tab_index(tab)] = true;
        } else {
            self.right_open = true;
            self.right_tab = tab;
        }
    }

    pub fn set_split(&mut self, on: bool) {
        if on == self.ui.split_panels {
            return;
        }
        if on {
            let t = self.right_tab;
            self.open_panels = [false; 3];
            if self.right_open {
                self.open_panels[Self::tab_index(t)] = true;
            }
        } else {
            self.right_open = self.open_panels.iter().any(|b| *b);
            if let Some(i) = self.open_panels.iter().position(|b| *b) {
                self.right_tab = [RightTab::Queue, RightTab::Lyrics, RightTab::Info][i];
            }
        }
        self.ui.split_panels = on;
        self.theme_dirty = true;
        self.force_panel_width = true;
    }

    pub fn draw_right(&mut self, ctx: &egui::Context) {
        if self.ui.split_panels {
            let a = self.arrangement();
            for i in a.ordered() {
                // (asked again each time: a column's menu may have just moved a panel)
                if self.open_panels[i] && self.arrangement().is_root(i) {
                    self.draw_column(ctx, i);
                }
            }
            return;
        }
        if !self.right_open {
            return;
        }
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::same(12.0));
        let panel = if self.ui.sidebar_right {
            egui::SidePanel::left("right_panel")
        } else {
            egui::SidePanel::right("right_panel")
        };
        let w = self.ui.right_panel_width;
        let panel = if self.panel_width_forced {
            panel.exact_width(w)
        } else {
            // leave the songs some room on a narrow window
            let widest = (ctx.screen_rect().width() * 0.4).clamp(130.0, 700.0);
            panel.resizable(true).default_width(w).width_range(130.0..=widest)
        };
        let out = panel.frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (label, tab) in [("queue", RightTab::Queue), ("lyrics", RightTab::Lyrics), ("info", RightTab::Info)] {
                    // (click_and_drag waits for the pointer to move, so a plain click is never taken as a drag)
                    let r = ui.selectable_label(self.right_tab == tab, label).interact(Sense::click_and_drag());
                    if r.clicked() {
                        self.right_tab = tab;
                    }
                    // drag a tab out to make it its own panel
                    if r.drag_started() {
                        r.dnd_set_drag_payload(PanelDrag(Self::tab_index(tab)));
                    }
                    r.on_hover_text("drag out to open as a separate panel");
                }
            });
            self.mark_divider(ui);
            ui.separator();
            match self.right_tab {
                RightTab::Queue => self.queue_tab(ui),
                RightTab::Lyrics => self.lyrics_tab(ui),
                RightTab::Info => self.info_tab(ui),
            }
        });
        if !self.panel_width_forced && !self.force_panel_width {
            let nw = out.response.rect.width();
            if (nw - w).abs() > 1.0 && ctx.input(|i| i.pointer.any_down()) {
                self.ui.right_panel_width = nw;
            }
        }
        self.reg(Region::RightPanel, out.response.rect);
    }

    fn arrangement(&self) -> Arrangement {
        Arrangement { open: self.open_panels, left: self.ui.panel_sides, below: self.ui.panel_below, order: self.ui.panel_order }
    }

    /// The layout a move starts from. In the tabbed panel that is what splitting it gives:
    /// the tab being looked at, alone where the tabbed panel is.
    fn arrangement_to_move(&self) -> Arrangement {
        let mut a = self.arrangement();
        if !self.ui.split_panels {
            let cur = Self::tab_index(self.right_tab);
            a.open = [false; 3];
            a.open[cur] = self.right_open;
            a.left[cur] = self.ui.sidebar_right;
            a.below[cur] = -1;
        }
        a
    }

    fn panel_width(&mut self, i: usize) -> &mut f32 {
        match i {
            0 => &mut self.ui.queue_width,
            1 => &mut self.ui.lyrics_width,
            _ => &mut self.ui.info_width,
        }
    }

    /// Puts the whole column `i` is in on one side of the window.
    pub(super) fn set_column_side(&mut self, i: usize, left: bool) {
        let a = self.arrangement();
        let column = if a.open[i] { a.members(a.root_of(i)) } else { vec![i] };
        for k in column {
            self.ui.panel_sides[k] = left;
        }
    }

    /// Moves a panel (or tab) somewhere else.
    fn dock_panel(&mut self, i: usize, to: DockTo) {
        let mut a = self.arrangement_to_move();
        if !self.ui.split_panels {
            // dragging a tab out of the combined panel switches to separate panels;
            // the panel that stays keeps the width the combined one had
            let cur = Self::tab_index(self.right_tab);
            if self.right_open {
                *self.panel_width(cur) = self.ui.right_panel_width;
            }
            self.set_split(true);
        }
        a.open[i] = true;
        // a column keeps its width when the panel at the top of it changes
        let root = a.root_of(i);
        let next = a.members(root).into_iter().find(|&k| k != i);
        let old_width = *self.panel_width(root);
        if root == i {
            if let Some(n) = next {
                *self.panel_width(n) = old_width;
            }
        }
        let target_root = match to {
            DockTo::Above(t) if a.open[t] => Some(a.root_of(t)),
            _ => None,
        };
        a.dock(i, to);
        if let Some(t) = target_root.filter(|&t| t != i && a.root_of(t) == i) {
            *self.panel_width(i) = *self.panel_width(t);
        }
        self.open_panels = a.open;
        self.ui.panel_sides = a.left;
        self.ui.panel_below = a.below;
        self.ui.panel_order = a.order;
        self.theme_dirty = true;
        self.force_panel_width = true;
    }

    fn panel_header(&mut self, ui: &mut egui::Ui, i: usize) {
        let title = ["queue", "lyrics", "info"][i];
        let (muted, text, surface) = (c(self.ui.muted), c(self.ui.text), c(self.ui.surface));
        let rounding = self.ui.rounding;
        ui.horizontal(|ui| {
            // the buttons are fixed-size and painted, so no font can make them overflow or get cut off
            let btn_w = 24.0;
            let title_w = (ui.available_width() - btn_w * 2.0 - ui.spacing().item_spacing.x * 2.0).max(20.0);
            // the whole title area is a handle: drag it to move the panel somewhere else
            let (rect, r) = ui.allocate_exact_size(vec2(title_w, 24.0), Sense::click_and_drag());
            if r.drag_started() {
                r.dnd_set_drag_payload(PanelDrag(i));
            }
            let r = r.on_hover_text("drag to move this panel").on_hover_cursor(egui::CursorIcon::Grab);
            let col = if r.hovered() { text } else { muted };
            // grip dots show that it can be dragged
            for dy in [-4.0_f32, 0.0, 4.0] {
                for dx in [0.0_f32, 4.0] {
                    ui.painter().circle_filled(egui::pos2(rect.left() + 6.0 + dx, rect.center().y + dy), 1.1, col.gamma_multiply(0.7));
                }
            }
            let mut job = egui::text::LayoutJob::single_section(
                title.to_string(),
                egui::text::TextFormat::simple(FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size), text),
            );
            job.wrap.max_width = (title_w - 22.0).max(10.0);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            job.wrap.overflow_character = Some('…');
            let galley = ui.fonts(|f| f.layout_job(job));
            let pos = egui::pos2(rect.left() + 18.0, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(pos, galley, text);

            let more = mini_button(ui, "more", muted, text, surface, rounding);
            let pid = ui.make_persistent_id(("panel_menu", i));
            if more.clicked() {
                ui.memory_mut(|m| m.toggle_popup(pid));
            }
            egui::popup::popup_below_widget(ui, pid, &more, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(190.0);
                let mut done = false;
                // only the moves that would change something
                let now = self.arrangement();
                let names = ["queue", "lyrics", "info"];
                let mut moves = vec![(DockTo::Left, "move to the left edge".to_string()), (DockTo::Right, "move to the right edge".to_string())];
                for t in (0..3).filter(|&t| t != i && self.open_panels[t]) {
                    moves.push((DockTo::Above(t), format!("place above {}", names[t])));
                    moves.push((DockTo::Below(t), format!("place below {}", names[t])));
                }
                if now.members(now.root_of(i)).len() > 1 {
                    moves.push((DockTo::Unstack, "put in its own column".to_string()));
                }
                for (to, label) in moves {
                    if now.changes(i, to) && ui.button(label).clicked() {
                        self.dock_panel(i, to);
                        done = true;
                    }
                }
                ui.separator();
                if ui.button("merge into one tabbed panel").clicked() {
                    self.set_split(false);
                    done = true;
                }
                if done {
                    ui.memory_mut(|m| m.close_popup());
                }
            });
            if mini_button(ui, "close", muted, text, surface, rounding).on_hover_text("close").clicked() {
                self.open_panels[i] = false;
            }
        });
    }

    /// One side column in split mode: its panels stacked top to bottom.
    fn draw_column(&mut self, ctx: &egui::Context, root: usize) {
        let ids = ["queue_panel", "lyrics_panel", "info_panel"];
        let regions = [Region::QueuePanel, Region::LyricsPanel, Region::InfoPanel];
        let members = self.arrangement().members(root);
        let frame = egui::Frame::none()
            .fill(self.panel_fill(self.ui.panel))
            .inner_margin(egui::Margin::same(12.0));
        let left = self.ui.panel_sides[root];
        let panel = if left { egui::SidePanel::left(ids[root]) } else { egui::SidePanel::right(ids[root]) };
        let w = [self.ui.queue_width, self.ui.lyrics_width, self.ui.info_width][root];
        let panel = if self.panel_width_forced {
            panel.exact_width(w)
        } else {
            // leave the songs some room on a narrow window
            let widest = (ctx.screen_rect().width() * 0.4).clamp(130.0, 700.0);
            panel.resizable(true).default_width(w).width_range(130.0..=widest)
        };
        let muted = c(self.ui.muted);
        let out = panel.frame(frame).show(ctx, |ui| {
            let n = members.len();
            let gap = 10.0;
            let avail = (ui.available_height() - gap * (n as f32 - 1.0)).max(80.0);
            let weights: Vec<f32> = members.iter().map(|k| self.ui.panel_weight[*k].max(0.05)).collect();
            let sum: f32 = weights.iter().sum();
            for (pos, &k) in members.iter().enumerate() {
                let h = avail * weights[pos] / sum;
                let inner = ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), h),
                    egui::Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_size(vec2(ui.available_width(), h));
                        ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                        self.panel_header(ui, k);
                        self.mark_divider(ui);
                        ui.separator();
                        ui.push_id(("panel", k), |ui| match k {
                            0 => self.queue_tab(ui),
                            1 => self.lyrics_tab(ui),
                            _ => self.info_tab(ui),
                        });
                    },
                );
                self.reg(regions[k].clone(), inner.response.rect);
                if pos + 1 < n {
                    // drag the bar between two stacked panels to give one of them more room
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), gap), Sense::drag());
                    let line = if resp.hovered() || resp.dragged() { muted } else { muted.gamma_multiply(0.4) };
                    ui.painter().hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.5_f32, line));
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if resp.dragged() {
                        let dw = resp.drag_delta().y * sum / avail;
                        let (a, b) = (members[pos], members[pos + 1]);
                        let min = sum * 0.12;
                        // keep the total constant and neither panel below its minimum
                        let total = self.ui.panel_weight[a] + self.ui.panel_weight[b];
                        let na = (self.ui.panel_weight[a] + dw).clamp(min, (total - min).max(min));
                        self.ui.panel_weight[a] = na;
                        self.ui.panel_weight[b] = (total - na).max(min);
                    }
                }
            }
        });
        if !self.panel_width_forced && !self.force_panel_width {
            let nw = out.response.rect.width();
            if (nw - w).abs() > 1.0 && ctx.input(|i| i.pointer.any_down()) {
                match root {
                    0 => self.ui.queue_width = nw,
                    1 => self.ui.lyrics_width = nw,
                    _ => self.ui.info_width = nw,
                }
            }
        }
    }

    /// Shown while a panel or tab is being dragged: squares to drop it on, and a preview of where it lands.
    pub fn panel_drop_overlay(&mut self, ctx: &egui::Context) {
        let Some(PanelDrag(i)) = egui::DragAndDrop::payload::<PanelDrag>(ctx).map(|p| *p) else { return };
        if ctx.input_mut(|inp| inp.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::DragAndDrop::clear_payload(ctx);
            return;
        }
        let split = self.ui.split_panels;
        let names = ["queue", "lyrics", "info"];
        let screen = ctx.screen_rect();
        let top = self.anchor_rects.get("top_bar").map(|r| r.bottom()).unwrap_or(screen.top());
        let bottom = self.anchor_rects.get("player_bar").map(|r| r.top()).unwrap_or(screen.bottom());
        let mid = (top + bottom) / 2.0;

        let mut now = self.arrangement_to_move();
        now.open[i] = true;
        let cur = Self::tab_index(self.right_tab);
        // moves that would leave the window as it is are not offered
        let offered = |to: DockTo| {
            if split {
                now.changes(i, to)
            } else {
                // any move splits the tabbed panel; the tab in view has nowhere new to go on its own side
                i != cur || to != if self.ui.sidebar_right { DockTo::Left } else { DockTo::Right }
            }
        };

        // the panels it can be put next to: (number, area)
        let mut targets: Vec<(usize, Rect)> = Vec::new();
        let mut own: Option<Rect> = None;
        if split {
            for (t, n) in ["queue_panel", "lyrics_panel", "info_panel"].iter().enumerate() {
                if let Some(r) = self.anchor_rects.get(*n).filter(|_| self.open_panels[t]) {
                    // the stored area is inside the panel's margin
                    let r = r.expand2(vec2(12.0, 4.0));
                    if t == i {
                        own = Some(r);
                    } else {
                        targets.push((t, r));
                    }
                }
            }
        } else if let Some(r) = self.anchor_rects.get("right_panel").filter(|_| self.right_open) {
            if i != cur {
                targets.push((cur, *r));
            }
        }

        // the squares: one at each edge of the window, and a cross of them on every other panel
        let side = 46.0;
        let mut squares: Vec<(Rect, DockTo)> = Vec::new();
        let square = |x: f32, y: f32| Rect::from_center_size(egui::pos2(x, y), vec2(side, side));
        for (to, x) in [(DockTo::Left, screen.left() + 34.0), (DockTo::Right, screen.right() - 34.0)] {
            if offered(to) {
                squares.push((square(x, mid), to));
            }
        }
        for &(t, r) in &targets {
            let dx = (r.width() / 2.0 - side / 2.0 - 4.0).clamp(side * 0.6, side + 6.0);
            let dy = (r.height() / 2.0 - side / 2.0 - 4.0).clamp(side * 0.6, side + 6.0);
            let m = r.center();
            for (to, at) in [
                (DockTo::Above(t), egui::pos2(m.x, m.y - dy)),
                (DockTo::Below(t), egui::pos2(m.x, m.y + dy)),
                (DockTo::Beside(t, true), egui::pos2(m.x - dx, m.y)),
                (DockTo::Beside(t, false), egui::pos2(m.x + dx, m.y)),
            ] {
                if offered(to) {
                    squares.push((square(at.x, at.y), to));
                }
            }
        }

        // no need to hit a square exactly: anywhere on a panel or near an edge works too
        let pointer = ctx.pointer_latest_pos();
        let reach = (screen.width() * 0.2).clamp(120.0, 260.0);
        let hot: Option<DockTo> = pointer.and_then(|p| {
            if let Some((_, to)) = squares.iter().find(|(r, _)| r.contains(p)) {
                return Some(*to);
            }
            if p.y < top || p.y > bottom {
                return None;
            }
            let edge = |d: f32| {
                if p.x < screen.left() + d {
                    Some(DockTo::Left)
                } else if p.x > screen.right() - d {
                    Some(DockTo::Right)
                } else {
                    None
                }
            };
            let found = if let Some(e) = edge(44.0) {
                Some(e)
            } else if let Some(&(t, r)) = targets.iter().find(|(_, r)| r.contains(p)) {
                // the side of the panel's middle the pointer is towards
                let d = p - r.center();
                Some(if d.x.abs() > d.y.abs() {
                    DockTo::Beside(t, d.x < 0.0)
                } else if d.y < 0.0 {
                    DockTo::Above(t)
                } else {
                    DockTo::Below(t)
                })
            } else if own.map_or(false, |r| r.contains(p)) {
                // back where it came from: dropping here cancels
                None
            } else {
                edge(reach)
            };
            found.filter(|to| offered(*to))
        });

        let accent = self.accent_c();
        let base = c(self.ui.surface);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("panel_drop_zones")));

        // where it will land
        if let Some(to) = hot {
            let width = (*self.panel_width(i)).min(screen.width() * 0.4);
            let sidebar = self.anchor_rects.get("sidebar").copied();
            let find = |t: usize| targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r);
            let area = match to {
                DockTo::Left => {
                    // the song list's sidebar stays outside the panels
                    let x = sidebar.filter(|_| !self.ui.sidebar_right).map_or(screen.left(), |r| r.right());
                    Some(Rect::from_min_max(egui::pos2(x, top), egui::pos2(x + width, bottom)))
                }
                DockTo::Right => {
                    let x = sidebar.filter(|_| self.ui.sidebar_right).map_or(screen.right(), |r| r.left());
                    Some(Rect::from_min_max(egui::pos2(x - width, top), egui::pos2(x, bottom)))
                }
                DockTo::Above(t) => find(t).map(|r| Rect::from_min_max(r.min, egui::pos2(r.right(), r.center().y))),
                DockTo::Below(t) => find(t).map(|r| Rect::from_min_max(egui::pos2(r.left(), r.center().y), r.max)),
                DockTo::Beside(t, true) => find(t).map(|r| Rect::from_min_max(r.min, egui::pos2(r.center().x, r.bottom()))),
                DockTo::Beside(t, false) => find(t).map(|r| Rect::from_min_max(egui::pos2(r.center().x, r.top()), r.max)),
                DockTo::Unstack => None,
            };
            if let Some(area) = area {
                let area = area.shrink(3.0);
                painter.rect_filled(area, 8.0, accent.gamma_multiply(0.22));
                painter.rect_stroke(area, 8.0, egui::Stroke::new(2.0_f32, accent));
            }
        }

        for &(r, to) in &squares {
            let on = hot == Some(to);
            let grow = ctx.animate_bool_with_time(egui::Id::new(("drop_square", r.center().x as i32, r.center().y as i32)), on, 0.1);
            let r = r.expand(3.0 * grow);
            painter.rect_filled(r.translate(vec2(0.0, 3.0)), 10.0, Color32::from_black_alpha(70));
            painter.rect_filled(r, 10.0, if on { accent } else { Color32::from_rgb(base.r(), base.g(), base.b()) });
            painter.rect_stroke(r, 10.0, egui::Stroke::new(1.0_f32, if on { accent } else { accent.gamma_multiply(0.6) }));
            drop_icon(&painter, r, to, if on { c(self.ui.background) } else { accent });
        }

        if let Some(to) = hot {
            if ctx.input(|inp| inp.pointer.any_released()) {
                self.dock_panel(i, to);
            }
        }

        // what is being dragged and where it would go, next to the pointer
        if let Some(p) = pointer {
            let what = match hot {
                Some(DockTo::Left) => "left edge".to_string(),
                Some(DockTo::Right) => "right edge".to_string(),
                Some(DockTo::Above(t)) => format!("above {}", names[t]),
                Some(DockTo::Below(t)) => format!("below {}", names[t]),
                Some(DockTo::Beside(t, true)) => format!("left of {}", names[t]),
                Some(DockTo::Beside(t, false)) => format!("right of {}", names[t]),
                Some(DockTo::Unstack) | None => "esc to cancel".to_string(),
            };
            let muted = c(self.ui.muted);
            // near the right edge the label goes on the other side of the pointer, so it is not cut off
            let flip = p.x > screen.right() - 190.0;
            egui::Area::new(egui::Id::new("panel_drag_ghost"))
                .order(egui::Order::Tooltip)
                .pivot(if flip { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP })
                .fixed_pos(p + vec2(if flip { -14.0 } else { 14.0 }, 14.0))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(names[i]).strong()).extend());
                            ui.add(egui::Label::new(RichText::new(what).color(muted)).extend());
                        });
                    });
                });
        }
        ctx.request_repaint();
    }

    fn queue_tab(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let accent = self.accent_c();
        let cover = self.ui.queue_cover;
        let mut qc = QCtx {
            art_color: &self.art_color,
            dynamic: self.ui.dynamic_color,
            accent,
            art: &self.art,
            pending: &mut self.art_pending,
            tx: &self.art_tx,
            queue: &self.queue,
            flags: &self.flags,
            playlists: &self.playlists,
            muted,
            text: c(self.ui.text),
            surface: c(self.ui.surface),
            rounding: self.ui.rounding,
            cover,
        };
        let mut out = QOut::default();
        let mut zone_rect: Option<Rect> = None;
        let mut clear_user = false;
        let user_list: Vec<&Track> = self.queue.user.iter().collect();
        let up_list: Vec<&Track> = self.queue.upcoming().iter().take(200).collect();

        egui::ScrollArea::vertical().id_salt("queue_scroll").show(ui, |ui| {
            // text in the queue must not be selectable: pressing on it should start a drag
            ui.style_mut().interaction.selectable_labels = false;
            ui.label(RichText::new("now playing").color(muted));
            match &self.queue.current {
                Some(t) => {
                    ui.horizontal(|ui| {
                        thumb(ui, qc.art, qc.pending, qc.tx, t, cover * 1.15, qc.rounding.min(6.0), qc.surface, Sense::hover());
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(RichText::new(&t.title).strong().color(accent)).truncate());
                            ui.add(egui::Label::new(RichText::new(&t.artist).small().color(muted)).truncate());
                        });
                    });
                }
                None => {
                    ui.label("nothing yet");
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("next in queue").color(muted));
                if !user_list.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("clear").clicked() {
                            clear_user = true;
                        }
                    });
                }
            });
            for i in 0..user_list.len() {
                queue_row(ui, &mut qc, &user_list, true, i, &mut out);
            }
            // only while songs are being dragged: songs from the list, or (with nothing queued yet) rows from below
            let rows_from_list = egui::DragAndDrop::has_payload_of_type::<DragRows>(ui.ctx());
            if rows_from_list || (user_list.is_empty() && egui::DragAndDrop::has_payload_of_type::<QDrag>(ui.ctx())) {
                zone_rect = Some(queue_drop_zone(ui, accent, muted, &mut out, user_list.len()));
            }
            if !up_list.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("next from list").color(muted));
                for i in 0..up_list.len() {
                    queue_row(ui, &mut qc, &up_list, false, i, &mut out);
                }
            }
        });

        // one drop indicator for the whole queue, worked out from the pointer position
        if let Some(d) = egui::DragAndDrop::payload::<QDrag>(ui.ctx()) {
            let slots = std::mem::take(&mut out.slots);
            let ctx = ui.ctx().clone();
            if let Some(p) = ctx.pointer_latest_pos() {
                let inside_zone = zone_rect.map(|z| z.contains(p)).unwrap_or(false);
                let in_panel_x = slots.first().map(|(_, _, r)| p.x >= r.left() - 12.0 && p.x <= r.right() + 24.0).unwrap_or(false);
                let top = slots.iter().map(|(_, _, r)| r.top()).fold(f32::MAX, f32::min);
                let bottom = slots.iter().map(|(_, _, r)| r.bottom()).fold(f32::MIN, f32::max);
                if !inside_zone && in_panel_x && p.y >= top - 14.0 && p.y <= bottom + 14.0 {
                    // the row nearest to the pointer decides: above or below its middle
                    let nearest = slots
                        .iter()
                        .min_by(|a, b| (a.2.center().y - p.y).abs().partial_cmp(&(b.2.center().y - p.y).abs()).unwrap_or(std::cmp::Ordering::Equal));
                    if let Some(&(user, i, r)) = nearest {
                        let before = p.y < r.center().y;
                        let to = (user, if before { i } else { i + 1 });
                        let y = if before { r.top() } else { r.bottom() };
                        // moving a block next to itself changes nothing, so no line either
                        let same = d.user == user && to.1 >= d.idx && to.1 <= d.idx + d.count;
                        if !same {
                            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("queue_drop_line")));
                            painter.hline(r.x_range(), y, egui::Stroke::new(2.0_f32, accent));
                            if ctx.input(|i| i.pointer.any_released()) {
                                out.mv = Some((*d, to));
                            }
                        }
                    }
                }
            }
        }

        if clear_user {
            self.queue.user.clear();
        }
        if let Some(p) = out.info.take() {
            self.open_song_info(&p);
        }
        if let Some(i) = out.tags.take().and_then(|p| self.by_path.get(&p).copied()) {
            self.open_meta_win(&[i]);
        }
        if let Some(i) = out.find_match.take().and_then(|p| self.by_path.get(&p).copied()) {
            self.open_match_win(i);
        }
        if let Some(p) = out.share.take() {
            self.share_song(&p);
        }
        if let Some(p) = out.toggle_spin.take() {
            crate::config::SongFlags::toggle(&mut self.flags.spin, &[p]);
            self.flags_dirty = true;
        }
        if let Some(p) = out.toggle_private.take() {
            crate::config::SongFlags::toggle(&mut self.flags.private, &[p]);
            self.flags_dirty = true;
            self.sync_discord();
        }
        if let Some((g, col)) = out.group_color.take() {
            self.apply(Act::GroupColor(g, col));
        }
        if let Some(idx) = out.enqueue.take() {
            self.apply(Act::Enqueue(idx));
        }
        if let Some((from, to)) = out.mv {
            self.queue.move_range((from.user, from.idx), from.count, to);
        }
        if let Some((user, i)) = out.play_next {
            self.queue.move_range((user, i), 1, (true, 0));
        }
        if let Some(path) = out.like.take() {
            self.playlists.toggle_like(&path);
            self.playlists_dirty = true;
            self.data_version += 1;
        }
        if let Some((pi, path)) = out.add_pl.take() {
            if let Some(&li) = self.by_path.get(&path) {
                self.apply(Act::AddToPlaylist(pi, vec![li]));
            }
        }
        if let Some((user, i)) = out.remove {
            if user {
                self.queue.user.remove(i);
            } else {
                self.queue.remove_upcoming(i);
            }
        }
        if let Some((user, i)) = out.jump {
            if user {
                if let Some(t) = self.queue.user.remove(i) {
                    self.queue.from_user = true;
                    self.queue.current = Some(t.clone());
                    self.start_track(t);
                }
            } else if let Some(t) = self.queue.jump_upcoming(i) {
                self.start_track(t);
            }
        }
    }

    fn lyrics_tab(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let text = c(self.ui.text);
        let accent = self.accent_c();
        let base = self.ui.font_size;
        let (surface, rounding) = (c(self.ui.surface), self.ui.rounding);
        if self.queue.current.is_none() {
            ui.label(RichText::new("play something to see lyrics").color(muted));
            return;
        }
        let pos = self.position() + 0.05;
        let mut seek_to: Option<f32> = None;
        let mut refetch = false;
        let mut import = false;
        let mut new_cur = self.last_lyric;
        let playing = !self.paused;

        match &self.lyrics {
            None => {
                if self.lyrics_loading {
                    ui.label(RichText::new("looking for lyrics...").color(muted));
                } else {
                    ui.label(RichText::new("no lyrics found").color(muted));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("search online again").clicked() {
                            refetch = true;
                        }
                        if ui.button("load .ttml / .lrc...").clicked() {
                            import = true;
                        }
                    });
                }
            }
            Some(l) => {
                // a row of fixed height: a bare right-to-left layout would take the whole panel
                super::centered_row(ui, |ui| ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let more = mini_button(ui, "more", muted, text, surface, rounding);
                    let pid = ui.make_persistent_id("lyrics_more");
                    if more.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(pid));
                    }
                    egui::popup::popup_below_widget(ui, pid, &more, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                        ui.set_min_width(150.0);
                        let kind = if l.word_synced { " · by word" } else if l.synced { " · synced" } else { "" };
                        ui.label(RichText::new(format!("{}{kind}", l.source)).small().color(muted));
                        ui.separator();
                        if ui.button("search online again").clicked() {
                            refetch = true;
                        }
                        if ui.button("load .ttml / .lrc...").clicked() {
                            import = true;
                        }
                    });
                }));
                let cur = if l.synced {
                    l.lines.partition_point(|ln| ln.t <= pos).checked_sub(1)
                } else {
                    None
                };
                if l.word_synced && playing {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
                }
                // narrow panels get smaller words
                let base = base * (ui.available_width() / 290.0).clamp(0.65, 1.0);
                let sid = ui.make_persistent_id("lyrics_glide");
                let mut area = egui::ScrollArea::vertical().id_salt("lyrics_scroll").auto_shrink([false, false]);
                if let Some(y) = glide(ui, sid, self.last_lyric != cur) {
                    area = area.vertical_scroll_offset(y);
                }
                let mut target = None;
                let out = area.show(ui, |ui| {
                    ui.add_space(8.0);
                    let top = ui.min_rect().top();
                    let view = ui.clip_rect().height();
                    for (i, line) in l.lines.iter().enumerate() {
                        if !l.synced {
                            ui.label(RichText::new(&line.text).size(base * 1.1));
                            continue;
                        }
                        let active = Some(i) == cur;
                        let on = ui.ctx().animate_bool_with_time(egui::Id::new(("lyric_on", i)), active, 0.4);
                        let r = lyric_line(ui, line, pos, base * 1.3, on, text, muted, muted);
                        if active {
                            target = Some(r.rect.center().y - top - view / 2.0);
                        }
                        if r.clicked() {
                            seek_to = Some(line.t);
                        }
                        ui.add_space(4.0);
                    }
                    ui.add_space(view * 0.4);
                    new_cur = cur;
                });
                glide_store(ui, sid, out.state.offset.y, out.content_size.y - out.inner_rect.height(), target);
            }
        }
        let _ = accent;
        self.last_lyric = new_cur;
        if let Some(t) = seek_to {
            self.seek(t);
        }
        if refetch {
            self.refetch_lyrics();
        }
        if import {
            self.import_lyrics();
        }
    }

    fn info_tab(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let Some(t) = self.queue.current.clone() else {
            ui.label(RichText::new("nothing playing").color(muted));
            return;
        };
        let m = self.matches.get(&t.path).cloned();
        let mut edit = false;
        let mut rematch = false;
        let mut meta = false;
        let mut more = false;
        let mut share = false;
        egui::ScrollArea::vertical().id_salt("info_scroll").show(ui, |ui| {
            let w = ui.available_width();
            if let Some(tex) = &self.cover {
                ui.add(egui::Image::new((tex.id(), Vec2::splat(w))).rounding(6.0));
            }
            ui.add_space(8.0);
            ui.label(RichText::new(&t.title).heading().strong());
            ui.label(RichText::new(&t.artist).color(muted));
            if !t.album.is_empty() {
                let year = if t.year > 0 { format!(" ({})", t.year) } else { String::new() };
                ui.label(RichText::new(format!("{}{}", t.album, year)).color(muted));
            }
            ui.label(RichText::new(fmt_time(t.duration as f32)).small().color(muted));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                more = ui.button("more info").clicked();
                if super::shareable(&t) {
                    share = ui.button("share").clicked();
                }
                meta = ui.button("edit tags...").clicked();
            });
            ui.add_space(10.0);
            ui.separator();
            ui.label(RichText::new("last.fm match").color(muted));
            match &m {
                Some(m) => {
                    ui.label(format!("{} - {}", m.artist, m.title));
                    if !m.album.is_empty() {
                        ui.label(RichText::new(&m.album).small().color(muted));
                    }
                    ui.label(
                        RichText::new(if m.manual { "assigned manually" } else { "matched automatically" })
                            .small()
                            .color(muted),
                    );
                }
                None => {
                    ui.label(RichText::new("no match yet, scrobbles will use the file tags").small().color(muted));
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("edit match...").clicked() {
                    edit = true;
                }
                if ui.button("re-match").clicked() {
                    rematch = true;
                }
            });
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(&t.path).small().color(muted)).wrap());
        });
        if let Some(i) = self.by_path.get(&t.path).copied() {
            if edit {
                self.open_match_win(i);
            }
            if meta {
                self.open_meta_win(&[i]);
            }
        }
        if rematch {
            self.rematch(&t.path);
        }
        if more {
            self.open_song_info(&t.path);
        }
        if share {
            self.share_song(&t.path);
        }
    }
}
