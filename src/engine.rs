use rodio::source::Zero;
use crate::eq::{Filter, BANDS};
use rodio::{dynamic_mixer, Decoder, OutputStream, OutputStreamHandle, Source};
use std::fs::File;
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

pub struct Analyzer {
    alpha: f32,
    lp: f32,
    low: f32,
    full: f32,
    n: u32,
    block: u32,
    avg: f32,
    since: u32,
}

impl Analyzer {
    pub fn new(rate: u32) -> Self {
        Self {
            alpha: 1.0 - (-2.0 * std::f32::consts::PI * 140.0 / rate as f32).exp(),
            lp: 0.0,
            low: 0.0,
            full: 0.0,
            n: 0,
            block: (rate / 100).max(1),
            avg: 0.0,
            since: 100,
        }
    }

    pub fn push(&mut self, x: f32) -> Option<(f32, bool)> {
        self.lp += self.alpha * (x - self.lp);
        self.low += self.lp * self.lp;
        self.full += x * x;
        self.n += 1;
        if self.n < self.block {
            return None;
        }
        let e = self.low / self.n as f32;
        let rms = (self.full / self.n as f32).sqrt();
        self.low = 0.0;
        self.full = 0.0;
        self.n = 0;
        let beat = e > self.avg * 1.5 && e > 2e-5 && self.since >= 22;
        self.avg = self.avg * 0.98 + e * 0.02;
        if beat {
            self.since = 0;
        } else {
            self.since = self.since.saturating_add(1);
        }
        Some((rms, beat))
    }
}

const RING: usize = 4096;

struct Global {
    ring: Vec<AtomicU32>,
    ring_pos: AtomicU64,
    rate: AtomicU32,
    level: AtomicU32,
    beats: AtomicU32,
    volume: AtomicU32,
    /// equalizer gains in dB (all zero when it is off)
    eq: [AtomicU32; BANDS],
    pause_target: AtomicU32,
    pause_ms: AtomicU32,
    /// skip the silence at the joins between songs (gapless playback and groups)
    trim: AtomicBool,
}

/// samples this quiet (of 32767, about -60 dB) count as no sound: encoders leave a faint tail and
/// lead-in around a song, which is heard as a tiny break between two songs that belong together
const SILENT: u16 = 33;

/// The loudness over the length of a song, as `buckets` values from 0 to 1, for the waveform bar.
pub fn waveform(path: &str, buckets: usize) -> Vec<f32> {
    let Ok(dec) = open_at(path, 0) else { return Vec::new() };
    // first in small pieces of equal length, since the length of the song is not known yet
    let piece = (dec.sample_rate() as usize * dec.channels().max(1) as usize / 40).max(1);
    let (mut pieces, mut sum, mut n) = (Vec::new(), 0.0f64, 0usize);
    for s in dec {
        sum += (s as f64 / 32768.0).powi(2);
        n += 1;
        if n == piece {
            pieces.push((sum / n as f64).sqrt() as f32);
            (sum, n) = (0.0, 0);
        }
    }
    if pieces.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<f32> = (0..buckets)
        .map(|i| {
            let a = i * pieces.len() / buckets;
            let b = ((i + 1) * pieces.len() / buckets).max(a + 1).min(pieces.len());
            pieces[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect();
    let top = out.iter().fold(0.0f32, |m, v| m.max(*v)).max(1e-4);
    out.iter_mut().for_each(|v| *v /= top);
    out
}

/// The frame after the last one with any sound in it.
fn sound_end(path: &str) -> Option<u64> {
    let dec = open_at(path, 0).ok()?;
    let ch = dec.channels().max(1) as u64;
    let mut last = None;
    for (i, s) in dec.enumerate() {
        if s.unsigned_abs() > SILENT {
            last = Some(i as u64);
        }
    }
    last.map(|i| i / ch + 1)
}

struct Shared {
    target: AtomicU32,
    ramp_ms: AtomicU32,
    go: AtomicBool,
    kill: AtomicBool,
    kill_at_zero: AtomicBool,
    finished: AtomicBool,
    started: AtomicBool,
    frames: AtomicU64,
    rate: AtomicU32,
    seek_ms: AtomicI64,
    /// where the sound of this song ends, once it has been looked for
    end_frame: AtomicU64,
    measured: AtomicBool,
    /// result of a background seek: (seek generation, decoder already at the new position)
    swap: Mutex<Option<(u64, Option<Decoder<BufReader<File>>>)>>,
}

/// Some formats (flac without a seek table, for one) cannot be seeked by the
/// decoder. Reopen the file and decode up to the wanted position instead.
pub fn open_at(path: &str, ms: u64) -> Result<Decoder<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut dec = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let samples = (ms as f64 / 1000.0 * dec.sample_rate() as f64) as u64 * dec.channels().max(1) as u64;
    if samples > 0 {
        dec.nth(samples as usize - 1);
    }
    Ok(dec)
}

impl Shared {
    fn new(rate: u32) -> Self {
        Self {
            target: AtomicU32::new(1.0f32.to_bits()),
            ramp_ms: AtomicU32::new(0),
            go: AtomicBool::new(false),
            kill: AtomicBool::new(false),
            kill_at_zero: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            started: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            rate: AtomicU32::new(rate),
            seek_ms: AtomicI64::new(-1),
            end_frame: AtomicU64::new(u64::MAX),
            measured: AtomicBool::new(false),
            swap: Mutex::new(None),
        }
    }
}

struct Voice {
    path: String,
    /// a slow seek is running in the background; stay quiet until it lands
    seeking: bool,
    seek_gen: u64,
    inner: Decoder<BufReader<File>>,
    ch: u16,
    rate: u32,
    sh: Arc<Shared>,
    g: Arc<Global>,
    wait_for: Option<Arc<Shared>>,
    gain: f32,
    pg: f32,
    vol: f32,
    idx: u16,
    started: bool,
    silent: bool,
    an: Analyzer,
    frame_sum: f32,
    eq: Filter,
    /// frames until the equalizer settings are looked at again
    eq_wait: u32,
    /// samples already read from the file but not played yet (backwards)
    head: Vec<i16>,
}

fn ramp_toward(cur: f32, target: f32, ms: f32, rate: u32) -> f32 {
    if cur == target {
        return cur;
    }
    let step = if ms <= 1.0 { 1.0 } else { 1000.0 / (ms * rate as f32) };
    if cur < target {
        (cur + step).min(target)
    } else {
        (cur - step).max(target)
    }
}

/// Reads past the silent start of a file (30 seconds at most). Returns the first frame with sound,
/// backwards so it can be popped, and how many frames were skipped.
fn skip_silence(inner: &mut impl Iterator<Item = i16>, ch: u16, rate: u32) -> (Vec<i16>, u64) {
    for skipped in 0..rate as u64 * 30 {
        let frame: Vec<i16> = (0..ch).filter_map(|_| inner.next()).collect();
        if frame.len() < ch as usize || frame.iter().any(|s| s.unsigned_abs() > SILENT) {
            return (frame.into_iter().rev().collect(), skipped);
        }
    }
    (Vec::new(), rate as u64 * 30)
}

impl Iterator for Voice {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.idx == 0 {
            if self.sh.kill.load(Relaxed) {
                self.sh.finished.store(true, Relaxed);
                return None;
            }
            let seek = self.sh.seek_ms.swap(-1, Relaxed);
            if seek >= 0 {
                self.head.clear();
                self.seek_gen += 1;
                self.sh
                    .frames
                    .store(seek as u64 * self.rate as u64 / 1000, Relaxed);
                if self.inner.try_seek(Duration::from_millis(seek as u64)).is_ok() {
                    self.seeking = false;
                } else {
                    self.seeking = true;
                    let (path, sh, gen) = (self.path.clone(), self.sh.clone(), self.seek_gen);
                    std::thread::spawn(move || {
                        let dec = open_at(&path, seek as u64).ok();
                        if let Ok(mut slot) = sh.swap.lock() {
                            *slot = Some((gen, dec));
                        }
                    });
                }
            }
            if self.seeking {
                if let Ok(mut slot) = self.sh.swap.try_lock() {
                    if let Some((gen, dec)) = slot.take() {
                        if gen == self.seek_gen {
                            if let Some(d) = dec {
                                self.inner = d;
                            }
                            self.seeking = false;
                        }
                    }
                }
            }
            if !self.started {
                let go = self.sh.go.load(Relaxed)
                    || self
                        .wait_for
                        .as_ref()
                        .map(|w| w.finished.load(Relaxed))
                        .unwrap_or(false);
                if go {
                    self.started = true;
                    self.sh.started.store(true, Relaxed);
                }
            }
            let target = f32::from_bits(self.sh.target.load(Relaxed));
            self.gain = ramp_toward(self.gain, target, self.sh.ramp_ms.load(Relaxed) as f32, self.rate);
            if self.sh.kill_at_zero.load(Relaxed) && self.gain <= 0.0 && target <= 0.0 {
                self.sh.finished.store(true, Relaxed);
                return None;
            }
            let pt = f32::from_bits(self.g.pause_target.load(Relaxed));
            self.pg = ramp_toward(self.pg, pt, self.g.pause_ms.load(Relaxed) as f32, self.rate);
            self.silent = !self.started || self.seeking || (self.pg <= 0.0 && pt <= 0.0);
            self.vol = f32::from_bits(self.g.volume.load(Relaxed));
            // nothing but silence is left: hand over to the next song now
            if !self.silent && self.g.trim.load(Relaxed) && self.sh.frames.load(Relaxed) >= self.sh.end_frame.load(Relaxed) {
                self.sh.finished.store(true, Relaxed);
                return None;
            }
            if self.eq_wait == 0 {
                self.eq.update(std::array::from_fn(|i| f32::from_bits(self.g.eq[i].load(Relaxed))));
                self.eq_wait = 128;
            }
            self.eq_wait -= 1;
        }
        let out = if self.silent {
            0.0
        } else {
            match self.head.pop().or_else(|| self.inner.next()) {
                Some(s) => {
                    let mut x = s as f32 / 32768.0;
                    if !self.eq.flat() {
                        x = self.eq.run(self.idx as usize, x);
                    }
                    x * self.gain * self.pg * self.vol
                }
                None => {
                    self.sh.finished.store(true, Relaxed);
                    return None;
                }
            }
        };
        if !self.silent {
            self.frame_sum += out / self.vol.max(1e-6);
        }
        self.idx += 1;
        if self.idx >= self.ch {
            self.idx = 0;
            if !self.silent {
                self.sh.frames.fetch_add(1, Relaxed);
                let mono = self.frame_sum / self.ch as f32;
                self.frame_sum = 0.0;
                let pos = self.g.ring_pos.fetch_add(1, Relaxed) as usize % RING;
                self.g.ring[pos].store(mono.to_bits(), Relaxed);
                self.g.rate.store(self.rate, Relaxed);
                if let Some((rms, beat)) = self.an.push(mono) {
                    self.g.level.store(rms.to_bits(), Relaxed);
                    if beat {
                        self.g.beats.fetch_add(1, Relaxed);
                    }
                }
            } else {
                self.frame_sum = 0.0;
                self.g.level.store(0.0f32.to_bits(), Relaxed);
            }
        }
        Some(out)
    }
}

impl Source for Voice {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.ch
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[derive(Clone)]
pub struct Slot {
    sh: Arc<Shared>,
    pub path: String,
    pub duration: f32,
}

pub struct Engine {
    handle: OutputStreamHandle,
    ctrl: Arc<dynamic_mixer::DynamicMixerController<f32>>,
    g: Arc<Global>,
    cur: Option<Slot>,
    next: Option<Slot>,
    pub volume: f32,
    pub exp: f32,
    pub fade_ms: u32,
    pub pause_fade_ms: u32,
}

impl Engine {
    pub fn new(volume: f32, exp: f32) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || match OutputStream::try_default() {
            Ok((stream, handle)) => {
                let _ = tx.send(Some(handle));
                let _keep = stream;
                loop {
                    std::thread::park();
                }
            }
            Err(_) => {
                let _ = tx.send(None);
            }
        });
        let handle = rx.recv().ok()??;
        let rate = rodio::cpal::traits::HostTrait::default_output_device(&rodio::cpal::default_host())
            .and_then(|d| rodio::cpal::traits::DeviceTrait::default_output_config(&d).ok())
            .map(|c| c.sample_rate().0)
            .unwrap_or(44100);
        let (ctrl, mixer) = dynamic_mixer::mixer::<f32>(2, rate);
        ctrl.add(Zero::<f32>::new(2, rate));
        handle.play_raw(mixer).ok()?;
        let g = Arc::new(Global {
            ring: (0..RING).map(|_| AtomicU32::new(0)).collect(),
            ring_pos: AtomicU64::new(0),
            rate: AtomicU32::new(44100),
            level: AtomicU32::new(0),
            beats: AtomicU32::new(0),
            volume: AtomicU32::new(volume.max(0.0).powf(exp).to_bits()),
            pause_target: AtomicU32::new(1.0f32.to_bits()),
            pause_ms: AtomicU32::new(0),
            trim: AtomicBool::new(false),
            eq: std::array::from_fn(|_| AtomicU32::new(0)),
        });
        Some(Self {
            handle,
            ctrl,
            g,
            cur: None,
            next: None,
            volume,
            exp,
            fade_ms: 200,
            pause_fade_ms: 70,
        })
    }

    fn make_voice(&self, path: &str, wait_for: Option<Arc<Shared>>, go: bool) -> Result<Slot, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut inner = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let duration = inner.total_duration().map(|d| d.as_secs_f32()).unwrap_or(0.0);
        let (ch, rate) = (inner.channels().max(1), inner.sample_rate().max(1));
        let sh = Arc::new(Shared::new(rate));
        sh.go.store(go, Relaxed);
        // done while loading, so nothing is left to do at the moment the song has to start
        let mut head = Vec::new();
        if self.g.trim.load(Relaxed) {
            let (first, skipped) = skip_silence(&mut inner, ch, rate);
            head = first;
            sh.frames.store(skipped, Relaxed);
        }
        self.ctrl.add(Voice {
            path: path.to_string(),
            seeking: false,
            seek_gen: 0,
            inner,
            ch,
            rate,
            sh: sh.clone(),
            g: self.g.clone(),
            wait_for,
            gain: 0.0,
            pg: f32::from_bits(self.g.pause_target.load(Relaxed)),
            vol: 1.0,
            idx: 0,
            started: false,
            silent: true,
            an: Analyzer::new(rate),
            frame_sum: 0.0,
            eq: Filter::new(rate, ch),
            eq_wait: 0,
            head,
        });
        Ok(Slot {
            sh,
            path: path.to_string(),
            duration,
        })
    }

    fn fade_out(&self, s: &Slot, ms: u32) {
        s.sh.ramp_ms.store(ms, Relaxed);
        s.sh.target.store(0.0f32.to_bits(), Relaxed);
        s.sh.kill_at_zero.store(true, Relaxed);
        if ms == 0 {
            s.sh.kill.store(true, Relaxed);
        }
    }

    pub fn play_now(&mut self, path: &str) -> Result<(), String> {
        let slot = self.make_voice(path, None, true)?;
        slot.sh.ramp_ms.store(self.fade_ms, Relaxed);
        if let Some(old) = self.cur.take() {
            self.fade_out(&old, self.fade_ms);
        }
        if let Some(n) = self.next.take() {
            n.sh.kill.store(true, Relaxed);
        }
        self.cur = Some(slot);
        Ok(())
    }

    pub fn set_trim(&self, on: bool) {
        self.g.trim.store(on, Relaxed);
    }

    pub fn preload(&mut self, path: &str) {
        // find where the playing song falls silent, in the background, once
        if let Some(cur) = self.cur.as_ref() {
            if self.g.trim.load(Relaxed) && !cur.sh.measured.swap(true, Relaxed) {
                let (sh, file) = (cur.sh.clone(), cur.path.clone());
                std::thread::spawn(move || {
                    if let Some(end) = sound_end(&file) {
                        sh.end_frame.store(end, Relaxed);
                    }
                });
            }
        }
        if self.next.as_ref().map(|n| n.path == path).unwrap_or(false) {
            return;
        }
        let Some(cur) = self.cur.clone() else { return };
        if let Some(n) = self.next.take() {
            n.sh.kill.store(true, Relaxed);
        }
        if let Ok(slot) = self.make_voice(path, Some(cur.sh.clone()), false) {
            slot.sh.ramp_ms.store(0, Relaxed);
            self.next = Some(slot);
        }
    }

    pub fn clear_next(&mut self) {
        if let Some(n) = self.next.take() {
            n.sh.kill.store(true, Relaxed);
        }
    }

    pub fn next_path(&self) -> Option<String> {
        self.next.as_ref().map(|n| n.path.clone())
    }

    pub fn current_path(&self) -> Option<String> {
        self.cur.as_ref().map(|c| c.path.clone())
    }

    pub fn current_finished(&self) -> bool {
        self.cur.as_ref().map(|c| c.sh.finished.load(Relaxed)).unwrap_or(false)
    }

    pub fn next_started(&self) -> bool {
        self.next.as_ref().map(|n| n.sh.started.load(Relaxed)).unwrap_or(false)
    }

    pub fn begin_crossfade(&mut self, ms: u32) {
        if let (Some(cur), Some(next)) = (self.cur.as_ref(), self.next.as_ref()) {
            self.fade_out(cur, ms);
            next.sh.ramp_ms.store(ms, Relaxed);
            next.sh.go.store(true, Relaxed);
        }
    }

    pub fn promote(&mut self) -> bool {
        match self.next.take() {
            Some(n) => {
                self.cur = Some(n);
                true
            }
            None => false,
        }
    }

    pub fn stop(&mut self) {
        if let Some(c) = self.cur.take() {
            self.fade_out(&c, self.fade_ms);
        }
        self.clear_next();
    }

    pub fn has_track(&self) -> bool {
        self.cur.is_some()
    }

    pub fn pause(&mut self) {
        self.g.pause_ms.store(self.pause_fade_ms, Relaxed);
        self.g.pause_target.store(0.0f32.to_bits(), Relaxed);
    }

    pub fn resume(&mut self) {
        self.g.pause_ms.store(self.pause_fade_ms.min(self.fade_ms.max(1)), Relaxed);
        self.g.pause_target.store(1.0f32.to_bits(), Relaxed);
    }

    pub fn position(&self) -> f32 {
        match &self.cur {
            Some(c) => {
                let seek = c.sh.seek_ms.load(Relaxed);
                if seek >= 0 {
                    return seek as f32 / 1000.0;
                }
                c.sh.frames.load(Relaxed) as f32 / c.sh.rate.load(Relaxed).max(1) as f32
            }
            None => 0.0,
        }
    }

    pub fn snapshot(&self, out: &mut [f32]) -> u32 {
        let n = out.len().min(RING);
        let pos = self.g.ring_pos.load(Relaxed) as usize;
        for (i, o) in out.iter_mut().enumerate().take(n) {
            let idx = (pos + RING - n + i) % RING;
            *o = f32::from_bits(self.g.ring[idx].load(Relaxed));
        }
        self.g.rate.load(Relaxed)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.g.level.load(Relaxed))
    }

    pub fn beats(&self) -> u32 {
        self.g.beats.load(Relaxed)
    }

    pub fn duration(&self) -> f32 {
        self.cur.as_ref().map(|c| c.duration).unwrap_or(0.0)
    }

    pub fn seek(&self, secs: f32) {
        if let Some(c) = &self.cur {
            c.sh.seek_ms.store((secs.max(0.0) * 1000.0) as i64, Relaxed);
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        self.g
            .volume
            .store(v.max(0.0).powf(self.exp.max(0.1)).to_bits(), Relaxed);
    }

    pub fn set_exp(&mut self, e: f32) {
        self.exp = e;
        self.set_volume(self.volume);
    }

    pub fn set_eq(&self, on: bool, gains: [f32; BANDS]) {
        for (slot, g) in self.g.eq.iter().zip(gains) {
            let g = if on { g.clamp(-crate::eq::RANGE, crate::eq::RANGE) } else { 0.0 };
            slot.store(g.to_bits(), Relaxed);
        }
    }

    #[allow(dead_code)]
    pub fn handle(&self) -> &OutputStreamHandle {
        &self.handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: u32, secs: f32, beat_every: f32) -> u32 {
        let mut an = Analyzer::new(rate);
        let mut beats = 0;
        let n = (rate as f32 * secs) as usize;
        let mut seed = 12345u32;
        for i in 0..n {
            let t = i as f32 / rate as f32;
            let since = t % beat_every;
            let kick = if beat_every > 0.0 && since < 0.08 {
                (2.0 * std::f32::consts::PI * 60.0 * since).sin() * 0.8 * (1.0 - since / 0.08)
            } else {
                0.0
            };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = ((seed >> 16) as f32 / 32768.0 - 1.0) * 0.01;
            if let Some((_, b)) = an.push(kick + noise) {
                if b {
                    beats += 1;
                }
            }
        }
        beats
    }

    #[test]
    fn detects_a_steady_kick() {
        let beats = run(44100, 10.0, 0.5);
        assert!((17..=21).contains(&beats), "got {beats}");
    }

    #[test]
    fn silence_has_no_beats() {
        assert_eq!(run(44100, 5.0, 0.0), 0);
    }

    #[test]
    fn seeks_in_a_flac_that_the_decoder_cannot_seek() {
        // needs ffmpeg to make a flac without a seek table; skipped without it
        let path = std::env::temp_dir().join("sloppify_seek_test.flac");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg("aevalsrc=sin(2*PI*(200+t*50)*t)|sin(2*PI*(300+t*30)*t):s=44100:d=12")
            .args(["-c:a", "flac"])
            .arg(&path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let p = path.to_str().unwrap();
        // reference: decode everything and note the samples at 5 s
        let reference: Vec<i16> = {
            let f = File::open(p).unwrap();
            Decoder::new(BufReader::new(f)).unwrap().collect()
        };
        let want = 44100 * 2 * 5;
        let mut d = open_at(p, 5000).unwrap();
        let got: Vec<i16> = d.by_ref().take(64).collect();
        assert_eq!(got, reference[want..want + 64].to_vec());
        // seeking to the start works too
        let mut d0 = open_at(p, 0).unwrap();
        assert_eq!(d0.next(), Some(reference[0]));
    }
}
