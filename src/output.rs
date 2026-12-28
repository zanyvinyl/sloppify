//! Where the sound goes. The songs play into a mixer that belongs to the app, and a thread connects it to a sound
//! device. When that device goes away, or another one is chosen here or in the system, the mixer is connected to the
//! next one and the song goes on where it was.
use crate::pulse;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::cpal::{default_host, Device};
use rodio::dynamic_mixer::{self, DynamicMixer, DynamicMixerController};
use rodio::source::Zero;
use rodio::{OutputStream, Source};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// how often the device is checked
const LOOK: Duration = Duration::from_millis(1000);
/// a device that has not asked for sound for this long is gone
const DEAD: Duration = Duration::from_millis(1800);
/// how often the system is asked whether the chosen device is back
const ASK: Duration = Duration::from_secs(4);
/// samples that are taken from the mixer at once (about 3 ms)
const CHUNK: usize = 256;

pub struct Output {
    pub mixer: Arc<DynamicMixerController<f32>>,
    wanted: Sender<String>,
    on: Arc<AtomicBool>,
}

/// The one mixer, as every device in turn plays it.
struct Tap {
    from: Arc<Mutex<DynamicMixer<f32>>>,
    /// counts up while the device takes sound
    pulse: Arc<AtomicU64>,
    /// a device that was replaced must not take any more
    live: Arc<AtomicBool>,
    rate: u32,
    chunk: [f32; CHUNK],
    at: usize,
}

impl Iterator for Tap {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at == CHUNK {
            if !self.live.load(Relaxed) {
                return None;
            }
            // (nobody else holds this for longer than a chunk takes)
            let mut mixer = self.from.lock().unwrap_or_else(|e| e.into_inner());
            self.chunk.iter_mut().for_each(|s| *s = mixer.next().unwrap_or(0.0));
            self.at = 0;
            self.pulse.fetch_add(1, Relaxed);
        }
        self.at += 1;
        Some(self.chunk[self.at - 1])
    }
}

impl Source for Tap {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn default_name() -> Option<String> {
    default_host().default_output_device()?.name().ok()
}

/// on Linux the sound server has the real list, see `pulse`
const LINUX: bool = cfg!(target_os = "linux");

/// All devices: the name to choose one by, and the name to show. This can take a moment, so not on the thread that draws.
pub fn devices() -> Vec<(String, String)> {
    if LINUX {
        if let Some(sinks) = pulse::sinks() {
            return tell_apart(sinks);
        }
    }
    let names = names();
    if LINUX {
        let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
        let known: Vec<_> = names.iter().filter_map(|n| Some((n.clone(), pulse::alsa_label(n, &cards)?))).collect();
        if !known.is_empty() {
            return tell_apart(known);
        }
    }
    names.into_iter().map(|n| (n.clone(), n)).collect()
}

/// two of the same kind get a number
fn tell_apart(mut list: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut seen: std::collections::HashMap<String, u32> = Default::default();
    for (_, label) in list.iter_mut() {
        let n = seen.entry(label.clone()).or_default();
        *n += 1;
        if *n > 1 {
            *label = format!("{label} ({n})");
        }
    }
    list
}

/// whether a device can be used right now
fn is_there(name: &str) -> bool {
    match if LINUX { pulse::sinks() } else { None } {
        Some(sinks) => sinks.iter().any(|(id, _)| id == name),
        None => named(name).is_some(),
    }
}

fn names() -> Vec<String> {
    let mut out: Vec<String> = default_host().output_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(n.clone()));
    out
}

fn named(name: &str) -> Option<Device> {
    default_host().output_devices().ok()?.find(|d| d.name().is_ok_and(|n| n == name))
}

/// The device in use.
struct Open {
    _stream: OutputStream,
    live: Arc<AtomicBool>,
    name: String,
    /// it is the one that was asked for (or the system's, when none was)
    right: bool,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.live.store(false, Relaxed);
    }
}

struct Link {
    from: Arc<Mutex<DynamicMixer<f32>>>,
    pulse: Arc<AtomicU64>,
    rate: u32,
    /// the sound server was told to use another device than the system's (it remembers that)
    moved: Cell<bool>,
}

impl Link {
    /// Connects the wanted device ("" = the system's), or any other when that is not there.
    fn open(&self, wanted: &str) -> Option<Open> {
        let start = |d: &Device, right: bool| {
            let (stream, handle) = OutputStream::try_from_device(d).ok()?;
            let live = Arc::new(AtomicBool::new(true));
            let tap = Tap { from: self.from.clone(), pulse: self.pulse.clone(), live: live.clone(), rate: self.rate, chunk: [0.0; CHUNK], at: CHUNK };
            handle.play_raw(tap).ok()?;
            Some(Open { _stream: stream, live, name: d.name().unwrap_or_default(), right })
        };
        if LINUX && (self.moved.get() || !wanted.is_empty()) {
            if let Some(sinks) = pulse::sinks() {
                let right = wanted.is_empty() || sinks.iter().any(|(id, _)| id == wanted);
                let open = default_host().default_output_device().and_then(|d| start(&d, right));
                if open.is_some() {
                    let to = if right { wanted } else { "" };
                    if pulse::send_to(to) {
                        self.moved.set(!to.is_empty());
                    }
                    return open;
                }
            }
        }
        let chosen = if wanted.is_empty() { None } else { named(wanted).and_then(|d| start(&d, true)) };
        chosen
            .or_else(|| start(&default_host().default_output_device()?, wanted.is_empty()))
            .or_else(|| default_host().output_devices().ok()?.find_map(|d| start(&d, false)))
    }

    fn run(self, mut wanted: String, orders: Receiver<String>, on: Arc<AtomicBool>, ready: Sender<()>) {
        let mut open = self.open(&wanted);
        on.store(open.is_some(), Relaxed);
        let _ = ready.send(());
        let (mut beat, mut heard) = (self.pulse.load(Relaxed), Instant::now());
        // a device that will not work is tried less and less often
        let (mut pause, mut tried) = (LOOK, Instant::now());
        let mut asked = Instant::now();
        loop {
            let mut again = false;
            match orders.recv_timeout(LOOK) {
                Ok(w) => {
                    // (only the last one counts when several were clicked)
                    let w = orders.try_iter().last().unwrap_or(w);
                    again = w != wanted || open.is_none();
                    wanted = w;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = self.pulse.load(Relaxed);
            if now != beat {
                (beat, heard, pause) = (now, Instant::now(), LOOK);
            }
            if !again && tried.elapsed() >= pause {
                let dead = heard.elapsed() >= DEAD;
                again = match &open {
                    None => true,
                    Some(_) if dead => true,
                    // the system uses another one now
                    Some(o) if wanted.is_empty() => default_name().is_some_and(|n| n != o.name),
                    // the chosen one was plugged in again
                    Some(o) if !o.right && asked.elapsed() >= ASK => {
                        asked = Instant::now();
                        is_there(&wanted)
                    }
                    Some(_) => false,
                };
                if again && (dead || open.is_none()) {
                    pause = (pause * 2).min(Duration::from_secs(15));
                }
            }
            if again {
                // the old one goes first: some systems let only one program or stream in
                drop(open.take());
                open = self.open(&wanted);
                (tried, heard) = (Instant::now(), Instant::now());
                on.store(open.is_some(), Relaxed);
            }
        }
    }
}

impl Output {
    /// `wanted`: the name of a device, or "" for the one the system uses. Without any device it waits for one.
    pub fn new(wanted: &str) -> Self {
        let (orders, inbox) = mpsc::channel();
        let (ready, is_ready) = mpsc::channel();
        let (mixer_out, mixer_in) = mpsc::channel();
        let on = Arc::new(AtomicBool::new(false));
        let (wanted, on2) = (wanted.to_string(), on.clone());
        // everything that has to do with devices happens on this thread: some systems insist on it
        std::thread::spawn(move || {
            let rate = default_host().default_output_device().and_then(|d| d.default_output_config().ok()).map_or(44100, |c| c.sample_rate().0);
            let (ctrl, mixer) = dynamic_mixer::mixer::<f32>(2, rate);
            // (a mixer with nothing in it ends)
            ctrl.add(Zero::<f32>::new(2, rate));
            let _ = mixer_out.send(ctrl);
            Link { from: Arc::new(Mutex::new(mixer)), pulse: Arc::default(), rate, moved: Cell::new(false) }.run(wanted, inbox, on2, ready);
        });
        let mixer = mixer_in.recv().unwrap_or_else(|_| dynamic_mixer::mixer(2, 44100).0);
        // a device that takes very long to open must not keep the window from appearing
        let _ = is_ready.recv_timeout(Duration::from_secs(4));
        Self { mixer, wanted: orders, on }
    }

    pub fn choose(&self, name: &str) {
        let _ = self.wanted.send(name.to_string());
    }

    /// whether there is a device to play on
    pub fn is_on(&self) -> bool {
        self.on.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_device_goes_on_where_the_last_one_stopped() {
        let (ctrl, mixer) = dynamic_mixer::mixer::<f32>(2, 1000);
        // every sample has its number as its value
        let count = rodio::buffer::SamplesBuffer::new(2, 1000, (0..CHUNK * 8).map(|i| i as f32).collect::<Vec<_>>());
        ctrl.add(count);
        let (from, pulse) = (Arc::new(Mutex::new(mixer)), Arc::new(AtomicU64::new(0)));
        let tap = || {
            let live = Arc::new(AtomicBool::new(true));
            (Tap { from: from.clone(), pulse: pulse.clone(), live: live.clone(), rate: 1000, chunk: [0.0; CHUNK], at: CHUNK }, live)
        };
        let (mut a, live) = tap();
        let first: Vec<f32> = a.by_ref().take(CHUNK * 2).collect();
        live.store(false, Relaxed);
        assert_eq!(a.next(), None, "a replaced device takes nothing more");
        let (b, _live) = tap();
        let second: Vec<f32> = b.take(CHUNK * 2).collect();
        let heard: Vec<f32> = first.into_iter().chain(second).collect();
        assert_eq!(heard, (0..CHUNK * 4).map(|i| i as f32).collect::<Vec<_>>());
        assert_eq!(pulse.load(Relaxed), 4);
    }

    /// plays silence on every device of this computer: `cargo test real_devices -- --ignored`
    #[test]
    #[ignore]
    fn real_devices_can_be_switched() {
        struct Count(Arc<AtomicU64>);
        impl Iterator for Count {
            type Item = f32;
            fn next(&mut self) -> Option<f32> {
                self.0.fetch_add(1, Relaxed);
                Some(0.0)
            }
        }
        impl Source for Count {
            fn current_frame_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> u16 {
                2
            }
            fn sample_rate(&self) -> u32 {
                44100
            }
            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }
        let out = Output::new("");
        assert!(out.is_on(), "this computer has no sound device");
        let n = Arc::new(AtomicU64::new(0));
        out.mixer.add(Count(n.clone()));
        for d in devices().into_iter().map(|(id, _)| id).chain(["gone".to_string(), String::new()]) {
            out.choose(&d);
            std::thread::sleep(Duration::from_millis(1500));
            let before = n.load(Relaxed);
            std::thread::sleep(Duration::from_millis(500));
            let per_second = (n.load(Relaxed) - before) * 2;
            println!("{d:?}: {per_second} samples a second, on: {}", out.is_on());
            assert!((60_000..120_000).contains(&per_second), "{d}: {per_second}");
            if LINUX && pulse::sinks().is_some_and(|s| s.iter().any(|(id, _)| *id == d)) {
                assert_eq!(pulse::playing_on().as_deref(), Some(d.as_str()));
            }
        }
    }

    #[test]
    fn starts_with_or_without_a_device() {
        // (the computers that run the tests on github have none)
        let o = Output::new("a device that is not there");
        o.choose("");
        let _ = o.is_on();
        assert!(devices().iter().all(|(id, label)| !id.is_empty() && !label.is_empty()));
    }

    #[test]
    fn equal_devices_can_be_told_apart() {
        let list = ["a", "b", "c"].map(|id| (id.to_string(), if id == "b" { "TV" } else { "USB Audio" }.to_string())).to_vec();
        assert_eq!(tell_apart(list).into_iter().map(|(_, l)| l).collect::<Vec<_>>(), ["USB Audio", "TV", "USB Audio (2)"]);
    }
}
