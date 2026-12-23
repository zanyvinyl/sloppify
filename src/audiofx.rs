//! Editing audio: trim, fades, volume, speed and pitch, and saving as WAV or MP3.
use rodio::{Decoder, Source};
use std::io::BufReader;

#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub rate: u32,
    pub ch: usize,
    /// interleaved samples, -1..1
    pub data: Vec<f32>,
}

impl Clip {
    pub fn frames(&self) -> usize {
        if self.ch == 0 { 0 } else { self.data.len() / self.ch }
    }
    pub fn seconds(&self) -> f32 {
        if self.rate == 0 { 0.0 } else { self.frames() as f32 / self.rate as f32 }
    }
}

pub fn decode(path: &str) -> Result<Clip, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let dec = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let (rate, ch) = (dec.sample_rate(), dec.channels() as usize);
    let data: Vec<f32> = dec.map(|s| s as f32 / 32768.0).collect();
    if data.is_empty() {
        return Err("no audio found in that file".into());
    }
    Ok(Clip { rate, ch: ch.max(1), data })
}

#[derive(Clone, Debug)]
pub struct Edit {
    /// seconds; `end <= 0` means "to the end"
    pub start: f32,
    pub end: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub gain_db: f32,
    pub normalize: bool,
    pub reverse: bool,
    pub mono: bool,
    /// 1.0 = original speed
    pub speed: f32,
    /// with this on, changing the speed does not change the pitch
    pub keep_pitch: bool,
    pub semitones: f32,
}

impl Default for Edit {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            gain_db: 0.0,
            normalize: false,
            reverse: false,
            mono: false,
            speed: 1.0,
            keep_pitch: false,
            semitones: 0.0,
        }
    }
}

/// Changes speed and pitch by playing the samples faster or slower (like tape): `ratio` > 1 is faster and higher.
fn resample(c: &Clip, ratio: f64) -> Clip {
    let frames = c.frames();
    let out_frames = (frames as f64 / ratio).floor() as usize;
    let mut data = vec![0.0f32; out_frames * c.ch];
    let at = |i: isize, ch: usize| -> f32 {
        let i = i.clamp(0, frames as isize - 1) as usize;
        c.data[i * c.ch + ch]
    };
    for o in 0..out_frames {
        let pos = o as f64 * ratio;
        let i = pos.floor() as isize;
        let t = (pos - i as f64) as f32;
        for ch in 0..c.ch {
            // Catmull-Rom: smooth, and keeps the high end better than straight lines
            let (p0, p1, p2, p3) = (at(i - 1, ch), at(i, ch), at(i + 1, ch), at(i + 2, ch));
            data[o * c.ch + ch] = p1
                + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)));
        }
    }
    Clip { rate: c.rate, ch: c.ch, data }
}

/// Changes the tempo without changing the pitch (WSOLA): `tempo` > 1 is faster.
pub fn time_stretch(c: &Clip, tempo: f64) -> Clip {
    let frames = c.frames();
    let n = ((c.rate as f64 * 0.046) as usize).next_power_of_two().clamp(512, 4096); // window
    if frames < n * 4 || (tempo - 1.0).abs() < 1e-3 {
        return c.clone();
    }
    let hs = n / 2; // synthesis hop
    let ha = hs as f64 * tempo; // analysis hop
    let tol = n / 4;
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
    // one mono copy is used to find where to cut, so all channels stay in step
    let mono: Vec<f32> = (0..frames).map(|f| (0..c.ch).map(|ch| c.data[f * c.ch + ch]).sum::<f32>() / c.ch as f32).collect();
    let out_frames = (frames as f64 / tempo) as usize + n;
    let mut out = vec![0.0f32; out_frames * c.ch];
    let add = |out: &mut Vec<f32>, src_pos: usize, dst_pos: usize| {
        for i in 0..n {
            if dst_pos + i >= out_frames || src_pos + i >= frames {
                break;
            }
            for ch in 0..c.ch {
                out[(dst_pos + i) * c.ch + ch] += c.data[(src_pos + i) * c.ch + ch] * win[i];
            }
        }
    };
    add(&mut out, 0, 0);
    let mut prev = 0usize;
    let mut k = 1usize;
    let step = 4usize; // compare every 4th sample: much faster, plenty accurate
    loop {
        let target = (k as f64 * ha) as isize;
        if target as usize + n + tol >= frames || k * hs + n >= out_frames {
            break;
        }
        let natural = prev + hs; // where the previous piece would have continued
        let lo = (target - tol as isize).max(0) as usize;
        let hi = ((target + tol as isize) as usize).min(frames - n - 1);
        let mut best = lo.min(hi);
        let mut best_score = f32::MIN;
        if natural + hs < frames && lo <= hi {
            let mut cand = lo;
            while cand <= hi {
                let mut s = 0.0f32;
                let mut i = 0;
                while i < hs {
                    s += mono[natural + i] * mono[cand + i];
                    i += step;
                }
                if s > best_score {
                    best_score = s;
                    best = cand;
                }
                cand += 2;
            }
        }
        add(&mut out, best, k * hs);
        prev = best;
        k += 1;
    }
    out.truncate(((k * hs + n) * c.ch).min(out.len()));
    Clip { rate: c.rate, ch: c.ch, data: out }
}

pub fn render(src: &Clip, e: &Edit) -> Clip {
    let rate = src.rate as f32;
    let a = ((e.start.max(0.0) * rate) as usize).min(src.frames());
    let b = if e.end > 0.0 { ((e.end * rate) as usize).clamp(a, src.frames()) } else { src.frames() };
    let mut c = Clip { rate: src.rate, ch: src.ch, data: src.data[a * src.ch..b * src.ch].to_vec() };
    if c.frames() == 0 {
        return c;
    }
    if e.mono && c.ch > 1 {
        let data: Vec<f32> = (0..c.frames()).map(|f| (0..c.ch).map(|ch| c.data[f * c.ch + ch]).sum::<f32>() / c.ch as f32).collect();
        c = Clip { rate: c.rate, ch: 1, data };
    }
    // speed and pitch: resample by the pitch ratio, then fix the tempo with a time stretch
    let speed = e.speed.clamp(0.25, 4.0) as f64;
    let pitch = 2f64.powf(e.semitones as f64 / 12.0) * if e.keep_pitch { 1.0 } else { speed };
    if (pitch - 1.0).abs() > 1e-4 {
        c = resample(&c, pitch);
    }
    let fix = speed / pitch;
    if (fix - 1.0).abs() > 1e-3 {
        c = time_stretch(&c, fix);
    }
    if e.reverse {
        let ch = c.ch;
        let frames = c.frames();
        let mut data = Vec::with_capacity(c.data.len());
        for f in (0..frames).rev() {
            data.extend_from_slice(&c.data[f * ch..(f + 1) * ch]);
        }
        c.data = data;
    }
    let mut gain = 10f32.powf(e.gain_db / 20.0);
    if e.normalize {
        let peak = c.data.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        gain *= 0.891 / peak; // -1 dBFS
    }
    for v in c.data.iter_mut() {
        *v *= gain;
    }
    let frames = c.frames();
    let fi = ((e.fade_in.max(0.0) * rate) as usize).min(frames);
    let fo = ((e.fade_out.max(0.0) * rate) as usize).min(frames);
    for f in 0..frames {
        let mut m = 1.0f32;
        if f < fi {
            m *= f as f32 / fi as f32;
        }
        if f + fo > frames {
            m *= (frames - f) as f32 / fo as f32;
        }
        if m < 1.0 {
            for ch in 0..c.ch {
                c.data[f * c.ch + ch] *= m;
            }
        }
    }
    c
}

/// min / max of the audio for each of `columns` slices, for drawing a waveform.
#[cfg(test)]
pub fn waveform(c: &Clip, columns: usize) -> Vec<(f32, f32)> {
    waveform_range(c, 0, c.frames(), columns)
}

/// Lowest and highest sample in each of `columns` slices of the frames from `from` to `to`.
pub fn waveform_range(c: &Clip, from: usize, to: usize, columns: usize) -> Vec<(f32, f32)> {
    let to = to.min(c.frames());
    let frames = to.saturating_sub(from);
    if frames == 0 || columns == 0 {
        return vec![];
    }
    (0..columns)
        .map(|i| {
            let a = from + i * frames / columns;
            let b = (from + (i + 1) * frames / columns).max(a + 1).min(to);
            let mut lo = 0.0f32;
            let mut hi = 0.0f32;
            // look at a few samples per slice, that is enough for a picture
            let stride = ((b - a) / 64).max(1);
            let mut f = a;
            while f < b {
                let v = (0..c.ch).map(|ch| c.data[f * c.ch + ch]).sum::<f32>() / c.ch as f32;
                lo = lo.min(v);
                hi = hi.max(v);
                f += stride;
            }
            (lo, hi)
        })
        .collect()
}

pub fn write_wav(path: &str, c: &Clip) -> Result<(), String> {
    use std::io::Write;
    let pcm: Vec<i16> = c.data.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let data_len = (pcm.len() * 2) as u32;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    let ch = c.ch as u16;
    let hdr = |f: &mut dyn Write| -> std::io::Result<()> {
        f.write_all(b"RIFF")?;
        f.write_all(&(36 + data_len).to_le_bytes())?;
        f.write_all(b"WAVEfmt ")?;
        f.write_all(&16u32.to_le_bytes())?;
        f.write_all(&1u16.to_le_bytes())?;
        f.write_all(&ch.to_le_bytes())?;
        f.write_all(&c.rate.to_le_bytes())?;
        f.write_all(&(c.rate * ch as u32 * 2).to_le_bytes())?;
        f.write_all(&(ch * 2).to_le_bytes())?;
        f.write_all(&16u16.to_le_bytes())?;
        f.write_all(b"data")?;
        f.write_all(&data_len.to_le_bytes())
    };
    hdr(&mut f).map_err(|e| e.to_string())?;
    for s in pcm {
        f.write_all(&s.to_le_bytes()).map_err(|e| e.to_string())?;
    }
    f.flush().map_err(|e| e.to_string())
}

const MP3_RATES: [u32; 9] = [8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];

pub fn encode_mp3(path: &str, c: &Clip, kbps: u32) -> Result<(), String> {
    use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, InterleavedPcm, MonoPcm};
    // LAME only knows a few sample rates
    let c = if MP3_RATES.contains(&c.rate) {
        c.clone()
    } else {
        let mut r = resample(c, c.rate as f64 / 44100.0);
        r.rate = 44100;
        r
    };
    let ch = c.ch.min(2);
    let pcm: Vec<i16> = if c.ch > 2 {
        (0..c.frames()).flat_map(|f| [c.data[f * c.ch], c.data[f * c.ch + 1]]).map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    } else {
        c.data.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    };
    let mut b = Builder::new().ok_or("could not start the mp3 encoder")?;
    b.set_num_channels(ch as u8).map_err(|e| format!("{e:?}"))?;
    b.set_sample_rate(c.rate).map_err(|e| format!("{e:?}"))?;
    let rate = match kbps {
        0..=112 => Bitrate::Kbps96,
        113..=144 => Bitrate::Kbps128,
        145..=176 => Bitrate::Kbps160,
        177..=224 => Bitrate::Kbps192,
        225..=288 => Bitrate::Kbps256,
        _ => Bitrate::Kbps320,
    };
    b.set_brate(rate).map_err(|e| format!("{e:?}"))?;
    b.set_quality(mp3lame_encoder::Quality::Good).map_err(|e| format!("{e:?}"))?;
    let mut enc = b.build().map_err(|e| format!("{e:?}"))?;
    let mut out: Vec<u8> = Vec::new();
    // encode in pieces so the buffer stays small
    for chunk in pcm.chunks(ch * 16384) {
        out.reserve(mp3lame_encoder::max_required_buffer_size(chunk.len() / ch));
        let n = if ch == 1 {
            enc.encode(MonoPcm(chunk), out.spare_capacity_mut())
        } else {
            enc.encode(InterleavedPcm(chunk), out.spare_capacity_mut())
        }
        .map_err(|e| format!("{e:?}"))?;
        unsafe { out.set_len(out.len() + n) };
    }
    out.reserve(7200);
    let n = enc.flush::<FlushNoGap>(out.spare_capacity_mut()).map_err(|e| format!("{e:?}"))?;
    unsafe { out.set_len(out.len() + n) };
    std::fs::write(path, out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, secs: f32, rate: u32) -> Clip {
        let n = (secs * rate as f32) as usize;
        Clip { rate, ch: 1, data: (0..n).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.6).collect() }
    }

    /// Frequency from upward zero crossings in the middle of the clip.
    fn freq_of(c: &Clip) -> f32 {
        let a = c.frames() / 4;
        let b = c.frames() * 3 / 4;
        let mut crossings = 0;
        for i in a + 1..b {
            if c.data[i - 1] < 0.0 && c.data[i] >= 0.0 {
                crossings += 1;
            }
        }
        crossings as f32 / ((b - a) as f32 / c.rate as f32)
    }

    #[test]
    fn faster_tempo_keeps_the_pitch() {
        let c = sine(440.0, 3.0, 22050);
        let out = render(&c, &Edit { speed: 1.5, keep_pitch: true, ..Default::default() });
        assert!((out.seconds() - 2.0).abs() < 0.12, "length {}", out.seconds());
        assert!((freq_of(&out) - 440.0).abs() < 12.0, "pitch {}", freq_of(&out));
    }

    #[test]
    fn tape_speed_changes_both() {
        let c = sine(440.0, 2.0, 22050);
        let out = render(&c, &Edit { speed: 2.0, keep_pitch: false, ..Default::default() });
        assert!((out.seconds() - 1.0).abs() < 0.02);
        assert!((freq_of(&out) - 880.0).abs() < 10.0, "{}", freq_of(&out));
    }

    #[test]
    fn pitch_up_an_octave_keeps_the_length() {
        let c = sine(440.0, 3.0, 22050);
        let out = render(&c, &Edit { semitones: 12.0, keep_pitch: true, ..Default::default() });
        assert!((out.seconds() - 3.0).abs() < 0.12, "length {}", out.seconds());
        assert!((freq_of(&out) - 880.0).abs() < 20.0, "pitch {}", freq_of(&out));
    }

    #[test]
    fn trim_fade_gain_reverse() {
        let c = Clip { rate: 1000, ch: 1, data: (0..2000).map(|i| i as f32 / 2000.0).collect() };
        let t = render(&c, &Edit { start: 0.5, end: 1.5, ..Default::default() });
        assert_eq!(t.frames(), 1000);
        assert!((t.data[0] - 0.25).abs() < 1e-3);
        let flat = Clip { rate: 1000, ch: 1, data: vec![0.5; 1000] };
        let f = render(&flat, &Edit { fade_in: 0.2, fade_out: 0.2, ..Default::default() });
        assert!(f.data[0] < 0.01 && f.data[999] < 0.01 && (f.data[500] - 0.5).abs() < 1e-6);
        let g = render(&flat, &Edit { gain_db: -6.0, ..Default::default() });
        assert!((g.data[10] - 0.25).abs() < 0.01);
        let n = render(&flat, &Edit { normalize: true, ..Default::default() });
        assert!((n.data[10] - 0.891).abs() < 0.01);
        let r = render(&c, &Edit { reverse: true, ..Default::default() });
        assert!((r.data[0] - c.data[1999]).abs() < 1e-6);
    }

    #[test]
    fn wav_and_mp3_can_be_read_back() {
        let dir = std::env::temp_dir().join("sloppify_audiofx_test");
        let _ = std::fs::create_dir_all(&dir);
        let c = Clip { rate: 44100, ch: 2, data: sine(440.0, 1.5, 44100).data.iter().flat_map(|v| [*v, *v]).collect() };
        let wav = dir.join("t.wav");
        write_wav(wav.to_str().unwrap(), &c).unwrap();
        let back = decode(wav.to_str().unwrap()).unwrap();
        assert_eq!((back.rate, back.ch), (44100, 2));
        assert!((back.seconds() - 1.5).abs() < 0.01);
        let mp3 = dir.join("t.mp3");
        encode_mp3(mp3.to_str().unwrap(), &c, 192).unwrap();
        let m = decode(mp3.to_str().unwrap()).unwrap();
        assert!((m.seconds() - 1.5).abs() < 0.1, "mp3 length {}", m.seconds());
        let peak = m.data.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(peak > 0.3, "mp3 has sound: {peak}");
    }

    #[test]
    fn waveform_columns() {
        let c = sine(100.0, 1.0, 8000);
        let w = waveform(&c, 50);
        assert_eq!(w.len(), 50);
        assert!(w.iter().all(|(lo, hi)| *lo <= 0.0 && *hi >= 0.0));
    }
}
