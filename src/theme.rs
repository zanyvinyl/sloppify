use crate::config::UiProfile;
use eframe::egui::{self, Color32, FontId, Rounding, Stroke, TextStyle, Visuals};

pub fn c(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn is_dark(rgb: [u8; 3]) -> bool {
    (rgb[0] as u32 * 299 + rgb[1] as u32 * 587 + rgb[2] as u32 * 114) / 1000 < 128
}

/// Fill colours that mean "put the button picture here" (see `App::apply_button_images`).
/// They are never shown: the picture replaces them right after the frame is drawn.
pub const BTN_IDLE: Color32 = Color32::from_rgba_premultiplied(1, 2, 3, 255);
pub const BTN_HOVER: Color32 = Color32::from_rgba_premultiplied(1, 2, 3, 254);
pub const BTN_ACTIVE: Color32 = Color32::from_rgba_premultiplied(1, 2, 3, 253);

pub fn is_btn_fill(c: Color32) -> Option<f32> {
    match (c.r(), c.g(), c.b(), c.a()) {
        (1, 2, 3, 255) => Some(0.0),
        (1, 2, 3, 254) => Some(1.0),
        (1, 2, 3, 253) => Some(2.0),
        _ => None,
    }
}

pub fn apply(ctx: &egui::Context, p: &UiProfile, dynamic: Option<[u8; 3]>) {
    let dark = is_dark(p.background);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let bg = c(p.background);
    let panel = c(p.panel);
    let surface = c(p.surface);
    let text = c(p.text);
    let accent = c(p.accent);
    let toward = if dark { Color32::WHITE } else { Color32::BLACK };
    let rounding = Rounding::same(p.rounding);

    let sel_base = dynamic.map(c).unwrap_or(accent);
    v.panel_fill = Color32::from_rgba_unmultiplied(panel.r(), panel.g(), panel.b(), (p.panel_opacity.clamp(0.0, 1.0) * 255.0) as u8);
    let away = if dark { Color32::BLACK } else { Color32::WHITE };
    v.window_fill = mix(bg, surface, 0.45);
    v.extreme_bg_color = mix(bg, away, 0.5);
    v.faint_bg_color = mix(bg, surface, 0.5);
    v.override_text_color = Some(text);
    v.hyperlink_color = accent;
    v.selection.bg_fill = mix(bg, sel_base, if dynamic.is_some() { 0.5 } else { 0.35 });
    v.selection.stroke = Stroke::new(1.0_f32, sel_base);
    v.window_rounding = rounding;
    v.menu_rounding = rounding;
    v.window_stroke = Stroke::new(1.0_f32, mix(surface, toward, 0.1));

    v.widgets.noninteractive.bg_fill = surface;
    v.widgets.noninteractive.weak_bg_fill = surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, mix(surface, toward, 0.08));
    v.widgets.inactive.bg_fill = surface;
    v.widgets.inactive.weak_bg_fill = surface;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, mix(surface, toward, 0.14));
    v.widgets.hovered.bg_fill = mix(surface, toward, 0.12);
    v.widgets.hovered.weak_bg_fill = mix(surface, toward, 0.12);
    v.widgets.active.bg_fill = mix(surface, toward, 0.2);
    v.widgets.active.weak_bg_fill = mix(surface, toward, 0.2);
    v.widgets.open.bg_fill = mix(surface, toward, 0.12);
    v.widgets.open.weak_bg_fill = mix(surface, toward, 0.12);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.rounding = rounding;
    }
    // the look of every button
    let none = Stroke::NONE;
    match p.button_style.as_str() {
        "flat" => {
            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = none;
            v.widgets.hovered.bg_stroke = none;
            v.widgets.active.bg_stroke = none;
        }
        "outline" => {
            let ring = Stroke::new(1.5_f32, accent);
            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = ring;
            v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 40);
            v.widgets.hovered.bg_stroke = ring;
            v.widgets.active.weak_bg_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 80);
            v.widgets.active.bg_stroke = ring;
        }
        "soft" => {
            let soft = |a: u8| Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a);
            v.widgets.inactive.weak_bg_fill = soft(46);
            v.widgets.inactive.bg_stroke = none;
            v.widgets.hovered.weak_bg_fill = soft(80);
            v.widgets.hovered.bg_stroke = none;
            v.widgets.active.weak_bg_fill = soft(120);
            v.widgets.active.bg_stroke = none;
        }
        "pill" => {
            let pill = Rounding::same(999.0);
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.rounding = pill;
            }
        }
        _ => {}
    }
    let solid = p.button_opacity.clamp(0.0, 1.0);
    if solid < 1.0 {
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.weak_bg_fill = w.weak_bg_fill.gamma_multiply(solid);
            w.bg_stroke.color = w.bg_stroke.color.gamma_multiply(solid);
        }
    }
    crate::ui::set_icon_pack(&p.icon_pack);
    if !p.button_image.is_empty() {
        v.widgets.inactive.weak_bg_fill = BTN_IDLE;
        v.widgets.hovered.weak_bg_fill = BTN_HOVER;
        v.widgets.active.weak_bg_fill = BTN_ACTIVE;
        v.widgets.open.weak_bg_fill = BTN_HOVER;
        v.widgets.inactive.bg_stroke = none;
        v.widgets.hovered.bg_stroke = none;
        v.widgets.active.bg_stroke = none;
    }
    ctx.set_visuals(v);

    let base = p.font_size;
    let spacing = p.spacing;
    ctx.style_mut(|s| {
        for (ts, f) in s.text_styles.iter_mut() {
            let size = match ts {
                TextStyle::Heading => base * 1.7,
                TextStyle::Small => base * 0.8,
                _ => base,
            };
            *f = FontId::new(size, f.family.clone());
        }
        s.spacing.item_spacing = egui::vec2(spacing + 2.0, spacing);
        s.spacing.button_padding = egui::vec2(spacing + 2.0, spacing * 0.6 + 1.0);
    });
}

/// Some fonts (pixel fonts especially) sit high or low in their line, so button text looks off-centre.
/// This measures where a capital letter lands and shifts the font so it is in the middle.
fn centered(bytes: Vec<u8>) -> egui::FontData {
    use ab_glyph::Font;
    let shift = ab_glyph::FontRef::try_from_slice(&bytes).ok().and_then(|f| {
        let cap = f.outline(f.glyph_id('H'))?.bounds;
        let cap = (cap.max.y - cap.min.y).abs();
        let height = f.ascent_unscaled() - f.descent_unscaled() + f.line_gap_unscaled();
        (height > 0.0).then(|| (height / 2.0 - (f.ascent_unscaled() - cap / 2.0)) / height)
    });
    let mut data = egui::FontData::from_owned(bytes);
    data.tweak.y_offset_factor = shift.unwrap_or(0.0).clamp(-0.2, 0.2);
    data
}

pub fn apply_font(ctx: &egui::Context, path: &str) -> Result<(), String> {
    let mut fonts = egui::FontDefinitions::default();
    // empty = the system font (falls back to the built in one), "@builtin" = the built in one on purpose
    let sys_font = if path.is_empty() { crate::sys::system_font() } else { None };
    if let Some(sp) = sys_font {
        if let Ok(bytes) = std::fs::read(&sp) {
            if ab_glyph::FontRef::try_from_slice(&bytes).is_ok() {
                fonts.font_data.insert("system".into(), centered(bytes));
                if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                    f.insert(0, "system".into());
                }
            }
        }
    } else if path == "@montserrat" {
        fonts.font_data.insert("montserrat".into(), centered(include_bytes!("../assets/Montserrat-Regular.ttf").to_vec()));
        if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            f.insert(0, "montserrat".into());
        }
    } else if !path.is_empty() && path != "@builtin" {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read font: {e}"))?;
        ab_glyph::FontRef::try_from_slice(&bytes).map_err(|_| "that font file is not supported".to_string())?;
        fonts.font_data.insert("custom".into(), centered(bytes));
        if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            f.insert(0, "custom".into());
        }
    }
    // characters the chosen font does not have (Japanese, Korean, Chinese) come from the system's fonts
    for (i, fp) in crate::sys::fallback_fonts().into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(&fp) else { continue };
        if ab_glyph::FontRef::try_from_slice(&bytes).is_err() {
            continue;
        }
        let name = format!("fallback{i}");
        fonts.font_data.insert(name.clone(), egui::FontData::from_owned(bytes));
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(f) = fonts.families.get_mut(&fam) {
                f.push(name.clone());
            }
        }
    }
    ctx.set_fonts(fonts);
    Ok(())
}
