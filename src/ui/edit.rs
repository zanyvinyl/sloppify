use crate::app::{App, Region};
use crate::config::Sticker;
use crate::gfx::Fx;
use crate::dialog::Kind;
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Id, LayerId, Order, Pos2, Rect, RichText, Sense};

const PANELS: [&str; 8] = ["top_bar", "sidebar", "right_panel", "queue_panel", "lyrics_panel", "info_panel", "player_bar", "main"];

/// The height of a button in the edit bar.
fn bar_height(ui: &egui::Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Button) + ui.spacing().button_padding.y * 2.0).max(ui.spacing().interact_size.y)
}

fn label_of(r: &Region) -> String {
    match r {
        Region::Global => "global style".into(),
        Region::Background => "background".into(),
        Region::Stickers => "elements".into(),
        Region::TopBar => "top bar".into(),
        Region::Sidebar => "sidebar".into(),
        Region::PlayerBar => "player bar".into(),
        Region::SeekBar => "seek bar".into(),
        Region::RightPanel => "queue / lyrics panel".into(),
        Region::QueuePanel => "queue panel".into(),
        Region::LyricsPanel => "lyrics panel".into(),
        Region::InfoPanel => "info panel".into(),
        Region::Main => "main area".into(),
        Region::Icon(n) => format!("icon: {n}"),
        Region::AllIcons => "all icons".into(),
        Region::FsGlobal => "fullscreen layout".into(),
        Region::FsBackground => "fullscreen background".into(),
        Region::FsCover => "fullscreen cover".into(),
        Region::FsText => "fullscreen song name".into(),
        Region::FsLyrics => "fullscreen lyrics".into(),
        Region::FsBar => "fullscreen player bar".into(),
    }
}

/// Lets a colour take its value from the album cover instead.
pub(super) enum Follow<'a> {
    None,
    Flag(&'a mut bool),
    Key(&'a mut std::collections::BTreeSet<String>, &'a str),
}

/// Switch, size, strength and colour of a glow.
fn glow_editor(ui: &mut egui::Ui, id: &str, label: &str, g: &mut crate::config::Glow, open: &mut Option<String>) {
    ui.checkbox(&mut g.on, label);
    if g.on {
        ui.add(egui::Slider::new(&mut g.radius, 2.0..=60.0).text("glow size"));
        ui.add(egui::Slider::new(&mut g.strength, 0.1..=1.0).text("glow strength"));
        color_row(ui, &format!("{id}_glow"), "glow color", &mut g.color, open, Follow::Flag(&mut g.from_cover));
    }
}

pub(super) fn color_row(ui: &mut egui::Ui, id: &str, label: &str, col: &mut [u8; 3], open: &mut Option<String>, follow: Follow) {
    let mut on = match &follow {
        Follow::Key(set, k) => set.contains(*k),
        Follow::Flag(b) => **b,
        Follow::None => false,
    };
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
        ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(col[0], col[1], col[2]));
        ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, Color32::from_gray(140)));
        if resp.clicked() {
            *open = if open.as_deref() == Some(id) { None } else { Some(id.to_string()) };
        }
        ui.label(label);
        match follow {
            Follow::Key(set, k) => {
                if ui.checkbox(&mut on, "from cover").on_hover_text("use the colour of the current album cover").changed() {
                    if on {
                        set.insert(k.to_string());
                    } else {
                        set.remove(k);
                    }
                }
            }
            Follow::Flag(flag) => {
                if ui.checkbox(&mut on, "from cover").on_hover_text("use the colour of the current album cover").changed() {
                    *flag = on;
                }
            }
            Follow::None => {}
        }
    });
    if on {
        return; // the cover decides, nothing to pick
    }
    if open.as_deref() == Some(id) {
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
fn picker(ui: &mut egui::Ui, id: &str, col: &mut [u8; 3]) {
    let key = Id::new(("picker", id));
    // hue and saturation are remembered, since black and grey do not have them
    let saved: Option<([u8; 3], f32, f32, f32)> = ui.data(|d| d.get_temp(key));
    let (mut h, mut s, mut v) = match saved {
        Some((rgb, h, s, v)) if rgb == *col => (h, s, v),
        _ => rgb_to_hsv(*col),
    };
    let w = 220.0;
    let mut changed = false;
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);

    let (sv, resp) = ui.allocate_exact_size(vec2(w, 140.0), Sense::click_and_drag());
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

    ui.add_space(4.0);
    let (bar, resp) = ui.allocate_exact_size(vec2(w, 16.0), Sense::click_and_drag());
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
    ui.painter().circle_stroke(dot, 6.0, egui::Stroke::new(3.0_f32, Color32::BLACK));
    ui.painter().circle_stroke(dot, 6.0, egui::Stroke::new(1.5_f32, Color32::WHITE));
    let hx = bar.left() + h * bar.width();
    ui.painter().rect_stroke(
        Rect::from_center_size(pos2(hx, bar.center().y), vec2(6.0, 20.0)),
        2.0,
        egui::Stroke::new(2.0_f32, Color32::WHITE),
    );

    // hex code
    let hex_key = key.with("hex");
    let now = format!("#{:02x}{:02x}{:02x}", col[0], col[1], col[2]);
    let mut text: String = ui.data(|d| d.get_temp(hex_key)).unwrap_or_else(|| now.clone());
    let field = ui.add(egui::TextEdit::singleline(&mut text).id(hex_key).desired_width(80.0));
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
}

impl App {
    /// The album cover as a full-window background (with the same blur / pixel art / darken as an image).
    fn draw_cover_background(&mut self, ctx: &egui::Context) {
        let (blur, pix, pal) = (self.ui.bg_blur, self.ui.bg_pixel as u32, self.ui.bg_pixel_colors);
        let key = format!("{}|{blur:.1}|{pix}|{pal}", self.cover_gen);
        if self.cover_bg.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
            let Some(ci) = self.cover_image.as_ref() else { return };
            let bytes: Vec<u8> = ci.pixels.iter().flat_map(|p| p.to_array()).collect();
            let Some(mut img) = image::RgbaImage::from_raw(ci.size[0] as u32, ci.size[1] as u32, bytes) else { return };
            if blur > 0.5 {
                img = image::imageops::blur(&img, blur);
            }
            if pix > 1 {
                img = crate::gfx::pixel_art(&img, pix, pal);
            }
            let out = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            let opts = if pix > 1 { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
            self.cover_bg = Some((key, ctx.load_texture("cover_bg", out, opts)));
        }
        let Some((_, tex)) = &self.cover_bg else { return };
        let screen = ctx.screen_rect();
        // the cover is square: crop the middle to the window's shape
        let sa = screen.width() / screen.height().max(1.0);
        let uv = if sa > 1.0 {
            let f = 1.0 / sa;
            Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
        } else {
            let f = sa;
            Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
        };
        let painter = ctx.layer_painter(LayerId::background());
        painter.image(tex.id(), screen, uv, Color32::WHITE);
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha((self.ui.bg_dim.clamp(0.0, 1.0) * 255.0) as u8));
    }

    pub fn draw_background(&mut self, ctx: &egui::Context) {
        if self.ui.bg_cover && self.cover_image.is_some() {
            self.draw_cover_background(ctx);
            return;
        }
        let path = self.ui.bg_path.clone();
        if path.is_empty() {
            self.bg_key.clear();
            return;
        }
        let blur = self.ui.bg_blur;
        let max = 1280;
        let (pix, pal) = (self.ui.bg_pixel as u32, self.ui.bg_pixel_colors);
        let key = crate::gfx::Fx { max, blur, pix, pal, gray: false }.key(&path);
        if self.bg_key != key {
            let old = std::mem::replace(&mut self.bg_key, key);
            self.anims.remove(&old);
            self.anim_pending.remove(&old);
        }
        let t = ctx.input(|i| i.time);
        let dim = self.ui.bg_dim;
        if let Some(a) = self.anim_fx(&path, crate::gfx::Fx { max, blur, pix, pal, gray: false }) {
            let tex = a.at(t);
            let [w, h] = a.size;
            let animated = a.animated();
            let screen = ctx.screen_rect();
            let sa = screen.width() / screen.height().max(1.0);
            let ia = w as f32 / h.max(1) as f32;
            let uv = if ia > sa {
                let f = sa / ia;
                Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
            } else {
                let f = ia / sa;
                Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
            };
            let painter = ctx.layer_painter(LayerId::background());
            painter.image(tex.id(), screen, uv, Color32::WHITE);
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha((dim.clamp(0.0, 1.0) * 255.0) as u8));
            if animated {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
    }

    fn anchor_rect(&self, name: &str, screen: Rect) -> Rect {
        if name == "window" {
            screen
        } else {
            self.anchor_rects.get(name).copied().unwrap_or(screen)
        }
    }

    /// Where the sticker sits before its pixel offset is added (what snapping works on).
    fn sticker_base(&self, s: &Sticker, screen: Rect) -> Pos2 {
        let r = self.anchor_rect(&s.anchor, screen);
        pos2(r.left() + s.x * r.width(), r.top() + s.y * r.height())
    }
    fn sticker_pivot(&self, s: &Sticker, screen: Rect) -> Pos2 {
        self.sticker_base(s, screen) + vec2(s.off_x, s.off_y)
    }

    /// the elements of the screen that is showing: the fullscreen player has its own
    fn stickers(&self) -> &[Sticker] {
        if self.fs_open { &self.ui.fs.stickers } else { &self.ui.stickers }
    }

    fn stickers_mut(&mut self) -> &mut Vec<Sticker> {
        if self.fs_open { &mut self.ui.fs.stickers } else { &mut self.ui.stickers }
    }

    pub fn draw_stickers(&mut self, ctx: &egui::Context, front: bool) {
        let screen = ctx.screen_rect();
        if front {
            egui::Area::new(Id::new("stickers_front_area"))
                .order(Order::Foreground)
                .fixed_pos(pos2(0.0, 0.0))
                .interactable(false)
                .show(ctx, |ui| {
                    let painter = ui.painter().with_clip_rect(screen);
                    self.draw_elements(ctx, &painter, true);
                });
        } else {
            let painter = ctx.layer_painter(LayerId::background());
            self.draw_elements(ctx, &painter, false);
        }
    }

    fn draw_elements(&mut self, ctx: &egui::Context, painter: &egui::Painter, front: bool) {
        let screen = ctx.screen_rect();
        let t = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let fscale = (screen.width() / 1280.0).clamp(0.5, 2.0);
        let stickers: Vec<Sticker> = self.stickers().iter().filter(|s| s.front == front).cloned().collect();
        let playing = !self.paused && self.queue.current.is_some();
        let mut dancing = false;
        let stickers: Vec<Sticker> = stickers.into_iter().map(|s| self.eff_sticker(s)).collect();
        for s in stickers {
            let is_img = s.kind == "image";
            let (base, tid) = if is_img {
                let fx = Fx { max: 512, blur: s.blur, pix: s.pixelate as u32, pal: s.pixel_colors, gray: s.grayscale };
                let (tid, [w, h], animated) = {
                    let Some(a) = self.anim_fx(&s.path, fx) else { continue };
                    (a.at(t).id(), a.size, a.animated())
                };
                if animated {
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                }
                (vec2(w as f32, h as f32) * s.scale.max(0.05) * fscale, Some(tid))
            } else {
                if playing {
                    dancing = true;
                }
                (vec2(s.w, s.h) * s.scale.max(0.05) * fscale, None)
            };
            self.sticker_sizes.insert(s.id, base);
            let pivot = if self.drag_sticker == Some(s.id) {
                self.drag_pivot + vec2(s.off_x, s.off_y)
            } else {
                self.sticker_pivot(&s, screen)
            };
            let target = if playing {
                match s.dance {
                    1 => self.dance_pulse,
                    2 => self.dance_level,
                    3 => self.dance_bands[0],
                    4 => self.dance_bands[1],
                    5 => self.dance_bands[2],
                    _ => 0.0,
                }
            } else {
                0.0
            };
            let st = self.springs.entry(s.id).or_insert((0.0, 0.0));
            if s.dance != 0 {
                dancing = true;
                let k = 240.0_f32;
                let zeta = (1.0 - 0.9 * s.dance_bounce.clamp(0.0, 1.0)).max(0.08);
                let damp = 2.0 * zeta * k.sqrt();
                let steps = ((dt / 0.004).ceil() as i32).max(1);
                let step = dt / steps as f32;
                for _ in 0..steps {
                    let acc = k * (target - st.0) - damp * st.1;
                    st.1 += acc * step;
                    st.0 += st.1 * step;
                }
            } else {
                *st = (0.0, 0.0);
            }
            let stretch = st.0 * s.dance_amount;
            let sx = (1.0 - stretch * s.dance_squash).max(0.2);
            let sy = (1.0 + stretch).max(0.2);
            if let Some(tid) = tid {
                let pv = match s.origin {
                    0 => vec2(0.5, 1.0),
                    1 => vec2(0.5, 0.5),
                    _ => vec2(0.5, 0.0),
                };
                let (sin, cos) = s.rotation.to_radians().sin_cos();
                let corners = [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)];
                let a = s.opacity.clamp(0.0, 1.0);
                let col = match s.tint {
                    Some(tn) => Color32::from_rgb(tn[0], tn[1], tn[2]).linear_multiply(a),
                    None => Color32::from_white_alpha((a * 255.0) as u8),
                };
                if s.glow.on {
                    if let Some((gtex, ratio)) = self.glow_texture(ctx, &s.path, s.glow.radius) {
                        let padx = ratio.x * base.x * sx;
                        let pady = ratio.y * base.y * sy;
                        let gcol = self.glow_color(&s.glow).linear_multiply(s.glow.strength.clamp(0.0, 1.0) * a);
                        let mut gm = egui::Mesh::with_texture(gtex.id());
                        for cn in corners {
                            let lx = (cn.x - pv.x) * base.x * sx + (cn.x * 2.0 - 1.0) * padx;
                            let ly = (cn.y - pv.y) * base.y * sy + (cn.y * 2.0 - 1.0) * pady;
                            let pos = pivot + vec2(lx * cos - ly * sin, lx * sin + ly * cos);
                            gm.vertices.push(egui::epaint::Vertex { pos, uv: pos2(cn.x, cn.y), color: gcol });
                        }
                        gm.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                        painter.add(egui::Shape::mesh(gm));
                    }
                }
                let mut mesh = egui::Mesh::with_texture(tid);
                let mut min = pos2(f32::MAX, f32::MAX);
                let mut max = pos2(f32::MIN, f32::MIN);
                for cn in corners {
                    let lx = (cn.x - pv.x) * base.x * sx;
                    let ly = (cn.y - pv.y) * base.y * sy;
                    let pos = pivot + vec2(lx * cos - ly * sin, lx * sin + ly * cos);
                    min = min.min(pos);
                    max = max.max(pos);
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(cn.x, cn.y), color: col });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                painter.add(egui::Shape::mesh(mesh));
                self.sticker_rects.push((s.id, Rect::from_min_max(min, max)));
            } else {
                if s.glow.on {
                    // approximate outline of the element (rotation is ignored for the glow)
                    let pvv = match s.origin {
                        0 => vec2(0.5, 1.0),
                        1 => vec2(0.5, 0.5),
                        _ => vec2(0.5, 0.0),
                    };
                    let (wr, hr) = (base.x * sx, base.y * sy);
                    let rect = Rect::from_min_size(pivot - vec2(pvv.x * wr, pvv.y * hr), vec2(wr, hr));
                    let rounding = if s.kind == "cover" && s.rounded { wr.min(hr) / 2.0 } else { 6.0 };
                    let g = s.glow.clone();
                    self.glow_rect(painter, rect, rounding, &g);
                }
                let r = self.draw_widget(painter, &s, base, pivot, sx, sy, t);
                self.sticker_rects.push((s.id, r));
            }
        }
        if dancing && playing {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn selected_rect(&self) -> Option<Rect> {
        match &self.edit_target {
            Region::Global | Region::Background => None,
            Region::Stickers => self
                .sel_sticker
                .and_then(|id| self.sticker_rects.iter().find(|(i, _)| *i == id).map(|(_, r)| r.expand(6.0))),
            r => self.regions.iter().find(|(rr, _)| rr == r).map(|(_, rc)| *rc),
        }
    }

    fn add_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("add +", |ui| {
            if ui.button("image or gif...").clicked() {
                self.pick_then(Kind::Image, |a, p| {
                    let id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(1);
                    a.stickers_mut().push(Sticker { id, path: p, ..Default::default() });
                    a.sel_sticker = Some(id);
                    a.edit_target = Region::Stickers;
                });
                ui.close_menu();
            }
            ui.separator();
            ui.label(RichText::new("audio reactive").small());
            for (kind, label) in super::widgets::WIDGET_KINDS {
                if ui.button(label).clicked() {
                    self.add_widget(kind);
                    ui.close_menu();
                }
            }
        });
    }

    pub fn add_widget(&mut self, kind: &str) {
        let mut s = super::widgets::widget_defaults(kind);
        s.id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let id = s.id;
        self.stickers_mut().push(s);
        self.sel_sticker = Some(id);
        self.edit_target = Region::Stickers;
    }

    fn dividers(&self) -> (Vec<f32>, Vec<f32>) {
        let mut ys = Vec::new();
        let mut xs = Vec::new();
        if let Some(r) = self.anchor_rects.get("top_bar") {
            ys.push(r.bottom());
        }
        if let Some(r) = self.anchor_rects.get("player_bar") {
            ys.push(r.top());
        }
        if let Some(r) = self.anchor_rects.get("sidebar") {
            xs.push(if self.ui.sidebar_right { r.left() } else { r.right() });
        }
        if let Some(r) = self.anchor_rects.get("right_panel") {
            xs.push(if self.ui.sidebar_right { r.right() } else { r.left() });
        }
        for (i, n) in ["queue_panel", "lyrics_panel", "info_panel"].iter().enumerate() {
            if let Some(r) = self.anchor_rects.get(*n) {
                xs.push(if self.ui.panel_sides[i] { r.right() } else { r.left() });
            }
        }
        for (vertical, v) in &self.extra_dividers {
            if *vertical {
                xs.push(*v);
            } else {
                ys.push(*v);
            }
        }
        (ys, xs)
    }

    fn snap_pivot(&mut self, id: u64, mut pv: Pos2) -> Pos2 {
        let Some(size) = self.sticker_sizes.get(&id).copied() else { return pv };
        let origin = self.stickers().iter().find(|s| s.id == id).map(|s| s.origin).unwrap_or(0);
        let pvy = match origin {
            0 => 1.0,
            1 => 0.5,
            _ => 0.0,
        };
        let (ys, xs) = self.dividers();
        let tol = 14.0;
        let top = pv.y - pvy * size.y;
        let bottom = top + size.y;
        // middles: of the screen, of the panel under the element and of other elements
        let mid = pos2(pv.x, top + size.y / 2.0);
        let mut centers = vec![self.ctx.screen_rect().center()];
        centers.extend(self.regions.iter().filter(|(_, r)| r.contains(mid)).map(|(_, r)| r.center()));
        centers.extend(self.sticker_rects.iter().filter(|(i, _)| *i != id).map(|(_, r)| r.center()));
        let nearest = |from: f32, all: &mut dyn Iterator<Item = f32>| {
            all.filter(|v| (v - from).abs() < tol).min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs()))
        };
        let cx = nearest(mid.x, &mut centers.iter().map(|c| c.x));
        let cy = nearest(mid.y, &mut centers.iter().map(|c| c.y));
        if let Some(y) = cy {
            pv.y += y - mid.y;
            self.snap_guides.push((false, y));
        }
        if let Some(x) = cx {
            pv.x = x;
            self.snap_guides.push((true, x));
        }
        for y in ys.into_iter().filter(|_| cy.is_none()) {
            if (bottom - y).abs() < tol {
                pv.y += y - bottom;
                self.snap_guides.push((false, y));
                break;
            } else if (top - y).abs() < tol {
                pv.y += y - top;
                self.snap_guides.push((false, y));
                break;
            }
        }
        let (l, r) = (pv.x - size.x / 2.0, pv.x + size.x / 2.0);
        for x in xs.into_iter().filter(|_| cx.is_none()) {
            if (pv.x - x).abs() < tol {
                pv.x = x;
                self.snap_guides.push((true, x));
                break;
            } else if (r - x).abs() < tol {
                pv.x += x - r;
                self.snap_guides.push((true, x));
                break;
            } else if (l - x).abs() < tol {
                pv.x += x - l;
                self.snap_guides.push((true, x));
                break;
            }
        }
        pv
    }

    fn set_anchor(&mut self, id: u64, pivot: Pos2, anchor: &str, screen: Rect) {
        let r = self.anchor_rect(anchor, screen);
        if let Some(s) = self.stickers_mut().iter_mut().find(|s| s.id == id) {
            s.anchor = anchor.to_string();
            s.x = (pivot.x - r.left()) / r.width().max(1.0);
            s.y = (pivot.y - r.top()) / r.height().max(1.0);
        }
    }

    fn commit_sticker(&mut self, id: u64, pivot: Pos2, screen: Rect) {
        let mut best: Option<(&str, f32)> = None;
        for name in PANELS {
            if let Some(r) = self.anchor_rects.get(name) {
                if r.expand(1.5).contains(pivot) {
                    let area = r.width() * r.height();
                    if best.map(|(_, a)| area < a).unwrap_or(true) {
                        best = Some((name, area));
                    }
                }
            }
        }
        let anchor = best.map(|(n, _)| n).unwrap_or("window");
        self.set_anchor(id, pivot, anchor, screen);
    }

    pub fn draw_edit(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let accent = c(self.ui.accent);

        let sel_rect = self.selected_rect();
        let overlay = egui::Area::new(Id::new("edit_overlay"))
            .order(Order::Middle)
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
                if let Some(hole) = sel_rect {
                    let p = ui.painter().with_clip_rect(screen);
                    let dim = Color32::from_black_alpha(150);
                    let hole = hole.intersect(screen);
                    p.rect_filled(Rect::from_min_max(screen.min, pos2(screen.right(), hole.top())), 0.0, dim);
                    p.rect_filled(Rect::from_min_max(pos2(screen.left(), hole.bottom()), screen.max), 0.0, dim);
                    p.rect_filled(Rect::from_min_max(pos2(screen.left(), hole.top()), pos2(hole.left(), hole.bottom())), 0.0, dim);
                    p.rect_filled(Rect::from_min_max(pos2(hole.right(), hole.top()), pos2(screen.right(), hole.bottom())), 0.0, dim);
                }
                ui.allocate_rect(screen, Sense::click_and_drag())
            });
        let resp = overlay.inner;
        let pointer = ctx.pointer_latest_pos();
        let over_overlay = pointer
            .and_then(|p| ctx.layer_id_at(p))
            .map(|l| l == overlay.response.layer_id)
            .unwrap_or(false);

        // everything under the pointer, what is on top first: elements, then the parts from small to large
        let mut under: Vec<(Option<u64>, Option<(Region, Rect)>)> = Vec::new();
        if let (Some(p), true) = (pointer, over_overlay) {
            under.extend(self.sticker_rects.iter().rev().filter(|(_, r)| r.contains(p)).map(|(i, _)| (Some(*i), None)));
            let mut parts: Vec<(Region, Rect)> = self.regions.iter().filter(|(_, r)| r.contains(p)).cloned().collect();
            parts.sort_by(|a, b| a.1.area().total_cmp(&b.1.area()));
            parts.dedup_by(|a, b| a.0 == b.0);
            under.extend(parts.into_iter().map(|part| (None, Some(part))));
        }
        // clicking the same spot again steps down one
        let last_id = Id::new("edit_last_click");
        let last: Option<(Pos2, usize)> = ctx.data(|d| d.get_temp(last_id));
        let same_spot = |p: Pos2| last.filter(|(at, _)| at.distance(p) < 5.0).map(|(_, depth)| depth);
        let mut depth = pointer.and_then(same_spot).unwrap_or(0);
        if resp.clicked() && !under.is_empty() {
            if let Some(p) = pointer {
                depth = same_spot(p).map(|d| (d + 1) % under.len()).unwrap_or(0);
                ctx.data_mut(|d| d.insert_temp(last_id, (p, depth)));
            }
        }
        let (hit_sticker, hit_region) = under.get(depth % under.len().max(1)).cloned().unwrap_or((None, None));

        let hl = ctx.layer_painter(LayerId::new(Order::Middle, Id::new("edit_hl")));
        if let Some(id) = hit_sticker {
            if let Some((_, r)) = self.sticker_rects.iter().find(|(i, _)| *i == id) {
                hl.rect_stroke(*r, 2.0, egui::Stroke::new(2.0_f32, accent));
            }
        } else if let Some((reg, r)) = &hit_region {
            hl.rect_filled(*r, 0.0, accent.linear_multiply(0.12));
            hl.rect_stroke(*r, 0.0, egui::Stroke::new(2.0_f32, accent));
            hl.text(r.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, label_of(reg), egui::FontId::proportional(13.0), Color32::WHITE);
        }
        if let Some(id) = self.sel_sticker {
            if let Some((_, r)) = self.sticker_rects.iter().find(|(i, _)| *i == id) {
                hl.rect_stroke(r.expand(3.0), 2.0, egui::Stroke::new(2.0_f32, Color32::WHITE));
            }
        }
        for (vertical, v) in &self.snap_guides {
            let (a, b) = if *vertical { (pos2(*v, screen.top()), pos2(*v, screen.bottom())) } else { (pos2(screen.left(), *v), pos2(screen.right(), *v)) };
            hl.line_segment([a, b], egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 80, 200)));
        }

        if resp.drag_started() {
            // an element picked by clicking through stays the one that is dragged, even when covered
            let pressed = ctx.input(|i| i.pointer.press_origin());
            let picked = self.sel_sticker.filter(|id| pressed.is_some_and(|p| self.sticker_rects.iter().any(|(i, r)| i == id && r.contains(p))));
            if let Some(id) = picked.or(hit_sticker) {
                self.drag_sticker = Some(id);
                self.sel_sticker = Some(id);
                self.edit_target = Region::Stickers;
                if let (Some(p), Some(s)) = (pointer, self.stickers().iter().find(|s| s.id == id).cloned()) {
                    let pv = self.sticker_base(&s, screen);
                    self.drag_off = pv - p;
                    self.drag_pivot = pv;
                }
            }
        }
        if let Some(id) = self.drag_sticker {
            if resp.dragged() {
                if let Some(p) = pointer {
                    let mut pv = p + self.drag_off;
                    self.snap_guides.clear();
                    let snap = self.stickers().iter().find(|s| s.id == id).map(|s| s.snap).unwrap_or(false);
                    // holding shift places freely
                    if snap && !ctx.input(|i| i.modifiers.shift) {
                        pv = self.snap_pivot(id, pv);
                    }
                    self.drag_pivot = pv;
                }
            }
            if resp.drag_stopped() {
                let pv = self.drag_pivot;
                self.commit_sticker(id, pv, screen);
                self.drag_sticker = None;
                self.snap_guides.clear();
            }
        }
        if resp.clicked() {
            if let Some(id) = hit_sticker {
                self.sel_sticker = Some(id);
                self.edit_target = Region::Stickers;
            } else if let Some((reg, _)) = hit_region {
                self.edit_target = reg;
            }
        }

        let fs_mode = self.fs_open;
        // the editor windows stay above the click catcher, and below dropdown lists (which are Foreground)
        let customize = egui::Window::new("customize")
            .title_bar(false)
            .resizable(false)
            .order(Order::Middle)
            .anchor(Align2::CENTER_TOP, [0.0, 54.0])
            .show(ctx, |ui| {
                if fs_mode {
                    // the fullscreen player has its own layout: only its parts are offered
                    ui.horizontal(|ui| {
                        // as tall as the buttons from the start, so the text sits level with them
                        ui.set_min_height(bar_height(ui));
                        ui.label(RichText::new("edit mode").strong().color(accent));
                        ui.label("fullscreen layout");
                        ui.separator();
                        for (target, label) in [
                            (Region::FsGlobal, "layout"),
                            (Region::FsBackground, "background"),
                            (Region::FsCover, "cover"),
                            (Region::FsText, "song name"),
                            (Region::FsLyrics, "lyrics"),
                            (Region::FsBar, "player bar"),
                        ] {
                            if ui.selectable_label(self.edit_target == target, label).clicked() {
                                self.edit_target = target;
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(self.edit_target == Region::Stickers, "elements").clicked() {
                            self.edit_target = Region::Stickers;
                        }
                        if ui.selectable_label(self.edit_target == Region::AllIcons, "icons").clicked() {
                            self.edit_target = Region::AllIcons;
                        }
                        self.add_menu(ui);
                        ui.separator();
                        if ui.button("save profile").clicked() {
                            self.save_profile();
                        }
                        if ui.button("leave fullscreen").clicked() {
                            self.set_fs(false);
                        }
                        if ui.button(RichText::new("done").strong()).clicked() {
                            self.edit_mode = false;
                            self.open_picker = None;
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    // as tall as the buttons from the start, so the text sits level with them
                    ui.set_min_height(bar_height(ui));
                    ui.label(RichText::new("edit mode").strong().color(accent));
                    ui.label("click anything to change it");
                    ui.separator();
                    for (target, label) in [
                        (Region::Global, "global style"),
                        (Region::Background, "background"),
                        (Region::Stickers, "elements"),
                        (Region::AllIcons, "icons"),
                    ] {
                        if ui.selectable_label(self.edit_target == target, label).clicked() {
                            self.edit_target = target;
                        }
                    }
                    self.add_menu(ui);
                    ui.separator();
                    if ui.button("save profile").clicked() {
                        self.save_profile();
                    }
                    if ui.button(RichText::new("done").strong()).clicked() {
                        self.edit_mode = false;
                        self.open_picker = None;
                    }
                });
            });

        if let Some(w) = customize {
            ctx.move_to_top(w.response.layer_id);
        }

        let before = self.ui.clone();
        let mut open = true;
        let inspector = egui::Window::new(format!("edit: {}", label_of(&self.edit_target)))
            .id(Id::new("inspector"))
            .open(&mut open)
            .order(Order::Middle)
            .default_width(320.0)
            .anchor(Align2::RIGHT_TOP, [-12.0, 110.0])
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(screen.height() - 200.0).show(ui, |ui| self.inspector(ui));
            });
        if let Some(w) = inspector {
            ctx.move_to_top(w.response.layer_id);
        }
        if !open {
            self.edit_target = Region::Global;
            self.open_picker = None;
        }
        if self.ui != before {
            self.theme_dirty = true;
            if self.ui.show_right_panel != before.show_right_panel {
                self.right_open = self.ui.show_right_panel;
            }
            if self.ui.sidebar_width != before.sidebar_width
                || self.ui.right_panel_width != before.right_panel_width
                || self.ui.queue_width != before.queue_width
                || self.ui.lyrics_width != before.lyrics_width
                || self.ui.info_width != before.info_width
                || self.ui.topbar_height != before.topbar_height
            {
                self.force_panel_width = true;
            }
            if self.ui.split_panels != before.split_panels {
                let on = self.ui.split_panels;
                self.ui.split_panels = before.split_panels;
                self.set_split(on);
            }
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        match self.edit_target.clone() {
            Region::Global => {
                {
                    let open = &mut self.open_picker;
                    let p = &mut self.ui;
                    ui.label(RichText::new("colors").strong());
                    color_row(ui, "accent", "accent", &mut p.accent, open, Follow::Key(&mut p.cover_colors, "accent"));
                    color_row(ui, "background", "background", &mut p.background, open, Follow::Key(&mut p.cover_colors, "background"));
                    color_row(ui, "panel", "panels and player bar", &mut p.panel, open, Follow::Key(&mut p.cover_colors, "panel"));
                    color_row(ui, "surface", "surfaces and buttons", &mut p.surface, open, Follow::Key(&mut p.cover_colors, "surface"));
                    color_row(ui, "text", "text", &mut p.text, open, Follow::Key(&mut p.cover_colors, "text"));
                    color_row(ui, "muted", "muted text", &mut p.muted, open, Follow::Key(&mut p.cover_colors, "muted"));
                    ui.checkbox(&mut p.dynamic_color, "highlights follow the cover");
                    ui.checkbox(&mut p.dynamic_accent, "icons follow the cover");
                    ui.add(egui::Slider::new(&mut p.panel_opacity, 0.0..=1.0).text("panel opacity"));
                    ui.add(egui::Slider::new(&mut p.button_opacity, 0.0..=1.0).text("button opacity"));
                    ui.separator();
                    ui.label(RichText::new("buttons").strong());
                    ui.horizontal(|ui| {
                        ui.label("look of all buttons");
                        let styles = [("default", "default"), ("flat", "flat"), ("outline", "outline"), ("soft", "soft tint"), ("pill", "pill")];
                        let cur = styles.iter().find(|n| n.0 == p.button_style).map(|n| n.1).unwrap_or("default");
                        egui::ComboBox::from_id_salt("button_style").selected_text(cur).show_ui(ui, |ui| {
                            for (k, l) in styles {
                                ui.selectable_value(&mut p.button_style, k.to_string(), l);
                            }
                        });
                    });
                    ui.label(RichText::new(if p.button_image.is_empty() { "no button picture" } else { &p.button_image }).small().color(c(p.muted)));
                    ui.label(RichText::new("shape").strong());
                    ui.add(egui::Slider::new(&mut p.rounding, 0.0..=20.0).text("rounding"));
                    ui.add(egui::Slider::new(&mut p.font_size, 10.0..=22.0).text("font size"));
                    ui.add(egui::Slider::new(&mut p.spacing, 2.0..=14.0).text("spacing"));
                    ui.add(egui::Slider::new(&mut p.icon_scale, 0.6..=1.6).text("icon size"));
                    ui.add(egui::Slider::new(&mut p.icon_inactive_alpha, 0.0..=1.0).text("inactive icon opacity"));
                    ui.separator();
                    ui.label(RichText::new("text effects").strong());
                    let fx = &mut p.text_fx;
                    ui.checkbox(&mut fx.shadow, "shadow");
                    if fx.shadow {
                        color_row(ui, "shadow_color", "shadow color", &mut fx.shadow_color, open, Follow::Key(&mut p.cover_colors, "shadow_color"));
                        ui.add(egui::Slider::new(&mut fx.shadow_alpha, 0.0..=1.0).text("shadow opacity"));
                        ui.add(egui::Slider::new(&mut fx.shadow_dx, -6.0..=6.0).text("shadow x"));
                        ui.add(egui::Slider::new(&mut fx.shadow_dy, -6.0..=6.0).text("shadow y"));
                    }
                    ui.checkbox(&mut fx.outline, "outline");
                    if fx.outline {
                        color_row(ui, "outline_color", "outline color", &mut fx.outline_color, open, Follow::Key(&mut p.cover_colors, "outline_color"));
                        ui.add(egui::Slider::new(&mut fx.outline_width, 0.3..=3.0).text("outline width"));
                        ui.add(egui::Slider::new(&mut fx.outline_alpha, 0.0..=1.0).text("outline opacity"));
                    }
                    ui.separator();
                    ui.label(RichText::new("font").strong());
                }
                self.font_picker(ui);
                ui.separator();
                ui.label(RichText::new("button pictures").strong());
                super::centered_row(ui, |ui| {
                    if ui.button("picture for all buttons...").clicked() {
                        self.pick_then(Kind::Image, |a, p| {
                            a.ui.button_image = p;
                            a.theme_dirty = true;
                        });
                    }
                    if !self.ui.button_image.is_empty() && ui.button("remove").clicked() {
                        self.ui.button_image.clear();
                        self.theme_dirty = true;
                    }
                });
                ui.label(RichText::new("play / pause button").small());
                ui.horizontal(|ui| {
                    for (k, l) in [("circle", "circle"), ("rounded", "rounded square"), ("square", "square")] {
                        ui.radio_value(&mut self.ui.play_shape, k.to_string(), l);
                    }
                });
                ui.label(RichText::new(if self.ui.play_image.is_empty() { "no play button picture" } else { &self.ui.play_image }).small().color(muted));
                super::centered_row(ui, |ui| {
                    if ui.button("picture for the play button...").clicked() {
                        self.pick_then(Kind::Image, |a, p| {
                            a.ui.play_image = p;
                        });
                    }
                    if !self.ui.play_image.is_empty() && ui.button("remove").clicked() {
                        self.ui.play_image.clear();
                    }
                });
                ui.separator();
                let a = &mut self.ui.anim;
                ui.label(RichText::new("animations").strong());
                ui.checkbox(&mut a.enabled, "animate buttons");
                ui.add(egui::Slider::new(&mut a.hover_scale, 0.8..=1.5).text("hover scale"));
                ui.add(egui::Slider::new(&mut a.press_scale, 0.5..=1.2).text("press scale"));
                ui.add(egui::Slider::new(&mut a.speed_ms, 10.0..=500.0).text("speed (ms)"));
            }
            Region::Background => {
                ui.label(RichText::new(if self.ui.bg_path.is_empty() { "no background" } else { &self.ui.bg_path }).small().color(muted));
                super::centered_row(ui, |ui| {
                    if ui.button("choose image, gif or video...").clicked() {
                        self.pick_then(Kind::Media, |a, p| {
                            a.ui.bg_path = p;
                            a.theme_dirty = true;
                        });
                    }
                    if ui.button("remove").clicked() {
                        self.ui.bg_path.clear();
                    }
                });
                ui.checkbox(&mut self.ui.bg_cover, "cover as background");
                ui.add(egui::Slider::new(&mut self.ui.bg_blur, 0.0..=40.0).text("blur"));
                ui.add(egui::Slider::new(&mut self.ui.bg_pixel, 0.0..=40.0).text("pixel art (block size)"));
                if self.ui.bg_pixel > 1.0 {
                    ui.add(egui::Slider::new(&mut self.ui.bg_pixel_colors, 0..=64).text("pixel art colors (0 = all)"));
                }
                ui.add(egui::Slider::new(&mut self.ui.bg_dim, 0.0..=0.9).text("darken"));
                ui.add(egui::Slider::new(&mut self.ui.panel_opacity, 0.0..=1.0).text("panel opacity"));
                ui.label(
                    RichText::new("lower the panel opacity so the background shows through. videos need ffmpeg installed and play as a low resolution loop of the first 15 seconds.")
                        .small()
                        .color(muted),
                );
            }
            Region::Stickers => self.sticker_inspector(ui),
            Region::SeekBar => {
                let open = &mut self.open_picker;
                let k = &mut self.ui.knob;
                ui.checkbox(&mut k.wave, "show the song's waveform");
                if k.wave {
                    ui.add(egui::Slider::new(&mut k.wave_height, 12.0..=60.0).text("waveform height"));
                    return;
                }
                ui.separator();
                ui.label(RichText::new("the dot on the progress bar").strong());
                ui.horizontal(|ui| {
                    ui.radio_value(&mut k.show, 0, "on hover");
                    ui.radio_value(&mut k.show, 1, "always");
                    ui.radio_value(&mut k.show, 2, "never");
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut k.shape, 0, "circle");
                    ui.radio_value(&mut k.shape, 1, "square");
                    ui.radio_value(&mut k.shape, 2, "diamond");
                    ui.radio_value(&mut k.shape, 3, "pill");
                });
                ui.add(egui::Slider::new(&mut k.size, 2.0..=16.0).text("size"));
                let mut custom = k.color.is_some();
                if ui.checkbox(&mut custom, "custom color").changed() {
                    k.color = if custom { Some([255, 255, 255]) } else { None };
                }
                if let Some(col) = k.color.as_mut() {
                    color_row(ui, "knob_color", "dot color", col, open, Follow::None);
                }
                ui.add(egui::Slider::new(&mut k.outline, 0.0..=4.0).text("outline"));
                if k.outline > 0.0 {
                    color_row(ui, "knob_outline", "outline color", &mut k.outline_color, open, Follow::None);
                }
                ui.separator();
                ui.add(egui::Slider::new(&mut k.thickness, 2.0..=14.0).text("bar thickness"));
            }
            Region::TopBar => {
                ui.add(egui::Slider::new(&mut self.ui.topbar_height, 34.0..=130.0).text("height"));
                ui.add(egui::Slider::new(&mut self.ui.topbar_icon, 20.0..=90.0).text("icon size"));
                if ui.button("open global style").clicked() {
                    self.edit_target = Region::Global;
                }
            }
            Region::Sidebar => {
                let open = &mut self.open_picker;
                let p = &mut self.ui;
                color_row(ui, "sb_color", "color", &mut p.panel, open, Follow::Key(&mut p.cover_colors, "panel"));
                ui.checkbox(&mut p.show_sidebar, "show sidebar");
                ui.checkbox(&mut p.sidebar_right, "on the right");
                ui.checkbox(&mut p.show_playlists_in_sidebar, "show playlists");
                ui.checkbox(&mut p.hide_playlist_names, "playlist names only on hover");
                ui.add(egui::Slider::new(&mut p.sidebar_width, 150.0..=400.0).text("width"));
                ui.add(egui::Slider::new(&mut p.sidebar_cover, 16.0..=64.0).text("playlist image size"));
                ui.horizontal(|ui| {
                    ui.label("selected tab color");
                    let names = [("", "follow highlight setting"), ("accent", "accent"), ("surface", "surface"), ("text", "text"), ("muted", "muted"), ("cover", "album cover")];
                    let cur = names.iter().find(|n| n.0 == p.nav_highlight).map(|n| n.1).unwrap_or("custom");
                    egui::ComboBox::from_id_salt("nav_highlight").selected_text(cur).show_ui(ui, |ui| {
                        for (k, l) in names {
                            ui.selectable_value(&mut p.nav_highlight, k.to_string(), l);
                        }
                    });
                });
            }
            Region::PlayerBar => {
                let open = &mut self.open_picker;
                let p = &mut self.ui;
                color_row(ui, "pb_color", "color", &mut p.panel, open, Follow::Key(&mut p.cover_colors, "panel"));
                ui.add(egui::Slider::new(&mut p.bar_height, 64.0..=140.0).text("height"));
                ui.add(egui::Slider::new(&mut p.cover_size, 32.0..=100.0).text("cover size"));
                ui.checkbox(&mut p.show_cover_in_bar, "show cover");
                ui.add(egui::Slider::new(&mut p.bar_cover_spin, -180.0..=180.0).text("spin (deg/s, 0 = still)"));
                ui.checkbox(&mut p.bar_cover_round, "circle");
                ui.separator();
                ui.label(RichText::new("glow").strong());
                for (key, label) in [("bar_cover", "album cover glows"), ("play", "play button glows"), ("title", "song title glows"), ("artist", "artist glows")] {
                    let g = p.glow.entry(key.to_string()).or_default();
                    glow_editor(ui, &format!("pg_{key}"), label, g, open);
                }
            }
            Region::RightPanel => {
                let p = &mut self.ui;
                ui.checkbox(&mut p.show_right_panel, "open by default");
                ui.add(egui::Slider::new(&mut p.right_panel_width, 140.0..=560.0).text("width"));
                ui.add(egui::Slider::new(&mut p.queue_cover, 20.0..=90.0).text("queue cover size"));
                ui.checkbox(&mut p.split_panels, "separate panels");
            }
            Region::QueuePanel | Region::LyricsPanel | Region::InfoPanel => {
                let i = match self.edit_target {
                    Region::QueuePanel => 0,
                    Region::LyricsPanel => 1,
                    _ => 2,
                };
                let p = &mut self.ui;
                let w = match i {
                    0 => &mut p.queue_width,
                    1 => &mut p.lyrics_width,
                    _ => &mut p.info_width,
                };
                ui.add(egui::Slider::new(w, 140.0..=560.0).text("width"));
                let mut left = p.panel_sides[i];
                ui.horizontal(|ui| {
                    ui.radio_value(&mut left, true, "left side");
                    ui.radio_value(&mut left, false, "right side");
                });
                if i == 0 {
                    ui.add(egui::Slider::new(&mut p.queue_cover, 20.0..=90.0).text("album cover size"));
                }
                ui.checkbox(&mut p.split_panels, "separate panels");
                if left != p.panel_sides[i] {
                    self.set_column_side(i, left);
                }
            }
            Region::Main => {
                let open = &mut self.open_picker;
                let p = &mut self.ui;
                color_row(ui, "main_bg", "background", &mut p.background, open, Follow::Key(&mut p.cover_colors, "background"));
                ui.checkbox(&mut p.playlist_fade_full, "playlist color fades across the whole window top");
                ui.checkbox(&mut p.view_fade, "fade between tabs");
                if p.view_fade {
                    ui.add(egui::Slider::new(&mut p.view_fade_ms, 60.0..=600.0).text("fade length (ms)"));
                }
                ui.add(egui::Slider::new(&mut p.row_height, 22.0..=72.0).text("row height"));
                ui.add(egui::Slider::new(&mut p.album_tile_size, 100.0..=280.0).text("album tile size"));
                ui.checkbox(&mut p.show_row_covers, "row covers");
                ui.add(egui::Slider::new(&mut p.row_cover, 0.0..=90.0).text("song cover size (0 = automatic)"));
                ui.checkbox(&mut p.show_track_numbers, "track numbers");
                ui.checkbox(&mut p.show_album_column, "album column");
                ui.checkbox(&mut p.show_duration_column, "duration column");
            }
            Region::FsGlobal | Region::FsBackground | Region::FsCover | Region::FsText | Region::FsLyrics | Region::FsBar => {
                self.fs_inspector(ui)
            }
            Region::Icon(name) => {
                let cur = self.ui.icons.get(&name).cloned();
                ui.label(RichText::new(cur.as_deref().unwrap_or("built-in icon")).small().color(muted));
                ui.horizontal(|ui| {
                    let n = name.clone();
                    if ui.button("use my own image or gif...").clicked() {
                        self.pick_then(Kind::Image, move |a, p| {
                            a.ui.icons.insert(n, p);
                            a.theme_dirty = true;
                        });
                    }
                    if cur.is_some() && ui.button("reset").clicked() {
                        self.ui.icons.remove(&name);
                    }
                });
                ui.add(egui::Slider::new(&mut self.ui.icon_scale, 0.6..=1.6).text("all icons size"));
                ui.add(egui::Slider::new(&mut self.ui.icon_inactive_alpha, 0.0..=1.0).text("inactive icon opacity"));
                ui.separator();
                if ui.button("see all icons").clicked() {
                    self.edit_target = Region::AllIcons;
                }
            }
            Region::AllIcons => self.all_icons(ui),
        }
    }

    fn all_icons(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let text = c(self.ui.text);
        ui.horizontal(|ui| {
            ui.label("icon pack");
            let cur = super::ICON_PACKS.iter().find(|p| p.0 == self.ui.icon_pack).map(|p| p.1).unwrap_or("default");
            egui::ComboBox::from_id_salt("icon_pack").selected_text(cur).show_ui(ui, |ui| {
                for (key, label) in super::ICON_PACKS {
                    ui.selectable_value(&mut self.ui.icon_pack, key.to_string(), label);
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("import pack (.zico)...").clicked() {
                self.pick_then(Kind::IconPack, |a, p| a.import_icon_pack(&p));
            }
            if ui.button("export pack...").clicked() {
                let (style, icons) = (self.ui.icon_pack.clone(), self.ui.icons.clone());
                self.pick_then(Kind::SaveIconPack, move |a, dest| match crate::zico::export(&style, &icons, &dest) {
                    Ok(saved) => a.say(format!("icon pack saved to {saved}")),
                    Err(e) => a.say(format!("export failed: {e}")),
                });
            }
            if ui.button("load from a folder...").clicked() {
                self.pick_then(Kind::Folder, |a, dir| a.load_icon_pack(&dir));
            }
            if !self.ui.icons.is_empty() && ui.button("reset all").clicked() {
                self.ui.icons.clear();
            }
        });
        ui.label(RichText::new("a folder of images named after the icons (play.png, next.gif...) can be loaded and then exported as a pack").small().color(muted));
        ui.separator();
        egui::Grid::new("all_icons").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            for name in super::ICON_NAMES {
                let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                let custom = self.ui.icons.get(name).cloned();
                let time = ui.ctx().input(|i| i.time);
                let picture = custom.as_ref().and_then(|p| self.anim(p, 128, 0.0)).map(|a| (a.at(time).id(), a.size, a.animated()));
                match picture {
                    Some((id, [w, h], animated)) => {
                        let fit = 22.0 / w.max(h).max(1) as f32;
                        let area = Rect::from_center_size(rect.center(), vec2(w as f32 * fit, h as f32 * fit));
                        egui::Image::new((id, area.size())).paint_at(ui, area);
                        if animated {
                            ui.ctx().request_repaint();
                        }
                    }
                    None => super::icons::paint_icon(ui.painter(), name, rect.center(), 8.0, text),
                }
                ui.label(name.replace('_', " "));
                if ui.button("change").clicked() {
                    self.pick_then(Kind::Image, move |a, p| {
                        a.ui.icons.insert(name.to_string(), p);
                        a.theme_dirty = true;
                    });
                }
                if custom.is_some() {
                    if ui.button("reset").clicked() {
                        self.ui.icons.remove(name);
                    }
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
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

    fn sticker_inspector(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        ui.label(RichText::new("use the \"add\" menu at the top for images, gifs and audio-reactive elements. drag an element to move it: it attaches to the panel it is dropped on and snaps to centers and dividers (hold shift to place freely).").small().color(muted));
        let mut delete = None;
        for s in self.stickers().to_vec() {
            let name = if s.kind == "image" {
                std::path::Path::new(&s.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            } else {
                super::widgets::kind_label(&s.kind).to_string()
            };
            if ui.selectable_label(self.sel_sticker == Some(s.id), name).clicked() {
                self.sel_sticker = Some(s.id);
            }
        }
        let bpm = self.bpm;
        let screen = ui.ctx().screen_rect();
        let mut reanchor: Option<(u64, String)> = None;
        if let Some(id) = self.sel_sticker {
            let open = &mut self.open_picker;
            let list = if self.fs_open { &mut self.ui.fs.stickers } else { &mut self.ui.stickers };
            if let Some(s) = list.iter_mut().find(|s| s.id == id) {
                ui.separator();
                ui.label(RichText::new(format!("attached to: {}", s.anchor.replace('_', " "))).small().color(muted));
                ui.horizontal_wrapped(|ui| {
                    let anchors: &[&str] = if self.fs_open { &["window", "player_bar"] } else { &["window", "top_bar", "sidebar", "main", "right_panel", "queue_panel", "lyrics_panel", "info_panel", "player_bar"] };
                    for &a in anchors {
                        if ui.small_button(a.replace('_', " ")).clicked() {
                            reanchor = Some((id, a.to_string()));
                        }
                    }
                });
                let kind = s.kind.clone();
                if kind == "image" {
                    ui.label(RichText::new("filters").strong());
                    ui.add(egui::Slider::new(&mut s.pixelate, 0.0..=40.0).text("pixel art (block size)"));
                    if s.pixelate > 1.0 {
                        ui.add(egui::Slider::new(&mut s.pixel_colors, 0..=64).text("pixel art colors (0 = all)"));
                    }
                    ui.add(egui::Slider::new(&mut s.blur, 0.0..=20.0).text("blur"));
                    ui.checkbox(&mut s.grayscale, "grayscale");
                    let mut tint = s.tint.is_some();
                    if ui.checkbox(&mut tint, "color tint").changed() {
                        s.tint = if tint { Some([255, 160, 255]) } else { None };
                    }
                    if let Some(tc) = s.tint.as_mut() {
                        color_row(ui, &format!("el{id}_tint"), "tint color", tc, open, Follow::Key(&mut s.cover_follow, "tint"));
                    }
                    ui.separator();
                } else {
                    ui.label(RichText::new(super::widgets::kind_label(&kind)).strong());
                    if kind != "text" {
                        ui.add(egui::Slider::new(&mut s.w, 20.0..=1400.0).text("width"));
                        ui.add(egui::Slider::new(&mut s.h, 6.0..=900.0).text("height"));
                    } else {
                        ui.add(egui::TextEdit::singleline(&mut s.text).hint_text("{title} - {artist}"));
                        ui.add(egui::Slider::new(&mut s.font_size, 8.0..=120.0).text("font size"));
                    }
                    color_row(ui, &format!("el{id}_c1"), "color", &mut s.color, open, Follow::Key(&mut s.cover_follow, "color"));
                    if kind != "cover" {
                        ui.checkbox(&mut s.gradient, "gradient");
                        if s.gradient {
                            color_row(ui, &format!("el{id}_c2"), "second color", &mut s.color2, open, Follow::Key(&mut s.cover_follow, "color2"));
                        }
                        ui.checkbox(&mut s.rainbow, "rainbow");
                    }
                    if matches!(kind.as_str(), "bars" | "radial" | "mountain" | "dots") {
                        ui.add(egui::Slider::new(&mut s.count, 4..=128).text("count"));
                    }
                    if matches!(kind.as_str(), "bars" | "radial") {
                        ui.add(egui::Slider::new(&mut s.gap, 0.0..=0.9).text("gap"));
                    }
                    if matches!(kind.as_str(), "bars" | "wave") {
                        ui.checkbox(&mut s.mirror, "mirror");
                    }
                    if matches!(kind.as_str(), "bars") {
                        ui.checkbox(&mut s.rounded, "rounded tips");
                    }
                    if kind == "cover" {
                        ui.checkbox(&mut s.rounded, "circle (vinyl)");
                    }
                    if matches!(kind.as_str(), "wave" | "ring" | "mountain") {
                        ui.add(egui::Slider::new(&mut s.thickness, 1.0..=14.0).text("line thickness"));
                    }
                    if matches!(kind.as_str(), "radial" | "cover") {
                        ui.add(egui::Slider::new(&mut s.spin, -180.0..=180.0).text("spin (deg/s)"));
                    }
                    if !matches!(kind.as_str(), "text" | "cover") {
                        ui.add(egui::Slider::new(&mut s.gain, 0.2..=4.0).text("sensitivity"));
                    }
                    if matches!(kind.as_str(), "bars" | "mountain" | "radial" | "dots") {
                        ui.add(egui::Slider::new(&mut s.smooth, 0.0..=1.0).text("smoothing"));
                    }
                    ui.separator();
                }
                ui.add(egui::Slider::new(&mut s.scale, 0.05..=4.0).text("scale"));
                ui.add(egui::Slider::new(&mut s.off_x, -600.0..=600.0).text("offset x (px)"));
                ui.add(egui::Slider::new(&mut s.off_y, -600.0..=600.0).text("offset y (px)"));
                if kind != "text" {
                    ui.add(egui::Slider::new(&mut s.rotation, -180.0..=180.0).text("rotation"));
                }
                ui.add(egui::Slider::new(&mut s.opacity, 0.0..=1.0).text("opacity"));
                glow_editor(ui, &format!("el{id}"), "glow", &mut s.glow, open);
                ui.checkbox(&mut s.front, "in front");
                ui.checkbox(&mut s.snap, "snap to centers and dividers (shift: off)");
                ui.horizontal(|ui| {
                    ui.label("pivot");
                    ui.radio_value(&mut s.origin, 0, "bottom");
                    ui.radio_value(&mut s.origin, 1, "center");
                    ui.radio_value(&mut s.origin, 2, "top");
                });
                ui.separator();
                ui.label(RichText::new("dance").strong());
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.dance, 0, "off");
                    ui.radio_value(&mut s.dance, 1, "beat");
                    ui.radio_value(&mut s.dance, 2, "volume");
                    ui.radio_value(&mut s.dance, 3, "bass");
                    ui.radio_value(&mut s.dance, 4, "vocals");
                    ui.radio_value(&mut s.dance, 5, "high sounds");
                });
                if s.dance != 0 {
                    ui.add(egui::Slider::new(&mut s.dance_amount, 0.0..=0.6).text("height change"));
                    ui.add(egui::Slider::new(&mut s.dance_bounce, 0.0..=1.0).text("bounciness"));
                    ui.add(egui::Slider::new(&mut s.dance_squash, 0.0..=1.0).text("squash"));
                    ui.label(
                        RichText::new(if bpm > 0.0 { format!("detected tempo about {bpm:.0} bpm") } else { "play a song to detect the tempo".to_string() })
                            .small()
                            .color(muted),
                    );
                }
                if ui.button("delete element").clicked() {
                    delete = Some(id);
                }
            }
        }
        if let Some((id, a)) = reanchor {
            if let Some(s) = self.stickers().iter().find(|s| s.id == id).cloned() {
                let pv = self.sticker_pivot(&s, screen);
                self.set_anchor(id, pv, &a, screen);
            }
        }
        if let Some(id) = delete {
            self.stickers_mut().retain(|s| s.id != id);
            self.sel_sticker = None;
        }
    }
}
