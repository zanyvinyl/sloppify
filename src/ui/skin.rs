//! Pictures as button backgrounds.
//!
//! Buttons are drawn by egui as plain rectangles. When a profile has a button
//! picture, the theme gives buttons a special marker fill (see `theme::BTN_*`)
//! and after the frame is drawn every rectangle with that marker is switched
//! to a picture fill. That covers all buttons, menus and combo boxes without
//! touching the code that draws them.
use super::*;
use crate::gfx::Fx;
use crate::theme;
use eframe::egui::{Color32, LayerId, Rect, Shape};

/// Which part of the picture to show so it fills a rect of the given shape without stretching.
pub fn cover_uv(rect: Rect, tex_w: f32, tex_h: f32) -> Rect {
    let ra = rect.width() / rect.height().max(1.0);
    let ta = tex_w / tex_h.max(1.0);
    if ra > ta {
        let f = ta / ra; // wider than the picture: crop top and bottom
        Rect::from_min_max(egui::pos2(0.0, (1.0 - f) / 2.0), egui::pos2(1.0, (1.0 + f) / 2.0))
    } else {
        let f = ra / ta;
        Rect::from_min_max(egui::pos2((1.0 - f) / 2.0, 0.0), egui::pos2((1.0 + f) / 2.0, 1.0))
    }
}

impl App {
    pub fn apply_button_images(&mut self, ctx: &egui::Context) {
        let path = self.ui.button_image.clone();
        if path.is_empty() {
            return;
        }
        let time = ctx.input(|i| i.time);
        let tex = self
            .anim_fx(&path, Fx::plain(512, 0.0))
            .map(|a| (a.at(time).id(), a.size, a.animated()));
        if matches!(tex, Some((_, _, true))) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let solid = self.ui.button_opacity.clamp(0.0, 1.0);
        let fallback = c(self.ui.surface).gamma_multiply(solid);
        let layers: Vec<LayerId> = std::iter::once(LayerId::background())
            .chain(ctx.memory(|m| m.layer_ids().collect::<Vec<_>>()))
            .collect();
        ctx.graphics_mut(|g| {
            for id in layers {
                let Some(list) = g.get_mut(id) else { continue };
                let hits: Vec<(usize, f32)> = list
                    .all_entries()
                    .enumerate()
                    .filter_map(|(i, cs)| match &cs.shape {
                        Shape::Rect(r) => theme::is_btn_fill(r.fill).map(|k| (i, k)),
                        _ => None,
                    })
                    .collect();
                for (i, state) in hits {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        if let Shape::Rect(r) = &mut cs.shape {
                            match tex {
                                Some((tid, size, _)) => {
                                    r.fill = match state as i32 {
                                        0 => Color32::from_gray(235),
                                        1 => Color32::WHITE,
                                        _ => Color32::from_gray(180),
                                    }
                                    .gamma_multiply(solid);
                                    r.fill_texture_id = tid;
                                    r.uv = cover_uv(r.rect, size[0] as f32, size[1] as f32);
                                }
                                // picture not loaded (yet): show a plain button
                                None => r.fill = fallback,
                            }
                        }
                    });
                }
            }
        });
    }
}
