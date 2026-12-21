//! Glow around elements, text and pictures.
use super::*;
use crate::config::Glow;
use eframe::egui::{Color32, Painter, Pos2, Rect, Shadow, Vec2};

impl App {
    /// Moves the cover glow colour a bit towards the current cover. Call once per frame.
    pub fn update_glow_color(&mut self, ctx: &egui::Context) {
        let target = self.cover_color.unwrap_or([255, 255, 255]).map(|v| v as f32);
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let k = 1.0 - (-dt * 3.0).exp();
        let mut moving = false;
        for i in 0..3 {
            let d = target[i] - self.glow_cur[i];
            if d.abs() > 0.5 {
                self.glow_cur[i] += d * k;
                moving = true;
            } else {
                self.glow_cur[i] = target[i];
            }
        }
        if moving {
            ctx.request_repaint();
        }
    }

    pub fn glow_color(&self, g: &Glow) -> Color32 {
        if g.from_cover {
            Color32::from_rgb(self.glow_cur[0] as u8, self.glow_cur[1] as u8, self.glow_cur[2] as u8)
        } else {
            Color32::from_rgb(g.color[0], g.color[1], g.color[2])
        }
    }

    /// The glow set for a part of the player ("bar_cover", "play", "title", "artist"), when it is switched on.
    pub fn player_glow(&self, key: &str) -> Option<Glow> {
        self.ui.glow.get(key).filter(|g| g.on).cloned()
    }

    /// Soft glow behind a rectangle (or a disc when `rounding` is half the size).
    pub fn glow_rect(&self, painter: &Painter, rect: Rect, rounding: f32, g: &Glow) {
        let col = self.glow_color(g).linear_multiply(g.strength.clamp(0.0, 1.0));
        let shadow = Shadow { offset: Vec2::ZERO, blur: g.radius.max(1.0), spread: g.radius * 0.3, color: col };
        painter.add(shadow.as_shape(rect, rounding));
    }

    /// Glow around a line of text that is about to be drawn at `pos`.
    pub fn glow_text(&self, painter: &Painter, galley: &std::sync::Arc<egui::Galley>, pos: Pos2, g: &Glow) {
        let base = self.glow_color(g);
        // many faint copies on rings of growing size blur into a smooth halo
        let reach = (g.radius * 0.5).clamp(2.0, 10.0);
        let rings: [(f32, u32); 4] = [(0.3, 8), (0.6, 14), (0.85, 20), (1.0, 26)];
        let a = ((g.strength.clamp(0.0, 1.0)) * 34.0).max(6.0) as u8;
        let col = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a);
        for (f, n) in rings {
            for i in 0..n {
                let ang = i as f32 / n as f32 * std::f32::consts::TAU;
                let off = Vec2::new(ang.cos(), ang.sin()) * reach * f;
                painter.galley_with_override_text_color(pos + off, galley.clone(), col);
            }
        }
    }

    /// The blurred picture-shaped halo of a sticker image: (texture, padding as a share of the picture width / height).
    pub fn glow_texture(&mut self, ctx: &egui::Context, path: &str, radius: f32) -> Option<(egui::TextureHandle, Vec2)> {
        let key = format!("{path}|{:.0}", radius);
        if !self.glow_tex.contains_key(&key) {
            let made = crate::gfx::glow_mask(path, radius).map(|(img, pad)| {
                let ratio = Vec2::new(
                    pad as f32 / (img.size[0] as f32 - 2.0 * pad as f32).max(1.0),
                    pad as f32 / (img.size[1] as f32 - 2.0 * pad as f32).max(1.0),
                );
                (ctx.load_texture(format!("glow:{key}"), img, egui::TextureOptions::LINEAR), ratio)
            });
            self.glow_tex.insert(key.clone(), made);
        }
        self.glow_tex.get(&key).cloned().flatten()
    }
}
