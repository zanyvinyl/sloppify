pub const BANDS: usize = 64;

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        let mut i = 0;
        while i < n {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (i + k, i + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
            i += len;
        }
        len <<= 1;
    }
}

pub fn band_edges(rate: u32) -> Vec<f32> {
    let hi = 16000.0f32.min(rate as f32 / 2.0 - 1.0);
    let lo = 40.0f32;
    (0..=BANDS).map(|k| lo * (hi / lo).powf(k as f32 / BANDS as f32)).collect()
}

pub fn spectrum(samples: &[f32], rate: u32) -> Vec<f32> {
    let n = samples.len().next_power_of_two() / if samples.len().is_power_of_two() { 1 } else { 2 };
    let n = n.max(64);
    let mut re: Vec<f32> = (0..n)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (n - 1) as f32).cos();
            samples.get(samples.len().saturating_sub(n) + i).copied().unwrap_or(0.0) * w
        })
        .collect();
    let mut im = vec![0.0f32; n];
    fft(&mut re, &mut im);
    let edges = band_edges(rate);
    let bin = |f: f32| (f * n as f32 / rate as f32).max(1.0);
    (0..BANDS)
        .map(|b| {
            let a = bin(edges[b]).floor() as usize;
            let z = (bin(edges[b + 1]).ceil() as usize).max(a + 1).min(n / 2);
            let mut m = 0.0f32;
            for k in a..z {
                m = m.max((re[k] * re[k] + im[k] * im[k]).sqrt());
            }
            let mag = m / (n as f32 / 4.0);
            (mag * 6.0).sqrt().min(1.0)
        })
        .collect()
}

/// Average strength of the spectrum between two frequencies (Hz).
pub fn band_energy(bands: &[f32], rate: u32, lo: f32, hi: f32) -> f32 {
    let edges = band_edges(rate);
    let (mut sum, mut n) = (0.0, 0);
    for (b, v) in bands.iter().enumerate().take(BANDS) {
        let centre = (edges[b] * edges[b + 1]).sqrt();
        if centre >= lo && centre <= hi {
            sum += *v;
            n += 1;
        }
    }
    if n == 0 { 0.0 } else { sum / n as f32 }
}

/// Parts of the sound a sprite can dance to: (low Hz, high Hz).
pub const DANCE_BASS: (f32, f32) = (40.0, 160.0);
pub const DANCE_VOCALS: (f32, f32) = (300.0, 3400.0);
pub const DANCE_TREBLE: (f32, f32) = (4000.0, 16000.0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_one_khz_tone() {
        let rate = 44100;
        let s: Vec<f32> = (0..1024).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin() * 0.5).collect();
        let bands = spectrum(&s, rate);
        let edges = band_edges(rate);
        let peak = bands.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
        assert!(edges[peak] <= 1100.0 && edges[peak + 1] >= 900.0, "peak band {peak} covers {}..{}", edges[peak], edges[peak + 1]);
        assert!(bands[peak] > 0.3);
    }

    #[test]
    fn silence_is_flat() {
        let bands = spectrum(&vec![0.0; 1024], 44100);
        assert!(bands.iter().all(|b| *b < 0.001));
    }

    fn tone(freq: f32) -> Vec<f32> {
        (0..1024).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / 44100.0).sin() * 0.5).collect()
    }

    #[test]
    fn dance_parts_hear_their_own_range() {
        let ranges = [DANCE_BASS, DANCE_VOCALS, DANCE_TREBLE];
        for (tone_hz, which) in [(80.0, 0), (1000.0, 1), (8000.0, 2)] {
            let bands = spectrum(&tone(tone_hz), 44100);
            let e: Vec<f32> = ranges.iter().map(|r| band_energy(&bands, 44100, r.0, r.1)).collect();
            for other in 0..3 {
                if other != which {
                    assert!(e[which] > e[other] * 2.0, "{tone_hz} Hz: {e:?}");
                }
            }
        }
    }
}
