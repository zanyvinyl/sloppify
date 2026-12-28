//! The controls of the editor. The window has the colours of the theme, but what is written on it always stands out, so
//! the editor stays readable whatever look is being made.
use super::icons::paint_plain;
use crate::theme::{c, mix};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Id, Layout, Rect, Response, RichText, Rounding, Sense, Stroke, TextStyle, Ui};
use std::cell::Cell;

/// The colours of the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    bg: Color32,
    card: Color32,
    line: Color32,
    text: Color32,
    muted: Color32,
    /// text boxes and slider rails
    well: Color32,
    /// buttons: at rest, under the pointer, pressed
    button: [Color32; 3],
}

impl Look {
    /// Everything is worked out from the background, so it fits to it and can be told apart from it. The text colours of
    /// the theme are only used where they can be read.
    fn new(background: [u8; 3], text: [u8; 3], muted: [u8; 3]) -> Self {
        let bg = c(background);
        let ink = if light(bg) { Color32::from_gray(16) } else { Color32::from_gray(245) };
        let step = |t: f32| mix(bg, ink, t);
        let readable = |own: [u8; 3], least: f32, other: Color32| if contrast(c(own), bg) >= least { c(own) } else { other };
        Self {
            bg,
            card: step(0.05),
            line: step(0.17),
            text: readable(text, 7.0, ink),
            muted: readable(muted, 4.5, step(0.68)),
            well: mix(bg, if light(bg) { Color32::WHITE } else { Color32::BLACK }, 0.35),
            button: [step(0.13), step(0.21), step(0.28)],
        }
    }
}

thread_local!(static LOOK: Cell<Look> = Cell::new(Look::new([24, 25, 29], [238, 239, 242], [154, 157, 168])));

/// Takes over the colours of the theme. Called before the editor is drawn.
pub fn follow_theme(background: [u8; 3], text: [u8; 3], muted: [u8; 3]) {
    LOOK.set(Look::new(background, text, muted));
}

pub fn bg() -> Color32 {
    LOOK.get().bg
}
fn card() -> Color32 {
    LOOK.get().card
}
pub fn line() -> Color32 {
    LOOK.get().line
}
pub fn text() -> Color32 {
    LOOK.get().text
}
pub fn muted() -> Color32 {
    LOOK.get().muted
}

/// how bright a colour looks, from 0 to 1
fn luminance(col: Color32) -> f32 {
    let f = |v: u8| egui::ecolor::linear_f32_from_gamma_u8(v);
    0.2126 * f(col.r()) + 0.7152 * f(col.g()) + 0.0722 * f(col.b())
}

/// how well two colours can be told apart, from 1 to 21 (as in the web's accessibility rules)
fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// whether dark text is the better one on this colour
fn light(col: Color32) -> bool {
    contrast(col, Color32::from_gray(16)) > contrast(col, Color32::from_gray(245))
}

const ROW: f32 = 26.0;
/// how much of a row the name takes
const LABEL: f32 = 0.42;

/// The highlight colour of the editor: the one of the theme, unless it would hardly show.
pub fn accent(theme: [u8; 3]) -> Color32 {
    if contrast(c(theme), bg()) >= 2.5 {
        c(theme)
    } else if light(bg()) {
        Color32::from_rgb(30, 80, 190)
    } else {
        Color32::from_rgb(122, 170, 255)
    }
}

/// black or white, whichever can be read on `on`
pub fn ink(on: Color32) -> Color32 {
    if 0.3 * on.r() as f32 + 0.59 * on.g() as f32 + 0.11 * on.b() as f32 > 140.0 { Color32::from_gray(16) } else { Color32::WHITE }
}

pub fn faint(c: Color32, strength: f32) -> Color32 {
    c.gamma_multiply(strength)
}

/// Gives everything added to `ui` from here on the look of the editor.
pub fn dress(ui: &mut Ui, accent: Color32) {
    let s = ui.style_mut();
    let look = LOOK.get();
    let mut v = if light(look.bg) { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.override_text_color = None;
    v.extreme_bg_color = look.well;
    v.window_fill = look.bg;
    v.panel_fill = look.bg;
    v.window_stroke = Stroke::new(1.0_f32, look.line);
    v.selection.bg_fill = accent;
    v.selection.stroke = Stroke::new(1.0_f32, ink(accent));
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    for (w, fill) in [
        (&mut v.widgets.noninteractive, card()),
        (&mut v.widgets.inactive, look.button[0]),
        (&mut v.widgets.hovered, look.button[1]),
        (&mut v.widgets.active, look.button[2]),
        (&mut v.widgets.open, look.button[1]),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.rounding = Rounding::same(6.0);
        w.fg_stroke = Stroke::new(1.0_f32, text());
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line());
    s.visuals = v;
    s.text_styles = [(TextStyle::Heading, 17.0), (TextStyle::Body, 13.5), (TextStyle::Button, 13.5), (TextStyle::Small, 11.5)]
        .into_iter()
        .map(|(t, size)| (t, FontId::proportional(size)))
        .chain([(TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace))])
        .collect();
    s.interaction.selectable_labels = false;
    s.spacing.item_spacing = vec2(6.0, 6.0);
    s.spacing.button_padding = vec2(9.0, 4.0);
    s.spacing.interact_size = vec2(24.0, 24.0);
    s.spacing.slider_rail_height = 5.0;
    s.spacing.scroll = egui::style::ScrollStyle::thin();
}

/// A card with a name above its rows.
pub fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none().fill(card()).rounding(9.0).inner_margin(egui::Margin::symmetric(12.0, 10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).strong().color(text()));
        }
        add(ui);
    });
    ui.add_space(4.0);
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(muted())).wrap());
}

/// writes `text` into `area`, cut off with "..." when it is too long
fn write(ui: &Ui, area: Rect, text: &str, color: Color32, right: bool) -> bool {
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), area.width(), TextStyle::Body);
    let x = if right { area.right() - galley.size().x } else { area.left() };
    let cut = galley.elided;
    ui.painter().galley_with_override_text_color(pos2(x, area.center().y - galley.size().y / 2.0), galley, color);
    cut
}

/// A name on the left and room for a control on the right (filled from the right).
fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let split = rect.left() + rect.width() * LABEL;
    if write(ui, Rect::from_min_max(rect.min, pos2(split - 6.0, rect.bottom())), label, text(), false) {
        resp.on_hover_text(label);
    }
    let right = Rect::from_min_max(pos2(split, rect.top()), rect.max);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center))))
}

/// A small button with one of the built-in icons.
pub fn icon_button(ui: &mut Ui, name: &str, size: f32, enabled: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, faint(text(), 0.1));
    }
    let col = if !enabled { faint(muted(), 0.35) } else if resp.hovered() { text() } else { muted() };
    paint_plain(ui.painter(), name, rect.center(), size * 0.3, col);
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

/// The arrow that brings back the usual value. Its place stays empty while there is nothing to bring back.
fn reset_button(ui: &mut Ui, changed: bool) -> bool {
    if changed {
        icon_button(ui, "reset", 20.0, true, "back to the default").clicked()
    } else {
        ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
        false
    }
}

/// A slider, its number (which can be typed), and the way back to `usual`.
pub fn slide<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut N, range: std::ops::RangeInclusive<N>, usual: N) {
    let span = range.end().to_f64() - range.start().to_f64();
    let whole = N::INTEGRAL || span > 30.0;
    row(ui, label, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // (compared the way it is shown: a slider rarely lands on exactly the same fraction)
        let off = (value.to_f64() - usual.to_f64()).abs() > if whole { 0.5 } else { 0.005 };
        if reset_button(ui, off) {
            *value = usual;
        }
        let number = egui::DragValue::new(value).range(range.clone()).speed(span / 300.0).max_decimals(if whole { 0 } else { 2 });
        ui.add_sized([44.0, 22.0], number);
        ui.spacing_mut().slider_width = (ui.available_width() - 4.0).max(30.0);
        ui.add(egui::Slider::new(value, range).show_value(false));
    });
}

/// A switch. The whole row can be clicked.
pub fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let cut = write(ui, Rect::from_min_max(rect.min, pos2(rect.right() - 44.0, rect.bottom())), label, text(), false);
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.1);
    let track = Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(34.0, 18.0));
    let accent = ui.visuals().selection.bg_fill;
    let off = ui.style().interact(&resp).bg_fill;
    ui.painter().rect_filled(track, 9.0, egui::lerp(egui::Rgba::from(off)..=egui::Rgba::from(accent), t));
    let knob = egui::lerp((track.left() + 9.0)..=(track.right() - 9.0), t);
    ui.painter().circle_filled(pos2(knob, track.center().y), 6.5, if *on { ink(accent) } else { muted() });
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if cut { resp.on_hover_text(label) } else { resp }
}

/// A button that stays lit while it is chosen.
pub fn pill(ui: &mut Ui, on: bool, label: &str) -> Response {
    let accent = ui.visuals().selection.bg_fill;
    let b = if on { egui::Button::new(RichText::new(label).color(ink(accent))).fill(accent) } else { egui::Button::new(label) };
    ui.add(b.wrap_mode(egui::TextWrapMode::Extend)).on_hover_cursor(CursorIcon::PointingHand)
}

/// One of a few things.
pub fn choice<T: PartialEq + Clone>(ui: &mut Ui, label: &str, value: &mut T, options: &[(T, &str)]) {
    if !label.is_empty() {
        ui.label(label);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (v, name) in options {
            if pill(ui, value == v, name).clicked() {
                *value = v.clone();
            }
        }
    });
    ui.add_space(2.0);
}

#[derive(PartialEq)]
pub enum Picked {
    Nothing,
    Choose,
    Clear,
}

/// A picture or another file: its name, a button to choose one and a button to go without.
pub fn file(ui: &mut Ui, label: &str, path: &str, none: &str) -> Picked {
    row(ui, label, |ui| {
        let mut did = Picked::Nothing;
        if !path.is_empty() && icon_button(ui, "close", 20.0, true, "remove").clicked() {
            did = Picked::Clear;
        }
        if ui.button("choose...").clicked() {
            did = Picked::Choose;
        }
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| none.to_string());
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        write(ui, area, &name, muted(), true);
        if !path.is_empty() {
            resp.on_hover_text(path);
        }
        did
    })
}

/// Lets a colour take its value from the album cover instead.
pub enum Follow<'a> {
    None,
    Flag(&'a mut bool),
    Key(&'a mut std::collections::BTreeSet<String>, &'a str),
}

/// A colour. Its swatch opens a picker below it (`open` is the one that is open).
pub fn color(ui: &mut Ui, id: &str, label: &str, col: &mut [u8; 3], open: &mut Option<String>, follow: Follow) {
    let mut on = match &follow {
        Follow::Key(set, k) => set.contains(*k),
        Follow::Flag(b) => **b,
        Follow::None => false,
    };
    let is_open = open.as_deref() == Some(id);
    row(ui, label, |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::click());
        let ring = if is_open || resp.hovered() { text() } else { line() };
        ui.painter().rect(rect, 5.0, Color32::from_rgb(col[0], col[1], col[2]), Stroke::new(if is_open { 2.0_f32 } else { 1.0_f32 }, ring));
        if !on && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *open = if is_open { None } else { Some(id.to_string()) };
        }
        if !matches!(follow, Follow::None) {
            if pill(ui, on, "cover").on_hover_text("take the colour from the album cover").clicked() {
                on = !on;
                match follow {
                    Follow::Key(set, k) if on => {
                        set.insert(k.to_string());
                    }
                    Follow::Key(set, k) => {
                        set.remove(k);
                    }
                    Follow::Flag(flag) => *flag = on,
                    Follow::None => {}
                }
            }
        }
        if !on {
            let hex = format!("#{:02x}{:02x}{:02x}", col[0], col[1], col[2]);
            ui.label(RichText::new(hex).monospace().color(muted()));
        }
    });
    // while the cover decides there is nothing to pick
    if is_open && !on {
        picker(ui, id, col);
    }
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn rgb_to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|x| x as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, if max <= 0.0 { 0.0 } else { d / max }, max)
}

/// A colour picker that lives entirely inside the window it is in (no popups).
fn picker(ui: &mut Ui, id: &str, col: &mut [u8; 3]) {
    let key = Id::new(("picker", id));
    // hue and saturation are remembered, since black and grey do not have them
    let saved: Option<([u8; 3], f32, f32, f32)> = ui.data(|d| d.get_temp(key));
    let (mut h, mut s, mut v) = match saved {
        Some((rgb, h, s, v)) if rgb == *col => (h, s, v),
        _ => rgb_to_hsv(*col),
    };
    let w = ui.available_width();
    let mut changed = false;
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);

    let (sv, resp) = ui.allocate_exact_size(vec2(w, 130.0), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos() {
        s = ((p.x - sv.left()) / sv.width()).clamp(0.0, 1.0);
        v = 1.0 - ((p.y - sv.top()) / sv.height()).clamp(0.0, 1.0);
        changed = true;
    }
    const N: u32 = 16;
    let mut mesh = egui::Mesh::default();
    for y in 0..=N {
        for x in 0..=N {
            let (fx, fy) = (x as f32 / N as f32, y as f32 / N as f32);
            mesh.colored_vertex(pos2(sv.left() + fx * sv.width(), sv.top() + fy * sv.height()), rgb(hsv_to_rgb(h, fx, 1.0 - fy)));
        }
    }
    for y in 0..N {
        for x in 0..N {
            let i = y * (N + 1) + x;
            mesh.add_triangle(i, i + 1, i + N + 1);
            mesh.add_triangle(i + 1, i + N + 2, i + N + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));

    let (bar, resp) = ui.allocate_exact_size(vec2(w, 14.0), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos() {
        h = ((p.x - bar.left()) / bar.width()).clamp(0.0, 0.999);
        changed = true;
    }
    let mut mesh = egui::Mesh::default();
    for i in 0..=36u32 {
        let f = i as f32 / 36.0;
        let c = rgb(hsv_to_rgb(f.min(0.999), 1.0, 1.0));
        let x = bar.left() + f * bar.width();
        mesh.colored_vertex(pos2(x, bar.top()), c);
        mesh.colored_vertex(pos2(x, bar.bottom()), c);
    }
    for i in 0..36u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));

    if changed {
        *col = hsv_to_rgb(h, s, v);
    }
    let dot = pos2(sv.left() + s * sv.width(), sv.top() + (1.0 - v) * sv.height());
    ui.painter().circle(dot, 6.0, rgb(*col), Stroke::new(3.0_f32, Color32::BLACK));
    ui.painter().circle_stroke(dot, 6.0, Stroke::new(1.5_f32, Color32::WHITE));
    let hx = bar.left() + h * bar.width();
    ui.painter().rect_stroke(Rect::from_center_size(pos2(hx, bar.center().y), vec2(6.0, 18.0)), 2.0, Stroke::new(2.0_f32, Color32::WHITE));

    // hex code
    let hex_key = key.with("hex");
    let now = format!("#{:02x}{:02x}{:02x}", col[0], col[1], col[2]);
    let mut text: String = ui.data(|d| d.get_temp(hex_key)).unwrap_or_else(|| now.clone());
    let field = ui
        .horizontal(|ui| {
            ui.label(RichText::new("hex").color(muted()));
            ui.add(egui::TextEdit::singleline(&mut text).id(hex_key).desired_width(80.0))
        })
        .inner;
    if field.changed() {
        let t = text.trim().trim_start_matches('#');
        if t.len() == 6 && t.is_ascii() {
            if let Ok(n) = u32::from_str_radix(t, 16) {
                *col = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
                (h, s, v) = rgb_to_hsv(*col);
            }
        }
    }
    if !field.has_focus() {
        text = format!("#{:02x}{:02x}{:02x}", col[0], col[1], col[2]);
    }
    ui.data_mut(|d| {
        d.insert_temp(hex_key, text);
        d.insert_temp(key, (*col, h, s, v));
    });
    ui.add_space(4.0);
}

/// An entry of the list of pages.
pub fn page_tab(ui: &mut Ui, on: bool, icon: &str, label: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
    let accent = ui.visuals().selection.bg_fill;
    if on || resp.hovered() {
        ui.painter().rect_filled(rect, 7.0, if on { faint(accent, 0.2) } else { faint(text(), 0.05) });
    }
    let col = if on { accent } else { muted() };
    paint_plain(ui.painter(), icon, pos2(rect.left() + 15.0, rect.center().y), 6.5, col);
    ui.painter().text(pos2(rect.left() + 29.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.0), if on { text() } else { muted() });
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_picker() {
        for c in [[0, 0, 0], [255, 255, 255], [255, 146, 98], [12, 200, 7], [90, 90, 91], [1, 2, 250]] {
            let (h, s, v) = rgb_to_hsv(c);
            assert_eq!(hsv_to_rgb(h, s, v), c);
        }
        follow_theme([15, 15, 15], [255, 255, 255], [179, 179, 179]);
        assert_eq!(accent([10, 10, 30]), Color32::from_rgb(122, 170, 255), "too dark to see");
        assert_eq!(accent([255, 146, 98]), Color32::from_rgb(255, 146, 98));
        follow_theme([250, 250, 250], [0, 0, 0], [90, 90, 90]);
        assert_eq!(accent([255, 250, 200]), Color32::from_rgb(30, 80, 190), "too light to see");
        assert_eq!((ink(Color32::WHITE), ink(Color32::BLACK)), (Color32::from_gray(16), Color32::WHITE));
    }

    #[test]
    fn the_editor_can_be_read_on_any_background() {
        for bg in [[0, 0, 0], [15, 15, 15], [255, 255, 255], [250, 240, 200], [90, 20, 120], [128, 128, 128], [255, 0, 0], [20, 60, 200]] {
            // (the worst case: text in the colour of the background)
            for own in [bg, [255, 255, 255], [0, 0, 0]] {
                let l = Look::new(bg, own, own);
                assert_eq!(l.bg, c(bg), "it is the colour of the theme");
                assert!(contrast(l.text, l.bg) >= 4.5, "text on {bg:?}: {}", contrast(l.text, l.bg));
                assert!(contrast(l.text, l.button[0]) >= 3.0, "buttons on {bg:?}: {}", contrast(l.text, l.button[0]));
                assert!(contrast(l.muted, l.bg) >= 2.0, "small text on {bg:?}: {}", contrast(l.muted, l.bg));
                assert!(l.card != l.bg && l.line != l.card);
            }
        }
        // the colours of the theme are kept where they are fine
        let l = Look::new([15, 15, 15], [250, 250, 240], [179, 179, 179]);
        assert_eq!((l.text, l.muted), (c([250, 250, 240]), c([179, 179, 179])));
    }
}
