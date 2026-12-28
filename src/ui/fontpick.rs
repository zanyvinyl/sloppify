//! The font selector: every font is listed with its name written in that font.
use crate::app::App;
use crate::dialog::Kind;
use ab_glyph::{Font, FontRef, ScaleFont};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, RichText, Sense, TextureHandle};

/// Draws `text` with the given font into a white picture (tinted when shown).
fn render(bytes: &[u8], text: &str, px: f32) -> Option<egui::ColorImage> {
    let font = FontRef::try_from_slice(bytes).ok()?;
    // symbol and foreign-script fonts cannot spell their own name
    if text.chars().any(|ch| ch.is_alphabetic() && font.glyph_id(ch).0 == 0) {
        return None;
    }
    let scaled = font.as_scaled(px);
    let height = (scaled.ascent() - scaled.descent()).ceil().max(1.0) as usize;
    let width = text.chars().map(|ch| scaled.h_advance(font.glyph_id(ch))).sum::<f32>().ceil() as usize + 4;
    let width = width.min(1024);
    let mut alpha = vec![0.0f32; width * height];
    let mut x = 1.0;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(px, ab_glyph::point(x, scaled.ascent()));
        x += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let at = outline.px_bounds().min;
        outline.draw(|gx, gy, cover| {
            let (tx, ty) = (at.x as i32 + gx as i32, at.y as i32 + gy as i32);
            if tx >= 0 && ty >= 0 && (tx as usize) < width && (ty as usize) < height {
                let a = &mut alpha[ty as usize * width + tx as usize];
                *a = (*a + cover).min(1.0);
            }
        });
    }
    let pixels = alpha.iter().map(|a| Color32::from_white_alpha((a * 255.0) as u8)).collect();
    Some(egui::ColorImage { size: [width, height], pixels })
}

/// The cached picture of a font's name. At most `budget` new ones are made per frame, so scrolling stays smooth.
fn sample(ctx: &egui::Context, path: &str, name: &str, budget: &mut u32) -> Option<TextureHandle> {
    let id = Id::new(("font_sample", path));
    if let Some(done) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return done;
    }
    if *budget == 0 {
        ctx.request_repaint();
        return None;
    }
    *budget -= 1;
    let px = 19.0 * ctx.pixels_per_point();
    let bytes = if path == "@montserrat" {
        Some(include_bytes!("../../assets/Montserrat-Regular.ttf").to_vec())
    } else if path.starts_with('@') || path.is_empty() {
        None
    } else {
        std::fs::read(path).ok()
    };
    let made = bytes
        .and_then(|b| render(&b, name, px))
        .map(|img| ctx.load_texture(format!("font:{path}"), img, egui::TextureOptions::LINEAR));
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

impl App {
    pub(super) fn font_picker(&mut self, ui: &mut egui::Ui) {
        let (text, muted, accent) = (super::controls::text(), super::controls::muted(), ui.visuals().selection.bg_fill);
        let surface = ui.visuals().widgets.inactive.bg_fill;
        let rounding = 7.0;
        let current = match self.ui.font_path.as_str() {
            "" => "system default".to_string(),
            "@builtin" => "built in".to_string(),
            "@montserrat" => "Montserrat".to_string(),
            p => std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        };
        let open_id = Some("font");
        let open = self.open_picker.as_deref() == open_id;
        let mut budget = 4;

        // the current font, shown large; clicking it opens and closes the list
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
        let fill = surface.gamma_multiply(if resp.hovered() { 1.0 } else { 0.7 });
        ui.painter().rect_filled(rect, rounding, fill);
        let inner = rect.shrink2(vec2(12.0, 6.0));
        ui.painter().text(inner.left_top(), Align2::LEFT_TOP, "font", FontId::proportional(11.0), muted);
        let shown = sample(ui.ctx(), &self.ui.font_path, &current, &mut budget);
        let painter = ui.painter().with_clip_rect(Rect::from_min_max(inner.min, inner.max - vec2(52.0, 0.0)));
        match shown {
            Some(tex) => paint_sample(&painter, &tex, pos2(inner.left(), inner.bottom() - 11.0), ui.ctx().pixels_per_point(), text),
            None => {
                painter.text(inner.left_bottom(), Align2::LEFT_BOTTOM, &current, FontId::proportional(16.0), text);
            }
        }
        ui.painter().text(inner.right_center(), Align2::RIGHT_CENTER, if open { "close" } else { "change" }, FontId::proportional(12.0), accent);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open_picker = if open { None } else { open_id.map(String::from) };
        }
        if !open {
            return;
        }

        ui.add(egui::TextEdit::singleline(&mut self.font_filter).hint_text("search fonts").desired_width(f32::INFINITY));
        let q = self.font_filter.to_lowercase();
        let built_in = [("system default", ""), ("Montserrat", "@montserrat"), ("built in", "@builtin")];
        let list: Vec<(String, String)> = built_in
            .iter()
            .map(|(n, p)| (n.to_string(), p.to_string()))
            .chain(self.fonts.iter().cloned())
            .filter(|(n, _)| q.is_empty() || n.to_lowercase().contains(&q))
            .collect();
        ui.label(RichText::new(format!("{} fonts", list.len())).small().color(muted));
        let mut chosen = None;
        egui::ScrollArea::vertical().id_salt("fontlist").max_height(280.0).auto_shrink([false, true]).show_rows(ui, 40.0, list.len(), |ui, range| {
            for i in range {
                let (name, path) = &list[i];
                let selected = self.ui.font_path == *path;
                let width = ui.available_width() - 4.0;
                let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
                if selected || resp.hovered() {
                    ui.painter().rect_filled(rect, rounding, if selected { accent.gamma_multiply(0.22) } else { surface.gamma_multiply(0.6) });
                }
                if selected {
                    let mark = Rect::from_min_size(rect.min + vec2(2.0, 8.0), vec2(3.0, rect.height() - 16.0));
                    ui.painter().rect_filled(mark, 2.0, accent);
                }
                let area = rect.shrink2(vec2(12.0, 0.0));
                let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
                match sample(ui.ctx(), path, name, &mut budget) {
                    Some(tex) => {
                        paint_sample(&painter, &tex, pos2(area.left(), rect.center().y - 6.0), ui.ctx().pixels_per_point(), text);
                        painter.text(pos2(area.left(), rect.bottom() - 2.0), Align2::LEFT_BOTTOM, name, FontId::proportional(10.0), muted);
                    }
                    None => {
                        painter.text(area.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(14.0), text);
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    chosen = Some(path.clone());
                }
            }
        });
        if let Some(p) = chosen {
            self.ui.font_path = p;
        }
        if ui.button("choose a font file...").clicked() {
            self.pick_then(Kind::Font, |a, p| {
                a.ui.font_path = p;
                a.theme_dirty = true;
            });
        }
    }
}

/// Shows a sample with its left edge and middle at `at`.
fn paint_sample(p: &egui::Painter, tex: &TextureHandle, at: egui::Pos2, ppp: f32, color: Color32) {
    let size = tex.size_vec2() / ppp;
    let area = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
    p.image(tex.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
}
