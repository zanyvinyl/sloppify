use crate::app::{App, Region};
use eframe::egui::{self, pos2, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2};

pub const ICON_NAMES: [&str; 18] = [
    "play", "pause", "prev", "next", "shuffle", "repeat", "repeat_one", "queue", "lyrics", "discord",
    "volume", "settings", "edit", "like", "info", "tools", "fullscreen", "fullscreen_exit",
];

pub fn paint_icon(p: &Painter, name: &str, c: Pos2, r: f32, col: Color32) {
    let st = Stroke::new((r * 0.16).max(1.4), col);
    let pt = |x: f32, y: f32| pos2(c.x + x * r, c.y + y * r);
    let tri = |a: Pos2, b: Pos2, d: Pos2| {
        p.add(Shape::convex_polygon(vec![a, b, d], col, Stroke::NONE));
    };
    let line = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts, st));
    };
    match name {
        "play" => tri(pt(-0.55, -0.85), pt(-0.55, 0.85), pt(0.9, 0.0)),
        "pause" => {
            p.rect_filled(Rect::from_min_max(pt(-0.7, -0.8), pt(-0.15, 0.8)), 1.0, col);
            p.rect_filled(Rect::from_min_max(pt(0.15, -0.8), pt(0.7, 0.8)), 1.0, col);
        }
        "prev" => {
            p.rect_filled(Rect::from_min_max(pt(-0.9, -0.8), pt(-0.6, 0.8)), 0.5, col);
            tri(pt(0.9, -0.8), pt(0.9, 0.8), pt(-0.5, 0.0));
        }
        "next" => {
            p.rect_filled(Rect::from_min_max(pt(0.6, -0.8), pt(0.9, 0.8)), 0.5, col);
            tri(pt(-0.9, -0.8), pt(-0.9, 0.8), pt(0.5, 0.0));
        }
        "shuffle" => {
            line(vec![pt(-1.0, -0.5), pt(-0.3, -0.5), pt(0.3, 0.5), pt(0.6, 0.5)]);
            line(vec![pt(-1.0, 0.5), pt(-0.3, 0.5), pt(0.3, -0.5), pt(0.6, -0.5)]);
            tri(pt(0.55, 0.15), pt(1.0, 0.5), pt(0.55, 0.85));
            tri(pt(0.55, -0.85), pt(1.0, -0.5), pt(0.55, -0.15));
        }
        "repeat" | "repeat_one" => {
            line(vec![pt(0.4, -0.55), pt(-0.7, -0.55), pt(-1.0, -0.25), pt(-1.0, 0.15)]);
            line(vec![pt(-0.4, 0.55), pt(0.7, 0.55), pt(1.0, 0.25), pt(1.0, -0.15)]);
            tri(pt(0.35, -0.9), pt(0.95, -0.55), pt(0.35, -0.2));
            tri(pt(-0.35, 0.9), pt(-0.95, 0.55), pt(-0.35, 0.2));
            if name == "repeat_one" {
                p.text(c, Align2::CENTER_CENTER, "1", FontId::proportional(r * 0.95), col);
            }
        }
        "queue" => {
            line(vec![pt(-1.0, -0.6), pt(1.0, -0.6)]);
            line(vec![pt(-1.0, 0.0), pt(1.0, 0.0)]);
            line(vec![pt(-1.0, 0.6), pt(0.1, 0.6)]);
        }
        "lyrics" => {
            p.rect_stroke(Rect::from_min_max(pt(-1.0, -0.8), pt(1.0, 0.4)), r * 0.2, st);
            line(vec![pt(-0.5, 0.4), pt(-0.7, 0.95), pt(0.0, 0.4)]);
            line(vec![pt(-0.6, -0.4), pt(0.6, -0.4)]);
            line(vec![pt(-0.6, 0.0), pt(0.2, 0.0)]);
        }
        "discord" => {
            p.rect_stroke(Rect::from_min_max(pt(-1.0, -0.55), pt(1.0, 0.6)), r * 0.5, st);
            p.circle_filled(pt(-0.4, 0.02), r * 0.17, col);
            p.circle_filled(pt(0.4, 0.02), r * 0.17, col);
        }
        "volume" => {
            p.rect_filled(Rect::from_min_max(pt(-1.0, -0.35), pt(-0.5, 0.35)), 0.5, col);
            p.add(Shape::convex_polygon(vec![pt(-0.5, -0.35), pt(0.1, -0.8), pt(0.1, 0.8), pt(-0.5, 0.35)], col, Stroke::NONE));
            line(vec![pt(0.4, -0.35), pt(0.55, 0.0), pt(0.4, 0.35)]);
            line(vec![pt(0.7, -0.6), pt(0.95, 0.0), pt(0.7, 0.6)]);
        }
        "settings" => {
            p.circle_stroke(c, r * 0.58, st);
            p.circle_stroke(c, r * 0.22, st);
            let thick = Stroke::new(r * 0.32, col);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * r * 0.72, c + d * r * 0.98], thick);
            }
        }
        "edit" => {
            p.line_segment([pt(-0.55, 0.55), pt(0.65, -0.65)], Stroke::new(r * 0.38, col));
            tri(pt(-0.95, 0.95), pt(-0.9, 0.45), pt(-0.45, 0.9));
        }
        "like" => {
            p.circle_filled(pt(-0.38, -0.25), r * 0.4, col);
            p.circle_filled(pt(0.38, -0.25), r * 0.4, col);
            p.add(Shape::convex_polygon(vec![pt(-0.76, -0.05), pt(0.76, -0.05), pt(0.0, 0.9)], col, Stroke::NONE));
        }
        "profile" => {
            p.circle_filled(pt(0.0, -0.4), r * 0.4, col);
            let mut pts = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.0 * std::f32::consts::PI;
                pts.push(pt(t.cos() * 0.9, 1.0 - t.sin() * 0.7));
            }
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        "tools" => {
            // a wrench: a thick handle and an open ring at the top right
            p.line_segment([pt(-0.75, 0.75), pt(0.1, -0.1)], Stroke::new((r * 0.3).max(2.0), col));
            let centre = (0.42_f32, -0.42_f32);
            let arc: Vec<Pos2> = (0..=18)
                .map(|i| {
                    let a = (50.0 + i as f32 * 14.0).to_radians();
                    pt(centre.0 + a.cos() * 0.45, centre.1 - a.sin() * 0.45)
                })
                .collect();
            line(arc);
        }
        "info" => {
            p.circle_stroke(c, r * 0.95, st);
            p.circle_filled(pt(0.0, -0.45), r * 0.12, col);
            line(vec![pt(0.0, -0.1), pt(0.0, 0.55)]);
        }
        "fullscreen" => {
            // four corners pointing outwards
            line(vec![pt(-1.0, -0.4), pt(-1.0, -1.0), pt(-0.4, -1.0)]);
            line(vec![pt(0.4, -1.0), pt(1.0, -1.0), pt(1.0, -0.4)]);
            line(vec![pt(1.0, 0.4), pt(1.0, 1.0), pt(0.4, 1.0)]);
            line(vec![pt(-0.4, 1.0), pt(-1.0, 1.0), pt(-1.0, 0.4)]);
        }
        "fullscreen_exit" => {
            // four corners pointing inwards
            line(vec![pt(-1.0, -0.35), pt(-0.35, -0.35), pt(-0.35, -1.0)]);
            line(vec![pt(0.35, -1.0), pt(0.35, -0.35), pt(1.0, -0.35)]);
            line(vec![pt(1.0, 0.35), pt(0.35, 0.35), pt(0.35, 1.0)]);
            line(vec![pt(-0.35, 1.0), pt(-0.35, 0.35), pt(-1.0, 0.35)]);
        }
        "plus" => {
            line(vec![pt(-0.8, 0.0), pt(0.8, 0.0)]);
            line(vec![pt(0.0, -0.8), pt(0.0, 0.8)]);
        }
        _ => {}
    }
}

impl App {
    pub fn icon_button(&mut self, ui: &mut egui::Ui, name: &str, size: f32, color: Color32) -> egui::Response {
        self.icon_button_ex(ui, name, size, color, None)
    }

    /// A button with a player icon and a text next to it (the icon is the same one the player uses,
    /// including a custom picture the profile may have set for it).
    pub fn icon_text_button(&mut self, ui: &mut egui::Ui, name: &str, label: &str, color: Color32) -> egui::Response {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
        let pad = ui.spacing().button_padding;
        let icon_d = galley.size().y.max(16.0) + 2.0;
        let h = (galley.size().y + pad.y * 2.0).max(32.0);
        let w = pad.x * 2.0 + icon_d + 6.0 + galley.size().x;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        let vis = *ui.style().interact(&resp);
        ui.painter().rect(rect, vis.rounding, vis.weak_bg_fill, vis.bg_stroke);
        let ir = Rect::from_min_size(egui::pos2(rect.left() + pad.x, rect.center().y - icon_d / 2.0), Vec2::splat(icon_d));
        let mut done = false;
        if let Some(path) = self.ui.icons.get(name).cloned() {
            let t = ui.ctx().input(|i| i.time);
            if let Some(a) = self.anim(&path, 128, 0.0) {
                let tex = a.at(t).id();
                let [iw, ih] = a.size;
                let fit = (icon_d / iw.max(ih) as f32).min(10.0);
                let sz = Vec2::new(iw as f32 * fit, ih as f32 * fit);
                egui::Image::new((tex, sz)).paint_at(ui, Rect::from_center_size(ir.center(), sz));
                done = true;
            }
        }
        if !done {
            paint_icon(ui.painter(), name, ir.center(), icon_d * 0.42 * self.ui.icon_scale, color);
        }
        let tp = egui::pos2(ir.right() + 6.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(tp, galley, color);
        resp.on_hover_cursor(CursorIcon::PointingHand)
    }

    pub fn icon_button_ex(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        size: f32,
        color: Color32,
        bg: Option<Color32>,
    ) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        self.regions.push((Region::Icon(name.to_string()), rect));
        let anim = self.ui.anim.clone();
        let target = if !anim.enabled {
            1.0
        } else if resp.is_pointer_button_down_on() {
            anim.press_scale
        } else if resp.hovered() {
            anim.hover_scale
        } else {
            1.0
        };
        let k = if anim.enabled {
            ui.ctx().animate_value_with_time(resp.id.with("scale"), target, (anim.speed_ms / 1000.0).max(0.001))
        } else {
            1.0
        };
        if resp.hovered() {
            ui.output_mut(|o| o.cursor_icon = CursorIcon::PointingHand);
        }
        let center = rect.center();
        if let Some(b) = bg {
            // the round button behind the glyph; the play button can have its own shape and picture
            let half = size * 0.5 * k;
            let r = Rect::from_center_size(center, Vec2::splat(half * 2.0));
            let is_play = name == "play" || name == "pause";
            let rounding = if !is_play {
                half
            } else {
                match self.ui.play_shape.as_str() {
                    "square" => 4.0,
                    "rounded" => half * 0.45,
                    _ => half,
                }
            };
            if is_play {
                if let Some(g) = self.player_glow("play") {
                    self.glow_rect(ui.painter(), r, rounding, &g);
                }
            }
            let mut drawn = false;
            if is_play && !self.ui.play_image.is_empty() {
                let t = ui.ctx().input(|i| i.time);
                let pi = self.ui.play_image.clone();
                if let Some(a) = self.anim_fx(&pi, crate::gfx::Fx::plain(512, 0.0)) {
                    let tex = a.at(t).id();
                    let animated = a.animated();
                    let uv = super::skin::cover_uv(r, a.size[0] as f32, a.size[1] as f32);
                    let mut shape = egui::epaint::RectShape::filled(r, rounding, if resp.hovered() { Color32::WHITE } else { Color32::from_gray(235) });
                    shape.fill_texture_id = tex;
                    shape.uv = uv;
                    ui.painter().add(egui::Shape::Rect(shape));
                    if animated {
                        ui.ctx().request_repaint();
                    }
                    drawn = true;
                }
            }
            if !drawn {
                ui.painter().rect_filled(r, rounding, b);
            }
        }
        let glyph = size * if bg.is_some() { 0.24 } else { 0.3 } * k * self.ui.icon_scale;
        let col = if resp.hovered() && bg.is_none() {
            Color32::from_rgb(
                color.r().saturating_add(40),
                color.g().saturating_add(40),
                color.b().saturating_add(40),
            )
        } else {
            color
        };
        if let Some(path) = self.ui.icons.get(name).cloned() {
            let t = ui.ctx().input(|i| i.time);
            let muted_col = crate::theme::c(self.ui.muted);
            let inactive_alpha = self.ui.icon_inactive_alpha.clamp(0.0, 1.0);
            if let Some(a) = self.anim(&path, 128, 0.0) {
                let tex = a.at(t);
                let [w, h] = a.size;
                let side = glyph * 2.0;
                let fit = (side / w.max(h) as f32).min(10.0);
                let sz = Vec2::new(w as f32 * fit, h as f32 * fit);
                if a.animated() {
                    ui.ctx().request_repaint();
                }
                let inactive = bg.is_none() && color == muted_col;
                let want = if inactive {
                    let base = inactive_alpha;
                    if resp.hovered() { (base + 0.3).min(1.0) } else { base }
                } else {
                    1.0
                };
                let a = ui.ctx().animate_value_with_time(resp.id.with("inactive"), want, 0.12);
                egui::Image::new((tex.id(), sz))
                    .tint(Color32::from_white_alpha((a * 255.0) as u8))
                    .paint_at(ui, Rect::from_center_size(center, sz));
                return resp;
            }
        }
        paint_icon(ui.painter(), name, center, glyph, if bg.is_some() { color } else { col });
        resp
    }
}
