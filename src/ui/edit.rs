use crate::app::{App, Region};
use crate::config::Sticker;
use crate::gfx::Fx;
use eframe::egui::{self, pos2, vec2, Color32, Id, LayerId, Order, Pos2, Rect, Sense};

const PANELS: [&str; 8] = ["top_bar", "sidebar", "right_panel", "queue_panel", "lyrics_panel", "info_panel", "player_bar", "main"];

pub(super) fn label_of(r: &Region) -> String {
    match r {
        Region::Global => "colors".into(),
        Region::Buttons => "buttons".into(),
        Region::Text => "text".into(),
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

impl App {
    /// The album cover as a full-window background (with the same blur / pixel art / darken as an image).
    fn draw_cover_background(&mut self, ctx: &egui::Context) {
        let (blur, pix, pal) = (self.ui.bg_blur, self.ui.bg_pixel as u32, self.ui.bg_pixel_colors);
        let key = format!("{}|{blur:.1}|{pix}|{pal}", self.cover_gen);
        if self.cover_bg.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
            let Some(ci) = self.cover_image.as_ref() else { return };
            let Some(mut img) = image::RgbaImage::from_raw(ci.size[0] as u32, ci.size[1] as u32, ci.as_raw().to_vec()) else { return };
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
    pub(super) fn stickers(&self) -> &[Sticker] {
        if self.fs_open { &self.ui.fs.stickers } else { &self.ui.stickers }
    }

    pub(super) fn stickers_mut(&mut self) -> &mut Vec<Sticker> {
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
        // (this runs twice in a frame, for the ones behind and the ones in front)
        if t != self.element_seen {
            if playing {
                self.element_clock += (t - self.element_seen).clamp(0.0, 0.1);
            }
            self.element_seen = t;
        }
        let clock = self.element_clock;
        let stickers: Vec<Sticker> = stickers.into_iter().map(|s| self.eff_sticker(s)).collect();
        for s in stickers {
            let is_img = s.kind == "image";
            let (base, tid) = if is_img {
                let fx = Fx { max: 512, blur: s.blur, pix: s.pixelate as u32, pal: s.pixel_colors, gray: s.grayscale };
                let (tid, [w, h]) = {
                    let Some(a) = self.anim_fx(&s.path, fx) else { continue };
                    (a.at(t).id(), a.size)
                };
                (vec2(w as f32, h as f32) * s.scale.max(0.05) * fscale, Some(tid))
            } else {
                if playing || self.is_settling() || self.wsmooth.get(&s.id).is_some_and(|v| v.iter().any(|v| *v > 0.004)) {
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
                // after a pause it still swings back to its own shape
                dancing |= playing || st.0.abs() > 0.002 || st.1.abs() > 0.02;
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
                let r = self.draw_widget(painter, &s, base, pivot, sx, sy, clock);
                self.sticker_rects.push((s.id, r));
            }
        }
        if dancing {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn selected_rect(&self) -> Option<Rect> {
        match &self.edit_target {
            Region::Global | Region::Background | Region::FsBackground => None,
            Region::Stickers => self
                .sel_sticker
                .and_then(|id| self.sticker_rects.iter().find(|(i, _)| *i == id).map(|(_, r)| r.expand(6.0))),
            r => self.regions.iter().find(|(rr, _)| rr == r).map(|(_, rc)| *rc),
        }
    }

    pub fn add_widget(&mut self, kind: &str) {
        self.add_element(super::widgets::widget_defaults(kind));
    }

    /// Puts an element on the screen that is showing and selects it.
    pub(super) fn add_element(&mut self, mut s: Sticker) {
        s.id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.sel_sticker = Some(s.id);
        self.stickers_mut().push(s);
        self.edit_target = Region::Stickers;
    }

    /// Attaches an element to another part without moving it.
    pub(super) fn attach_element(&mut self, id: u64, to: &str, screen: Rect) {
        if let Some(pivot) = self.stickers().iter().find(|s| s.id == id).map(|s| self.sticker_base(s, screen)) {
            self.set_anchor(id, pivot, to, screen);
        }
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
        let accent = super::controls::accent(self.ui.accent);

        let sel_rect = self.selected_rect();
        let overlay = egui::Area::new(Id::new("edit_overlay"))
            .order(Order::Middle)
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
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
        // the name of a part in its corner
        let tag = |r: &Rect, name: &str| {
            let text = hl.layout_no_wrap(name.to_string(), egui::FontId::proportional(12.0), super::controls::ink(accent));
            let mut at = r.min.max(screen.min);
            if r.height() < 60.0 {
                // next to small things, not on top of them
                at.y = (r.top() - text.size().y - 5.0).max(screen.top());
            }
            hl.rect_filled(Rect::from_min_size(at, text.size() + vec2(12.0, 5.0)), egui::Rounding { se: 6.0, ..Default::default() }, accent);
            hl.galley(at + vec2(6.0, 2.0), text, Color32::WHITE);
        };
        if let Some(r) = sel_rect {
            hl.rect_stroke(r.shrink(1.0), 2.0, egui::Stroke::new(2.0_f32, accent));
            if self.edit_target != Region::Stickers {
                tag(&r, &label_of(&self.edit_target));
            }
        }
        if self.drag_sticker.is_some() {
            // nothing else is pointed at while something is moved
        } else if let Some(id) = hit_sticker {
            if let Some((_, r)) = self.sticker_rects.iter().find(|(i, _)| *i == id) {
                hl.rect_stroke(*r, 2.0, egui::Stroke::new(1.5_f32, accent));
            }
        } else if let Some((reg, r)) = hit_region.as_ref().filter(|(reg, _)| *reg != self.edit_target) {
            hl.rect_filled(*r, 0.0, super::controls::faint(accent, 0.08));
            hl.rect_stroke(r.shrink(0.5), 0.0, egui::Stroke::new(1.0_f32, accent));
            tag(r, &label_of(reg));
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

        self.draw_editor(ctx);
    }
}
