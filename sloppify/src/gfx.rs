use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{AnimationDecoder, DynamicImage};
use std::io::{BufReader, Read};
use std::process::Stdio;

pub struct Anim {
    pub frames: Vec<TextureHandle>,
    pub delays: Vec<f32>,
    pub total: f32,
    pub size: [usize; 2],
}

impl Anim {
    pub fn at(&self, t: f64) -> &TextureHandle {
        if self.frames.len() == 1 || self.total <= 0.0 {
            return &self.frames[0];
        }
        let mut t = (t % self.total as f64) as f32;
        for (i, d) in self.delays.iter().enumerate() {
            if t < *d {
                return &self.frames[i];
            }
            t -= d;
        }
        &self.frames[self.frames.len() - 1]
    }

    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fx {
    pub max: u32,
    pub blur: f32,
    /// pixel-art block size in source pixels (0/1 = off)
    pub pix: u32,
    /// pixel-art palette size (0 = keep the colours that are there)
    pub pal: u32,
    pub gray: bool,
}

impl Fx {
    pub fn plain(max: u32, blur: f32) -> Self {
        Self { max, blur, pix: 0, pal: 0, gray: false }
    }

    pub fn key(&self, path: &str) -> String {
        format!("{path}|{}|{:.1}|{}|{}|{}", self.max, self.blur, self.pix, self.pal, self.gray as u8)
    }
}

/// Real pixel art: every block of `block` x `block` pixels becomes ONE flat
/// colour, taken from the colour that is most common in the block. Nothing is
/// averaged, so no new in-between colours appear, and edges are hard (a block
/// is either fully there or fully transparent). `colors` > 0 also limits the
/// whole picture to that many colours.
/// A theme colour taken from the album cover colour `cc`. `base` is the colour the user had picked:
/// it tells whether the theme is dark or light so backgrounds stay readable.
pub fn derive_from_cover(key: &str, cc: [u8; 3], base: [u8; 3]) -> [u8; 3] {
    let (h, s, _v) = rgb_to_hsv(cc);
    let light = !crate::theme::is_dark(base);
    let mk = |s: f32, v: f32| hsv_to_rgb(h, s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    match key {
        "background" => if light { mk(s * 0.10, 0.96) } else { mk(s * 0.8, 0.09) },
        "panel" => if light { mk(s * 0.14, 0.92) } else { mk(s * 0.7, 0.06) },
        "surface" => if light { mk(s * 0.2, 0.86) } else { mk(s * 0.6, 0.18) },
        "text" => if light { mk(s * 0.6, 0.12) } else { mk(s * 0.12, 0.96) },
        "muted" => if light { mk(s * 0.35, 0.40) } else { mk(s * 0.25, 0.68) },
        "accent_dark" => mk(s, _v * 0.55),
        _ => cc,
    }
}

/// Plain HSV on the colour values as they are shown (not linear light), which is what picks a "dark" or "light" colour.
fn rgb_to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    let h = if d < 1e-6 {
        0.0
    } else if mx == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if mx == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if mx < 1e-6 { 0.0 } else { d / mx }, mx)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let k = |n: f32| {
        let p = ((n + h * 6.0) % 6.0 - 3.0).abs() - 1.0;
        v * (1.0 - s * p.clamp(0.0, 1.0))
    };
    [(k(0.0) * 255.0).round() as u8, (k(4.0) * 255.0).round() as u8, (k(2.0) * 255.0).round() as u8]
}

/// A soft white halo in the shape of the picture: the picture's transparency, padded and blurred.
/// It is tinted with the glow colour when drawn, so one mask serves every colour.
/// Returns the image and the padding that was added on each side, in its own pixels.
pub fn glow_mask(path: &str, radius: f32) -> Option<(ColorImage, u32)> {
    let img = image::open(path).ok()?.to_rgba8();
    let max = 256.0;
    let k = (max / img.width().max(img.height()) as f32).min(1.0);
    let (w, h) = (((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1));
    let small = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    let pad = ((radius * k).ceil() as u32).clamp(2, 64);
    let mut out = image::RgbaImage::from_pixel(w + pad * 2, h + pad * 2, image::Rgba([255, 255, 255, 0]));
    for (x, y, p) in small.enumerate_pixels() {
        out.put_pixel(x + pad, y + pad, image::Rgba([255, 255, 255, p[3]]));
    }
    let mut blurred = image::imageops::blur(&out, (pad as f32 / 2.0).max(1.0));
    for p in blurred.pixels_mut() {
        // the edge of a blurred shape is only half as strong: lift it so the halo is visible
        p[3] = (p[3] as f32 * 2.0).min(255.0) as u8;
    }
    Some((ColorImage::from_rgba_unmultiplied([blurred.width() as usize, blurred.height() as usize], blurred.as_raw()), pad))
}

pub fn pixel_art(src: &image::RgbaImage, block: u32, colors: u32) -> image::RgbaImage {
    use std::collections::HashMap;
    let block = block.max(1);
    let (ow, oh) = src.dimensions();
    let (w, h) = (ow.div_ceil(block), oh.div_ceil(block));
    let mut cells: Vec<Option<[u8; 3]>> = Vec::with_capacity((w * h) as usize);
    for cy in 0..h {
        for cx in 0..w {
            let (x0, y0) = (cx * block, cy * block);
            let (x1, y1) = ((x0 + block).min(ow), (y0 + block).min(oh));
            // histogram over coarse colour bins (5 bits per channel)
            let mut hist: HashMap<u16, (u32, [u32; 3])> = HashMap::new();
            let (mut opaque, mut total) = (0u32, 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = src.get_pixel(x, y).0;
                    total += 1;
                    if p[3] >= 128 {
                        opaque += 1;
                        let key = ((p[0] as u16 >> 3) << 10) | ((p[1] as u16 >> 3) << 5) | (p[2] as u16 >> 3);
                        let e = hist.entry(key).or_insert((0, [0; 3]));
                        e.0 += 1;
                        for k in 0..3 {
                            e.1[k] += p[k] as u32;
                        }
                    }
                }
            }
            if opaque * 2 < total || hist.is_empty() {
                cells.push(None);
                continue;
            }
            // most common bin wins (ties: the lower key, so the result is stable)
            let (_, (n, sum)) = hist.iter().max_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.0.cmp(a.0))).unwrap();
            cells.push(Some([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]));
        }
    }
    if colors > 0 {
        let pts: Vec<[u8; 3]> = cells.iter().flatten().copied().collect();
        let pal = median_cut(&pts, colors as usize);
        if !pal.is_empty() {
            for c in cells.iter_mut().flatten() {
                let best = pal
                    .iter()
                    .min_by_key(|p| {
                        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
                        d(p[0], c[0]) + d(p[1], c[1]) + d(p[2], c[2])
                    })
                    .unwrap();
                *c = *best;
            }
        }
    }
    let mut out = image::RgbaImage::new(ow, oh);
    for y in 0..oh {
        for x in 0..ow {
            let cell = cells[((y / block) * w + x / block) as usize];
            out.put_pixel(
                x,
                y,
                match cell {
                    Some(c) => image::Rgba([c[0], c[1], c[2], 255]),
                    None => image::Rgba([0, 0, 0, 0]),
                },
            );
        }
    }
    out
}

/// Picks `n` representative colours by repeatedly splitting the box with the widest colour range.
fn median_cut(pts: &[[u8; 3]], n: usize) -> Vec<[u8; 3]> {
    if pts.is_empty() || n == 0 {
        return vec![];
    }
    let mut boxes: Vec<Vec<[u8; 3]>> = vec![pts.to_vec()];
    while boxes.len() < n {
        // the box with the biggest spread in any channel
        let range = |b: &Vec<[u8; 3]>| -> (usize, i32) {
            (0..3)
                .map(|ch| {
                    let (lo, hi) = b.iter().fold((255i32, 0i32), |(lo, hi), p| (lo.min(p[ch] as i32), hi.max(p[ch] as i32)));
                    (ch, hi - lo)
                })
                .max_by_key(|r| r.1)
                .unwrap()
        };
        let Some((idx, (ch, spread))) = boxes.iter().enumerate().filter(|(_, b)| b.len() > 1).map(|(i, b)| (i, range(b))).max_by_key(|(_, r)| r.1) else { break };
        if spread == 0 {
            break;
        }
        let mut b = boxes.swap_remove(idx);
        b.sort_by_key(|p| p[ch]);
        let upper = b.split_off(b.len() / 2);
        boxes.push(b);
        boxes.push(upper);
    }
    boxes
        .iter()
        .map(|b| {
            let n = b.len() as u32;
            let s = b.iter().fold([0u32; 3], |mut a, p| {
                for k in 0..3 {
                    a[k] += p[k] as u32;
                }
                a
            });
            [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8]
        })
        .collect()
}

fn to_color_image(img: DynamicImage, fx: &Fx) -> ColorImage {
    let img = if img.width().max(img.height()) > fx.max {
        img.thumbnail(fx.max, fx.max)
    } else {
        img
    };
    let img = if fx.blur > 0.5 { img.blur(fx.blur) } else { img };
    let img = if fx.gray { img.grayscale() } else { img };
    let img = if fx.pix > 1 { DynamicImage::ImageRgba8(pixel_art(&img.to_rgba8(), fx.pix, fx.pal)) } else { img };
    let rgba = img.to_rgba8();
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
}

fn finish(ctx: &egui::Context, name: &str, imgs: Vec<(ColorImage, f32)>, nearest: bool) -> Option<Anim> {
    if imgs.is_empty() {
        return None;
    }
    let size = imgs[0].0.size;
    let opts = if nearest { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
    let mut frames = Vec::new();
    let mut delays = Vec::new();
    for (i, (img, d)) in imgs.into_iter().enumerate() {
        frames.push(ctx.load_texture(format!("{name}#{i}"), img, opts));
        delays.push(d);
    }
    let total = delays.iter().sum();
    Some(Anim { frames, delays, total, size })
}

pub fn is_video(path: &str) -> bool {
    let p = path.to_lowercase();
    ["mp4", "webm", "mkv", "mov", "avi", "m4v"].iter().any(|e| p.ends_with(e))
}

pub fn load_anim(ctx: &egui::Context, name: &str, path: &str, fx: &Fx) -> Option<Anim> {
    let lower = path.to_lowercase();
    // pixel art must never be smoothed when it is drawn, at any size or rotation
    let nearest = fx.pix > 1;
    if lower.ends_with(".gif") {
        let dec = image::codecs::gif::GifDecoder::new(BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
        let mut out = Vec::new();
        let mut budget: usize = 160 * 1024 * 1024;
        for f in dec.into_frames().take(400) {
            let f = f.ok()?;
            let (n, d) = f.delay().numer_denom_ms();
            let delay = (n as f32 / d.max(1) as f32 / 1000.0).max(0.02);
            let ci = to_color_image(DynamicImage::ImageRgba8(f.into_buffer()), fx);
            let bytes = ci.size[0] * ci.size[1] * 4;
            if bytes > budget {
                break;
            }
            budget -= bytes;
            out.push((ci, delay));
        }
        return finish(ctx, name, out, nearest);
    }
    if is_video(&lower) {
        let (w, h) = (320usize, 180usize);
        let mut child = crate::sys::ffmpeg()
            .args(["-v", "error", "-t", "15", "-i", path, "-vf"])
            .arg(format!("fps=10,scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"))
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut buf = Vec::new();
        child.stdout.take()?.read_to_end(&mut buf).ok()?;
        let _ = child.wait();
        let fsz = w * h * 4;
        let mut out = Vec::new();
        for chunk in buf.chunks_exact(fsz) {
            let img = image::RgbaImage::from_raw(w as u32, h as u32, chunk.to_vec())?;
            out.push((to_color_image(DynamicImage::ImageRgba8(img), fx), 0.1));
        }
        return finish(ctx, name, out, nearest);
    }
    let img = image::load_from_memory(&std::fs::read(path).ok()?).ok()?;
    finish(ctx, name, vec![(to_color_image(img, fx), 0.0)], nearest)
}

pub fn dominant(img: &ColorImage) -> Option<[u8; 3]> {
    let mut bins = [(0f32, 0f32, 0f32, 0f32); 12];
    let step = (img.pixels.len() / 6000).max(1);
    for p in img.pixels.iter().step_by(step) {
        let (r, g, b) = (p.r() as f32 / 255.0, p.g() as f32 / 255.0, p.b() as f32 / 255.0);
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        let d = mx - mn;
        if mx < 0.18 || d < 0.12 {
            continue;
        }
        let sat = d / mx;
        let hue = if mx == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        let bin = ((hue / 6.0) * 12.0) as usize % 12;
        let w = sat * mx;
        let e = &mut bins[bin];
        e.0 += w;
        e.1 += r * w;
        e.2 += g * w;
        e.3 += b * w;
    }
    let best = bins.iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))?;
    if best.0 <= 0.0 {
        return None;
    }
    let to8 = |v: f32| ((v / best.0).clamp(0.0, 1.0) * 255.0) as u8;
    Some(vibrant([to8(best.1), to8(best.2), to8(best.3)]))
}

pub fn vibrant(rgb: [u8; 3]) -> [u8; 3] {
    let mut h = egui::ecolor::Hsva::from_srgb(rgb);
    h.s = (h.s * 1.3 + 0.12).min(1.0);
    h.v = h.v.clamp(0.8, 1.0);
    h.to_srgb()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_art_never_blends_colours() {
        // a hard black/white diagonal edge: blocks that straddle it must come out black OR white, never grey
        let mut img = image::RgbaImage::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let v = if x + y < 64 { 0 } else { 255 };
                img.put_pixel(x, y, image::Rgba([v, v, v, 255]));
            }
        }
        let out = pixel_art(&img, 8, 0);
        assert!(out.pixels().all(|p| p.0 == [0, 0, 0, 255] || p.0 == [255, 255, 255, 255]), "found a blended colour");
        // every 8x8 block is one flat colour
        for by in 0..8 {
            for bx in 0..8 {
                let first = *out.get_pixel(bx * 8, by * 8);
                for y in 0..8 {
                    for x in 0..8 {
                        assert_eq!(*out.get_pixel(bx * 8 + x, by * 8 + y), first);
                    }
                }
            }
        }
    }

    #[test]
    fn pixel_art_has_hard_edges_and_a_limited_palette() {
        // a soft-edged red circle on transparent: alpha must end up fully on or fully off
        let mut img = image::RgbaImage::new(64, 64);
        for y in 0..64u32 {
            for x in 0..64u32 {
                let d = (((x as f32 - 32.0).powi(2) + (y as f32 - 32.0).powi(2)).sqrt() - 24.0).clamp(-4.0, 4.0);
                let a = (255.0 * (0.5 - d / 8.0)) as u8;
                img.put_pixel(x, y, image::Rgba([200, (x * 4) as u8, 50, a]));
            }
        }
        let out = pixel_art(&img, 4, 4);
        assert!(out.pixels().all(|p| p[3] == 0 || p[3] == 255), "alpha must be hard");
        let mut colours: Vec<[u8; 3]> = out.pixels().filter(|p| p[3] == 255).map(|p| [p[0], p[1], p[2]]).collect();
        colours.sort();
        colours.dedup();
        assert!(colours.len() <= 4, "{} colours", colours.len());
        assert!(out.pixels().any(|p| p[3] == 0) && out.pixels().any(|p| p[3] == 255));
    }

    #[test]
    fn cover_colours_keep_themes_readable() {
        let red = [200, 40, 50];
        let bg_dark = derive_from_cover("background", red, [18, 18, 18]);
        let text_dark = derive_from_cover("text", red, [18, 18, 18]);
        assert!(bg_dark.iter().all(|&c| c < 60), "dark theme keeps a dark background: {bg_dark:?}");
        assert!(text_dark.iter().all(|&c| c > 200), "and light text: {text_dark:?}");
        let bg_light = derive_from_cover("background", red, [250, 250, 250]);
        assert!(bg_light.iter().all(|&c| c > 200), "light theme keeps a light background: {bg_light:?}");
        assert_eq!(derive_from_cover("accent", red, [0, 0, 0]), red);
    }
}
