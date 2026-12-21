use crate::app::App;
use crate::config::Sticker;
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

pub const WIDGET_KINDS: [(&str, &str); 9] = [
    ("bars", "spectrum bars"),
    ("wave", "waveform"),
    ("mountain", "spectrum mountain"),
    ("radial", "radial spectrum"),
    ("ring", "pulse ring"),
    ("dots", "dot equalizer"),
    ("meter", "level meter"),
    ("text", "now playing text"),
    ("cover", "spinning cover"),
];

pub fn kind_label(kind: &str) -> &'static str {
    WIDGET_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, l)| *l).unwrap_or("element")
}

pub fn widget_defaults(kind: &str) -> Sticker {
    let mut s = Sticker { kind: kind.to_string(), ..Default::default() };
    match kind {
        "bars" => {
            s.w = 360.0;
            s.h = 120.0;
            s.count = 32;
            s.gradient = true;
        }
        "wave" => {
            s.w = 360.0;
            s.h = 100.0;
            s.origin = 1;
        }
        "mountain" => {
            s.w = 360.0;
            s.h = 120.0;
            s.count = 48;
            s.gradient = true;
        }
        "radial" => {
            s.w = 220.0;
            s.h = 220.0;
            s.origin = 1;
            s.count = 48;
            s.spin = 15.0;
            s.gradient = true;
        }
        "ring" => {
            s.w = 160.0;
            s.h = 160.0;
            s.origin = 1;
            s.thickness = 4.0;
        }
        "dots" => {
            s.w = 240.0;
            s.h = 110.0;
            s.count = 32;
            s.gradient = true;
        }
        "meter" => {
            s.w = 240.0;
            s.h = 14.0;
            s.origin = 1;
            s.gradient = true;
        }
        "text" => {
            s.origin = 1;
            s.font_size = 22.0;
            s.color = [255, 255, 255];
        }
        "cover" => {
            s.w = 160.0;
            s.h = 160.0;
            s.origin = 1;
            s.spin = 20.0;
        }
        _ => {}
    }
    s
}

struct Tf {
    pivot: Pos2,
    sx: f32,
    sy: f32,
    sin: f32,
    cos: f32,
}

impl Tf {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        let (lx, ly) = (x * self.sx, y * self.sy);
        self.pivot + vec2(lx * self.cos - ly * self.sin, lx * self.sin + ly * self.cos)
    }
}

fn quad(mesh: &mut Mesh, pts: [Pos2; 4], cols: [Color32; 4]) {
    let base = mesh.vertices.len() as u32;
    for (p, col) in pts.iter().zip(cols.iter()) {
        mesh.colored_vertex(*p, *col);
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn band_at(bands: &[f32], i: usize, n: usize) -> f32 {
    let f = (i as f32 + 0.5) / n as f32 * bands.len() as f32 - 0.5;
    let a = f.floor().max(0.0) as usize;
    let b = (a + 1).min(bands.len() - 1);
    let fr = (f - a as f32).clamp(0.0, 1.0);
    bands[a.min(bands.len() - 1)] * (1.0 - fr) + bands[b] * fr
}

impl App {
    pub fn draw_widget(&mut self, painter: &Painter, s: &Sticker, base: Vec2, pivot: Pos2, sx: f32, sy: f32, t: f64) -> Rect {
        let pvv = match s.origin {
            0 => vec2(0.5, 1.0),
            1 => vec2(0.5, 0.5),
            _ => vec2(0.5, 0.0),
        };
        let (sin, cos) = s.rotation.to_radians().sin_cos();
        let tf = Tf { pivot, sx, sy, sin, cos };
        let (w, h) = (base.x, base.y);
        let (left, top) = (-pvv.x * w, -pvv.y * h);
        let (right, bottom) = (left + w, top + h);
        let (cx, cy) = (left + w / 2.0, top + h / 2.0);
        let alpha = s.opacity.clamp(0.0, 1.0);
        let col1 = c(s.color).linear_multiply(alpha);
        let col2 = c(s.color2).linear_multiply(alpha);
        let tt = t as f32;
        let color_at = |i: f32| -> Color32 {
            if s.rainbow {
                Color32::from(egui::ecolor::Hsva::new((i + tt * 0.15).rem_euclid(1.0), 0.8, 1.0, 1.0)).linear_multiply(alpha)
            } else if s.gradient {
                col1.lerp_to_gamma(col2, i.clamp(0.0, 1.0))
            } else {
                col1
            }
        };
        let avg = (sx + sy) * 0.5;

        let target = self.audio.bands.clone();
        let sm = self.wsmooth.entry(s.id).or_insert_with(|| vec![0.0; target.len()]);
        let rel = 0.6 - 0.52 * s.smooth.clamp(0.0, 1.0);
        for (i, v) in sm.iter_mut().enumerate() {
            let tg = (target[i] * s.gain).min(1.5);
            if tg > *v {
                *v += (tg - *v) * 0.75;
            } else {
                *v += (tg - *v) * rel;
            }
        }
        let bands = sm.clone();
        let mut bbox = vec![tf.p(left, top), tf.p(right, top), tf.p(right, bottom), tf.p(left, bottom)];

        match s.kind.as_str() {
            "bars" => {
                let n = s.count.clamp(4, 128) as usize;
                let slot = w / n as f32;
                let bw = slot * (1.0 - s.gap.clamp(0.0, 0.9));
                for i in 0..n {
                    let v = band_at(&bands, i, n).min(1.0);
                    let bh = (v * h * if s.mirror { 0.5 } else { 1.0 }).max(2.0);
                    let x0 = left + i as f32 * slot + (slot - bw) / 2.0;
                    let x1 = x0 + bw;
                    let col = color_at(i as f32 / n as f32);
                    let (y0, y1) = if s.mirror { (cy - bh, cy + bh) } else { (bottom - bh, bottom) };
                    painter.add(Shape::convex_polygon(vec![tf.p(x0, y0), tf.p(x1, y0), tf.p(x1, y1), tf.p(x0, y1)], col, Stroke::NONE));
                    if s.rounded {
                        painter.circle_filled(tf.p((x0 + x1) / 2.0, y0), bw * 0.5 * avg, col);
                        if s.mirror {
                            painter.circle_filled(tf.p((x0 + x1) / 2.0, y1), bw * 0.5 * avg, col);
                        }
                    }
                }
            }
            "wave" => {
                let wave = self.audio.wave.clone();
                let n = wave.len();
                let sw = (s.thickness * avg).max(1.0);
                for i in 0..n - 1 {
                    let x0 = left + w * i as f32 / (n - 1) as f32;
                    let x1 = left + w * (i + 1) as f32 / (n - 1) as f32;
                    let amp = |v: f32| (v * s.gain * h * 1.6).clamp(-h / 2.0, h / 2.0);
                    let col = color_at(i as f32 / n as f32);
                    painter.line_segment([tf.p(x0, cy - amp(wave[i])), tf.p(x1, cy - amp(wave[i + 1]))], Stroke::new(sw, col));
                    if s.mirror {
                        painter.line_segment(
                            [tf.p(x0, cy + amp(wave[i])), tf.p(x1, cy + amp(wave[i + 1]))],
                            Stroke::new(sw * 0.7, col.linear_multiply(0.35)),
                        );
                    }
                }
            }
            "mountain" => {
                let n = s.count.clamp(8, 128) as usize;
                let mut mesh = Mesh::default();
                let mut prev: Option<(Pos2, Pos2, Color32)> = None;
                for i in 0..=n {
                    let v = band_at(&bands, i, n + 1).min(1.0);
                    let x = left + w * i as f32 / n as f32;
                    let top_p = tf.p(x, bottom - v * h);
                    let bot_p = tf.p(x, bottom);
                    let ct = color_at(i as f32 / n as f32);
                    if let Some((pt, pb, pc)) = prev {
                        quad(&mut mesh, [pt, top_p, bot_p, pb], [pc, ct, ct.linear_multiply(0.12), pc.linear_multiply(0.12)]);
                        painter.line_segment([pt, top_p], Stroke::new((s.thickness * avg).max(1.0), pc));
                    }
                    prev = Some((top_p, bot_p, ct));
                }
                painter.add(Shape::mesh(mesh));
            }
            "radial" => {
                let n = s.count.clamp(8, 128) as usize;
                let r0 = w.min(h) * 0.28;
                let maxlen = w.min(h) * 0.22;
                let a0 = (tt * s.spin).to_radians();
                let bw = (std::f32::consts::TAU * r0 / n as f32 * (1.0 - s.gap.clamp(0.0, 0.9)) * avg).max(1.0);
                for i in 0..n {
                    let a = a0 + i as f32 / n as f32 * std::f32::consts::TAU;
                    let v = band_at(&bands, i, n).min(1.0);
                    let len = (v * maxlen).max(2.0);
                    let d = vec2(a.cos(), a.sin());
                    painter.line_segment(
                        [tf.p(cx + d.x * r0, cy + d.y * r0), tf.p(cx + d.x * (r0 + len), cy + d.y * (r0 + len))],
                        Stroke::new(bw, color_at(i as f32 / n as f32)),
                    );
                }
            }
            "ring" => {
                let center = tf.p(cx, cy);
                let rmax = w.min(h) / 2.0 * avg;
                let lvl = ((0.5 * self.dance_pulse + 0.5 * self.dance_level) * s.gain).min(1.0);
                let r = rmax * (0.55 + 0.4 * lvl);
                painter.circle_filled(center, r, col1.linear_multiply(0.12));
                painter.circle_stroke(center, r, Stroke::new((s.thickness * avg).max(1.0), color_at(0.0)));
                let rip = rmax * (0.6 + 0.4 * (1.0 - self.dance_pulse));
                painter.circle_stroke(center, rip, Stroke::new((s.thickness * 0.5 * avg).max(1.0), col2.linear_multiply(self.dance_pulse.clamp(0.0, 1.0))));
            }
            "dots" => {
                let cols = (s.count / 2).clamp(4, 40) as usize;
                let rows = 8usize;
                let radius = (w / cols as f32).min(h / rows as f32) * 0.38;
                for i in 0..cols {
                    let v = band_at(&bands, i, cols).min(1.0);
                    for r in 0..rows {
                        let lit = (r as f32 + 0.5) / rows as f32 <= v;
                        let col = color_at(r as f32 / rows as f32);
                        let p = tf.p(left + (i as f32 + 0.5) * w / cols as f32, bottom - (r as f32 + 0.5) * h / rows as f32);
                        painter.circle_filled(p, radius * avg, if lit { col } else { col.linear_multiply(0.12) });
                    }
                }
            }
            "meter" => {
                let frac = (self.dance_level * s.gain).clamp(0.0, 1.0);
                let mut mesh = Mesh::default();
                let track = col1.linear_multiply(0.2);
                quad(&mut mesh, [tf.p(left, top), tf.p(right, top), tf.p(right, bottom), tf.p(left, bottom)], [track; 4]);
                let fx = left + w * frac;
                quad(
                    &mut mesh,
                    [tf.p(left, top), tf.p(fx, top), tf.p(fx, bottom), tf.p(left, bottom)],
                    [color_at(0.0), color_at(frac), color_at(frac), color_at(0.0)],
                );
                painter.add(Shape::mesh(mesh));
            }
            "text" => {
                let (artist, title, album) = self.queue.current.clone().map(|tr| self.meta(&tr)).unwrap_or_default();
                let mut txt = s.text.replace("{title}", &title).replace("{artist}", &artist).replace("{album}", &album);
                if txt.trim().is_empty() || txt.trim() == "-" {
                    txt = "♪".into();
                }
                let ratio = base.x / s.w.max(1.0);
                let galley = painter.layout_no_wrap(txt, FontId::proportional((s.font_size * ratio).max(6.0)), col1);
                let gs = galley.size();
                let pos = pivot - vec2(pvv.x * gs.x, pvv.y * gs.y);
                painter.galley(pos, galley, col1);
                bbox = vec![pos, pos + gs];
            }
            "cover" => {
                let side = w.min(h);
                let r = side / 2.0;
                let spin = (tt * s.spin).to_radians();
                match &self.cover {
                    Some(tex) => {
                        let col = Color32::from_white_alpha((alpha * 255.0) as u8);
                        let mut mesh = Mesh::with_texture(tex.id());
                        if s.rounded {
                            mesh.vertices.push(egui::epaint::Vertex { pos: tf.p(cx, cy), uv: pos2(0.5, 0.5), color: col });
                            let n = 64;
                            let (ss, cs) = spin.sin_cos();
                            for k in 0..=n {
                                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                                let (vx, vy) = (a.cos() * 0.5, a.sin() * 0.5);
                                let uv = pos2(0.5 + vx * cs + vy * ss, 0.5 - vx * ss + vy * cs);
                                mesh.vertices.push(egui::epaint::Vertex { pos: tf.p(cx + a.cos() * r, cy + a.sin() * r), uv, color: col });
                            }
                            for k in 0..n as u32 {
                                mesh.indices.extend_from_slice(&[0, k + 1, k + 2]);
                            }
                        } else {
                            let (ss, cs) = spin.sin_cos();
                            for (ux, uy) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                                let (px, py) = ((ux - 0.5) * side, (uy - 0.5) * side);
                                let (rx, ry) = (px * cs - py * ss, px * ss + py * cs);
                                mesh.vertices.push(egui::epaint::Vertex { pos: tf.p(cx + rx, cy + ry), uv: pos2(ux, uy), color: col });
                            }
                            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                        }
                        painter.add(Shape::mesh(mesh));
                    }
                    None => {
                        painter.circle_filled(tf.p(cx, cy), r * avg, c(self.ui.surface).linear_multiply(alpha));
                    }
                }
            }
            _ => {}
        }
        Rect::from_points(&bbox)
    }
}
