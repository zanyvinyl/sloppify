//! The "more info" window of a song, and finding a link to share it.
use crate::app::{run, App};
use crate::library::{Song, Track};
use eframe::egui::{self, RichText};
use lofty::prelude::*;
use crate::ytmeta::{key, strip_noise};
use std::time::Duration;

/// The open "more info" window.
pub struct SongInfo {
    track: Song,
    rows: Vec<(&'static str, String)>,
}

/// The open "share" window. `link` stays empty while the search is running.
pub struct Share {
    path: String,
    name: String,
    link: Option<Result<Link, String>>,
    copied: bool,
}

#[derive(Clone)]
struct Link {
    site: &'static str,
    title: String,
    url: String,
}

/// A song can be looked up online when its tags say what it is and who made it.
pub fn shareable(t: &Track) -> bool {
    let artist = t.artist.trim().to_lowercase();
    !t.title.trim().is_empty() && !artist.is_empty() && artist != "unknown artist" && artist != "unknown"
}

fn ago(unix: u64) -> String {
    let s = (crate::app::now_unix() as u64).saturating_sub(unix);
    let (n, unit) = match s {
        0..=59 => return "just now".into(),
        60..=3599 => (s / 60, "minute"),
        3600..=86399 => (s / 3600, "hour"),
        _ => (s / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

fn length(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// What the file itself says: format, quality, size, genre.
fn file_rows(path: &str, rows: &mut Vec<(&'static str, String)>) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    rows.push(("format", ext));
    rows.push(("size", format!("{:.1} MB", meta.len() as f64 / 1_000_000.0)));
    let Ok(file) = lofty::read_from_path(path) else { return };
    let p = file.properties();
    if let Some(b) = p.audio_bitrate() {
        rows.push(("bitrate", format!("{b} kbps")));
    }
    if let Some(r) = p.sample_rate() {
        rows.push(("sample rate", format!("{:.1} kHz", r as f32 / 1000.0)));
    }
    if let Some(c) = p.channels() {
        rows.push(("channels", match c { 1 => "mono".into(), 2 => "stereo".into(), n => n.to_string() }));
    }
    let tag = file.primary_tag().or_else(|| file.first_tag());
    if let Some(g) = tag.and_then(|t| t.genre()) {
        rows.push(("genre", g.to_string()));
    }
}

/// Looks on youtube with yt-dlp. Only a result that is clearly this song counts.
fn on_youtube(artist: &str, title: &str, seconds: u32) -> Option<Link> {
    let out = crate::sys::ytdlp()
        .args(["--flat-playlist", "-J", "--no-warnings", "--socket-timeout", "10", "--"])
        .arg(format!("ytsearch6:{artist} {title}"))
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let (want, by) = (key(&strip_noise(title)), key(artist));
    v["entries"].as_array()?.iter().find_map(|e| {
        let name = e["title"].as_str()?;
        let who = e["channel"].as_str().or_else(|| e["uploader"].as_str()).unwrap_or("");
        let secs = e["duration"].as_f64().unwrap_or(0.0) as u32;
        let named = key(name).contains(&want) && (key(name).contains(&by) || key(who).contains(&by));
        if want.is_empty() || !named || (seconds > 0 && secs > 0 && secs.abs_diff(seconds) > 20) {
            return None;
        }
        let id = e["id"].as_str()?;
        Some(Link { site: "youtube", title: name.to_string(), url: format!("https://youtu.be/{id}") })
    })
}

/// The Apple Music catalogue: its song pages play a preview without an account.
fn on_apple(artist: &str, title: &str) -> Option<Link> {
    let v: serde_json::Value = ureq::get("https://itunes.apple.com/search")
        .query("term", &format!("{artist} {title}"))
        .query("entity", "song")
        .query("limit", "8")
        .timeout(Duration::from_secs(10))
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let (want, by) = (key(&strip_noise(title)), key(artist));
    v["results"].as_array()?.iter().find_map(|r| {
        let (t, a) = (r["trackName"].as_str()?, r["artistName"].as_str()?);
        let theirs = key(a);
        if key(&strip_noise(t)) != want || !(theirs.contains(&by) || by.contains(&theirs)) {
            return None;
        }
        Some(Link { site: "apple music", title: format!("{a} - {t}"), url: r["trackViewUrl"].as_str()?.to_string() })
    })
}

impl App {
    pub fn open_song_info(&mut self, path: &str) {
        let Some(&i) = self.by_path.get(path) else { return };
        let t = self.library[i].clone();
        let mut rows = vec![("artist", t.artist.clone()), ("album", t.album.clone()), ("album artist", t.album_artist.clone())];
        if t.track_no > 0 {
            rows.push(("track", t.track_no.to_string()));
        }
        if t.disc_no > 0 {
            rows.push(("disc", t.disc_no.to_string()));
        }
        if t.year > 0 {
            rows.push(("year", t.year.to_string()));
        }
        rows.push(("length", length(t.duration)));
        file_rows(&t.path, &mut rows);
        rows.push(("file", t.path.clone()));
        rows.retain(|r| !r.1.is_empty());
        self.song_info = Some(SongInfo { track: t, rows });
    }

    pub fn share_song(&mut self, path: &str) {
        let Some(&i) = self.by_path.get(path) else { return };
        let t = self.library[i].clone();
        if !shareable(&t) {
            self.say("this song has no artist or title tags to search with");
            return;
        }
        self.share = Some(Share { path: t.path.clone(), name: format!("{} - {}", t.artist, t.title), link: None, copied: false });
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = on_youtube(&t.artist, &t.title, t.duration)
                .or_else(|| on_apple(&t.artist, &t.title))
                .ok_or_else(|| "couldn't find this song online".to_string());
            run(&tx, &ctx, move |a| {
                if let Some(s) = a.share.as_mut().filter(|s| s.path == t.path) {
                    s.link = Some(found);
                }
            });
        });
    }

    pub(super) fn draw_song_windows(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut share = None;
        if let Some(info) = &self.song_info {
            let stat = self.plays.get(&info.track.path);
            egui::Window::new("song info")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(380.0);
                    ui.label(RichText::new(&info.track.title).heading().strong());
                    ui.add_space(6.0);
                    egui::Grid::new("song_info_rows").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
                        let row = |ui: &mut egui::Ui, name: &str, value: &str| {
                            ui.label(RichText::new(name).weak());
                            ui.add(egui::Label::new(value).wrap());
                            ui.end_row();
                        };
                        let times = stat.map(|s| s.count).unwrap_or(0);
                        row(ui, "listened to", &format!("{times} time{}", if times == 1 { "" } else { "s" }));
                        if let Some(s) = stat {
                            row(ui, "last listened", &ago(s.last));
                        }
                        for (name, value) in &info.rows {
                            row(ui, name, value);
                        }
                    });
                    if shareable(&info.track) {
                        ui.add_space(8.0);
                        if ui.button("share").clicked() {
                            share = Some(info.track.path.clone());
                        }
                    }
                });
        }
        if !open || share.is_some() {
            self.song_info = None;
        }
        if let Some(p) = share {
            self.share_song(&p);
        }

        let mut open = true;
        if let Some(s) = self.share.as_mut() {
            egui::Window::new("share")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(380.0);
                    ui.label(RichText::new(&s.name).strong());
                    match &s.link {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("looking for it online...");
                            });
                        }
                        Some(Err(e)) => {
                            ui.label(e);
                        }
                        Some(Ok(l)) => {
                            ui.label(RichText::new(format!("found on {}: {}", l.site, l.title)).weak());
                            ui.add(egui::Label::new(&l.url).wrap());
                            ui.horizontal(|ui| {
                                if ui.button(if s.copied { "copied" } else { "copy link" }).clicked() {
                                    ui.output_mut(|o| o.copied_text = l.url.clone());
                                    s.copied = true;
                                }
                                if ui.button("open").clicked() {
                                    crate::sys::open_url(&l.url);
                                }
                            });
                        }
                    }
                });
        }
        if !open {
            self.share = None;
        }
    }
}
