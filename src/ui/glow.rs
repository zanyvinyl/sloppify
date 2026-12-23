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
            // brightened: the plain average of a cover is often dull or nearly black
            let [r, gr, b] = crate::gfx::vibrant([self.glow_cur[0] as u8, self.glow_cur[1] as u8, self.glow_cur[2] as u8]);
            Color32::from_rgb(r, gr, b)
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
        let base = self.glow_color(g);
        let strength = g.strength.clamp(0.0, 1.0);
        // a tight bright core inside two wide faint layers, so the light falls off without a visible edge
        for (reach, alpha) in [(2.0, 0.12), (1.1, 0.22), (0.45, 0.4)] {
            let shadow = Shadow { offset: Vec2::ZERO, blur: (g.radius * reach).max(1.0), spread: 0.0, color: base.gamma_multiply(alpha * strength) };
            painter.add(shadow.as_shape(rect, rounding));
        }
    }

    /// Glow around a line of text that is about to be drawn at `pos`.
    pub fn glow_text(&self, painter: &Painter, galley: &std::sync::Arc<egui::Galley>, pos: Pos2, g: &Glow) {
        let base = self.glow_color(g);
        let strength = g.strength.clamp(0.0, 1.0);
        let reach = (g.radius * 0.35).clamp(2.0, 12.0);
        // a wide faint light behind the whole line
        let area = Rect::from_min_size(pos, galley.size()).shrink2(Vec2::new(4.0, galley.size().y * 0.25));
        let shadow = Shadow { offset: Vec2::ZERO, blur: (g.radius * 1.2).max(4.0), spread: 0.0, color: base.gamma_multiply(0.16 * strength) };
        painter.add(shadow.as_shape(area, area.height() / 2.0));
        // then faint copies spread evenly over a disc (a spiral), denser and stronger near the letters
        const N: u32 = 56;
        for i in 0..N {
            let d = ((i as f32 + 0.5) / N as f32).sqrt();
            let ang = i as f32 * 2.399963;
            let off = Vec2::new(ang.cos(), ang.sin()) * reach * d;
            let col = base.gamma_multiply(0.075 * strength * (1.0 - 0.75 * d));
            painter.galley_with_override_text_color(pos + off, galley.clone(), col);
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
