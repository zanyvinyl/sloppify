//! The tools page.
use crate::app::{run, App};
use crate::audiofx::{self, Clip, Edit};
use crate::dialog::Kind;
use crate::library::{self, TagEdit};
use crate::theme::c;
use eframe::egui::{self, Align, Color32, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct EditorState {
    pub path: String,
    pub clip: Option<Arc<Clip>>,
    /// the part of the song the waveform shows: (first second, length); length 0 = all of it
    pub view: (f32, f32),
    pub edit: Edit,
    pub loading: bool,
    pub msg: String,
    pub kbps: u32,
    pub wav: bool,
    pub search: String,
    pub busy: bool,
    pub previewing: Arc<AtomicBool>,
    pub stop_preview: Arc<AtomicBool>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            path: String::new(),
            clip: None,
            view: (0.0, 0.0),
            edit: Edit::default(),
            loading: false,
            msg: String::new(),
            kbps: 192,
            wav: false,
            search: String::new(),
            busy: false,
            previewing: Arc::new(AtomicBool::new(false)),
            stop_preview: Arc::new(AtomicBool::new(false)),
        }
    }
}

pub struct YtState {
    pub query: String,
    pub format: usize,
    pub playlist: bool,
    pub running: Arc<AtomicBool>,
    pub log: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Default for YtState {
    fn default() -> Self {
        Self {
            query: String::new(),
            format: 0,
            playlist: false,
            running: Arc::new(AtomicBool::new(false)),
            log: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }
}

// only formats the library can scan and play
const YT_FORMATS: [&str; 3] = ["mp3", "m4a", "flac"];

#[derive(Default)]
pub struct ToolsState {
    /// 0 = the list, 2 = audio editor, 3 = youtube downloader, 4 = lyrics maker
    pub tool: u8,
    pub maker: super::lyricmaker::MakerState,
    pub ed: EditorState,
    pub yt: YtState,
}

fn fmt_secs(s: f32) -> String {
    format!("{}:{:05.2}", (s / 60.0) as u32, s % 60.0)
}

impl App {
    pub fn tools_view(&mut self, ui: &mut egui::Ui) {
        let (muted, accent, surface) = (c(self.ui.muted), self.accent_c(), c(self.ui.surface));
        super::centered_row(ui, |ui| {
            // back sits where the eye starts, not at the far side of a wide window
            if self.tools.tool != 0 && ui.button("back").clicked() {
                self.tools.tool = 0;
            }
            ui.label(RichText::new("tools").heading().strong());
        });
        ui.add_space(8.0);
        match self.tools.tool {
            2 => self.editor_panel(ui),
            3 => self.youtube_panel(ui),
            4 => self.lyric_maker(ui),
            _ => {
                let rounding = self.ui.rounding;
                for (id, name, text) in [
                    (2u8, "audio editor", "Trim a song, add fades, change the volume, speed and pitch, then save it as an mp3 (or wav)."),
                    (4u8, "lyrics maker", "Time your own word-by-word lyrics on a timeline and save them as .ttml or .lrc."),
                    (3u8, "youtube downloader", "Download the audio of a youtube link (or a search) into your music folder with yt-dlp."),
                ] {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(620.0), 72.0), Sense::click());
                    let hot = resp.hovered();
                    ui.painter().rect_filled(rect, rounding, if hot { surface.gamma_multiply(1.4) } else { surface });
                    if hot {
                        ui.painter().rect_stroke(rect, rounding, Stroke::new(1.5_f32, accent));
                    }
                    ui.painter().text(rect.left_top() + Vec2::new(14.0, 10.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(17.0), c(self.ui.text));
                    let galley = ui.painter().layout(text.to_string(), egui::FontId::proportional(12.0), muted, rect.width() - 28.0);
                    ui.painter().with_clip_rect(rect).galley(rect.left_top() + Vec2::new(14.0, 36.0), galley, muted);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.tools.tool = id;
                    }
                    ui.add_space(6.0);
                }
            }
        }
    }

    // ------------------------------------------------------------------ youtube

    fn youtube_panel(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        let folder = self.settings.music_dirs.first().cloned();
        let running = self.tools.yt.running.load(Ordering::Relaxed);
        ui.label(RichText::new("link or search").color(muted));
        let field = ui.add(egui::TextEdit::singleline(&mut self.tools.yt.query).hint_text("https://youtube.com/watch?v=... or a song name").desired_width(420.0));
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            ui.label("format");
            egui::ComboBox::from_id_salt("yt_format").selected_text(YT_FORMATS[self.tools.yt.format]).show_ui(ui, |ui| {
                for (i, f) in YT_FORMATS.iter().enumerate() {
                    ui.selectable_value(&mut self.tools.yt.format, i, *f);
                }
            });
            ui.checkbox(&mut self.tools.yt.playlist, "whole playlist");
        });
        match &folder {
            Some(f) => ui.label(RichText::new(format!("saves to {f}")).small().color(muted)),
            None => ui.label(RichText::new("add a music folder in settings first").small().color(muted)),
        };
        let can = !running && folder.is_some() && !self.tools.yt.query.trim().is_empty();
        if ui.add_enabled(can, egui::Button::new(if running { "downloading..." } else { "download" })).clicked() || (entered && can) {
            self.youtube_start(folder.unwrap_or_default());
        }
        ui.add_space(6.0);
        let lines = self.tools.yt.log.lock().map(|l| l.clone()).unwrap_or_default();
        egui::ScrollArea::vertical().id_salt("yt_log").stick_to_bottom(true).max_height(260.0).show(ui, |ui| {
            for l in lines.iter().rev().take(60).rev() {
                ui.label(RichText::new(l).small().color(muted));
            }
        });
        if running {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    fn youtube_start(&mut self, folder: String) {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;
        let yt = &self.tools.yt;
        let q = yt.query.trim().to_string();
        let target = if q.starts_with("http://") || q.starts_with("https://") { q } else { format!("ytsearch1:{q}") };
        let (fmt, playlist) = (YT_FORMATS[yt.format], yt.playlist);
        let (log, running) = (yt.log.clone(), yt.running.clone());
        running.store(true, Ordering::Relaxed);
        if let Ok(mut l) = log.lock() {
            l.clear();
            l.push(format!("starting: {target}"));
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let push = |s: String| {
                if let Ok(mut l) = log.lock() {
                    l.push(s);
                    if l.len() > 400 {
                        l.drain(..100);
                    }
                }
            };
            let mut cmd = crate::sys::ytdlp();
            cmd.current_dir(&folder)
                .args(["-x", "--audio-format", fmt, "--audio-quality", "0", "--embed-metadata", "--embed-thumbnail", "--newline", "--no-colors"])
                .args(["-o", "%(artist,uploader)s - %(title)s.%(ext)s"])
                // report every finished file, so its name and tags can be tidied afterwards
                .args(["--no-simulate", "--no-quiet", "--progress", "--print", "after_move:__file__%(filepath)s"])
                .arg(if playlist { "--yes-playlist" } else { "--no-playlist" })
                .arg("--")
                .arg(&target)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut files: Vec<String> = Vec::new();
            let ok = match cmd.spawn() {
                Err(e) => {
                    push(format!("could not start yt-dlp ({e}). install it from github.com/yt-dlp/yt-dlp (ffmpeg is needed too)"));
                    false
                }
                Ok(mut child) => {
                    // stderr is read on its own thread so neither pipe can fill up and stall yt-dlp
                    let err = child.stderr.take().map(|e| {
                        let log = log.clone();
                        std::thread::spawn(move || {
                            for line in BufReader::new(e).lines().map_while(Result::ok) {
                                if let Ok(mut l) = log.lock() {
                                    l.push(line);
                                }
                            }
                        })
                    });
                    if let Some(out) = child.stdout.take() {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            match line.strip_prefix("__file__") {
                                Some(f) => files.push(f.to_string()),
                                None => push(line),
                            }
                            ctx.request_repaint();
                        }
                    }
                    if let Some(h) = err {
                        let _ = h.join();
                    }
                    child.wait().map(|s| s.success()).unwrap_or(false)
                }
            };
            for f in &files {
                push(crate::ytmeta::tidy(f));
                ctx.request_repaint();
            }
            push(if ok { "done, the songs were added to your library".into() } else { "finished with errors".into() });
            running.store(false, Ordering::Relaxed);
            run(&tx, &ctx, move |a| {
                if ok {
                    a.rescan();
                }
            });
        });
    }

    // ------------------------------------------------------------------ editor

    fn editor_load(&mut self, path: String) {
        self.editor_stop();
        let ed = &mut self.tools.ed;
        ed.path = path.clone();
        ed.clip = None;
        ed.view = (0.0, 0.0);
        ed.edit = Edit::default();
        ed.loading = true;
        ed.msg = "reading the song...".into();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let res = audiofx::decode(&path);
            run(&tx, &ctx, move |a| {
                let ed = &mut a.tools.ed;
                if ed.path != path {
                    return;
                }
                ed.loading = false;
                match res {
                    Ok(clip) => {
                        ed.msg = format!("{} loaded", fmt_secs(clip.seconds()));
                        ed.clip = Some(Arc::new(clip));
                    }
                    Err(e) => ed.msg = e,
                }
            });
        });
    }

    fn editor_stop(&mut self) {
        self.tools.ed.stop_preview.store(true, Ordering::Relaxed);
    }

    fn editor_preview(&mut self) {
        let Some(clip) = self.tools.ed.clip.clone() else { return };
        self.editor_stop();
        // the song that is playing in the player would play over the preview
        if !self.paused && self.queue.current.is_some() {
            self.toggle_pause();
        }
        let mut edit = self.tools.ed.edit.clone();
        // only the first minute is rendered for a preview, so it starts quickly
        let end = if edit.end > 0.0 { edit.end } else { clip.seconds() };
        edit.end = end.min(edit.start + 60.0);
        let (playing, stop) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false)));
        self.tools.ed.previewing = playing.clone();
        self.tools.ed.stop_preview = stop.clone();
        std::thread::spawn(move || {
            let out = audiofx::render(&clip, &edit);
            if let Ok((_stream, handle)) = rodio::OutputStream::try_default() {
                if let Ok(sink) = rodio::Sink::try_new(&handle) {
                    sink.append(rodio::buffer::SamplesBuffer::new(out.ch as u16, out.rate, out.data));
                    while !sink.empty() && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    sink.stop();
                }
            }
            playing.store(false, Ordering::Relaxed);
        });
    }

    fn editor_export(&mut self) {
        let Some(clip) = self.tools.ed.clip.clone() else { return };
        let ed = &mut self.tools.ed;
        ed.busy = true;
        ed.msg = "saving...".into();
        let (edit, kbps, wav, src) = (ed.edit.clone(), ed.kbps, ed.wav, ed.path.clone());
        let src_track = self.by_path.get(&src).and_then(|&i| self.library.get(i)).cloned();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let p = std::path::Path::new(&src);
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "song".into());
            let ext = if wav { "wav" } else { "mp3" };
            let mut out = p.with_file_name(format!("{stem} (edit).{ext}"));
            let mut n = 2;
            while out.exists() {
                out = p.with_file_name(format!("{stem} (edit {n}).{ext}"));
                n += 1;
            }
            let outs = out.to_string_lossy().to_string();
            let rendered = audiofx::render(&clip, &edit);
            let res = if wav { audiofx::write_wav(&outs, &rendered) } else { audiofx::encode_mp3(&outs, &rendered, kbps) };
            let res = res.map(|_| {
                // the copy keeps the tags of the original
                if let Some(t) = &src_track {
                    let _ = library::write_tags(
                        &outs,
                        &TagEdit {
                            title: Some(format!("{} (edit)", t.title)),
                            artist: Some(if t.artist_raw.is_empty() { t.artist.clone() } else { t.artist_raw.clone() }),
                            album: Some(t.album.clone()),
                            ..Default::default()
                        },
                    );
                }
            });
            run(&tx, &ctx, move |a| {
                a.tools.ed.busy = false;
                match res {
                    Ok(()) => {
                        a.tools.ed.msg = format!("saved {outs}");
                        a.say("saved the edited song next to the original");
                        a.rescan();
                    }
                    Err(e) => a.tools.ed.msg = format!("could not save: {e}"),
                }
            });
        });
    }

    fn editor_panel(&mut self, ui: &mut egui::Ui) {
        let (muted, accent, surface, text) = (c(self.ui.muted), self.accent_c(), c(self.ui.surface), c(self.ui.text));
        ui.label(RichText::new("audio editor").size(18.0).strong());
        ui.add_space(6.0);
        // ---- choose the song
        let playing = self.queue.current.as_ref().map(|t| t.path.clone());
        super::centered_row(ui, |ui| {
            if ui.add_enabled(playing.is_some(), egui::Button::new("the playing song")).clicked() {
                if let Some(p) = playing.clone() {
                    self.editor_load(p);
                }
            }
            if ui.button("choose a file...").clicked() {
                self.pick_then(Kind::Audio, |a, p| a.editor_load(p));
            }
            ui.add(egui::TextEdit::singleline(&mut self.tools.ed.search).hint_text("or search your library").desired_width(220.0));
        });
        let q = self.tools.ed.search.trim().to_lowercase();
        if !q.is_empty() {
            let hits: Vec<(String, String)> = self
                .library
                .iter()
                .filter(|t| format!("{} {}", t.title, t.artist).to_lowercase().contains(&q))
                .take(6)
                .map(|t| (format!("{} - {}", t.artist, t.title), t.path.clone()))
                .collect();
            for (label, path) in hits {
                if ui.selectable_label(false, label).clicked() {
                    self.tools.ed.search.clear();
                    self.editor_load(path);
                }
            }
        }
        if !self.tools.ed.path.is_empty() {
            ui.label(RichText::new(&self.tools.ed.path).small().color(muted));
        }
        if !self.tools.ed.msg.is_empty() {
            ui.label(RichText::new(&self.tools.ed.msg).color(muted));
        }
        let Some(clip) = self.tools.ed.clip.clone() else {
            if self.tools.ed.loading {
                ui.spinner();
            }
            return;
        };
        let dur = clip.seconds();
        ui.add_space(8.0);

        // ---- waveform with trim handles
        let width = ui.available_width().min(900.0);
        let (rect, pan) = ui.allocate_exact_size(Vec2::new(width, 120.0), Sense::drag());
        // never closer than a twentieth of a second across the whole box
        let closest = 0.05f32.min(dur);
        let (mut from, mut span) = self.tools.ed.view;
        if span <= 0.0 {
            (from, span) = (0.0, dur);
        }
        let zoom_to = |from: &mut f32, span: &mut f32, factor: f32, at: f32| {
            // the moment under `at` (0..1 across the box) stays where it is
            let fixed = *from + *span * at;
            *span = (*span * factor).clamp(closest, dur.max(closest));
            *from = fixed - *span * at;
        };
        if let Some(p) = pan.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let factor = (-scroll.y * 0.006).exp() / pinch;
            if factor != 1.0 {
                zoom_to(&mut from, &mut span, factor, (p.x - rect.left()) / rect.width());
            }
            from -= scroll.x / rect.width() * span;
            // the page must not scroll while the wheel is zooming
            ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
        if pan.dragged() {
            from -= pan.drag_delta().x / rect.width() * span;
        }
        from = from.clamp(0.0, (dur - span).max(0.0));

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, surface);
        let mid = rect.center().y;
        let frame_at = |t: f32| (t * clip.rate as f32) as usize;
        let columns = audiofx::waveform_range(&clip, frame_at(from), frame_at(from + span), rect.width() as usize);
        for (x, (lo, hi)) in columns.into_iter().enumerate() {
            let xx = rect.left() + x as f32;
            painter.line_segment(
                [egui::pos2(xx, mid - hi.min(1.0) * 52.0), egui::pos2(xx, mid - lo.max(-1.0) * 52.0 + 1.0)],
                Stroke::new(1.0_f32, muted),
            );
        }
        let (s, e) = (self.tools.ed.edit.start, if self.tools.ed.edit.end > 0.0 { self.tools.ed.edit.end } else { dur });
        let to_x = |t: f32| rect.left() + (t - from) / span.max(0.001) * rect.width();
        // the parts that will be cut away are dimmed
        let inside = |x: f32| x.clamp(rect.left(), rect.right());
        painter.rect_filled(Rect::from_min_max(rect.min, egui::pos2(inside(to_x(s)), rect.bottom())), 6.0, Color32::from_black_alpha(150));
        painter.rect_filled(Rect::from_min_max(egui::pos2(inside(to_x(e)), rect.top()), rect.max), 6.0, Color32::from_black_alpha(150));
        let mut new_s = s;
        let mut new_e = e;
        for (is_start, t) in [(true, s), (false, e)] {
            let x = to_x(t);
            if x < rect.left() - 1.0 || x > rect.right() + 1.0 {
                continue;
            }
            let hr = Rect::from_center_size(egui::pos2(x, mid), Vec2::new(14.0, 120.0));
            let resp = ui.interact(hr, ui.id().with(("trim", is_start)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            painter.rect_filled(Rect::from_center_size(egui::pos2(x, mid), Vec2::new(4.0, 120.0)), 2.0, accent);
            painter.circle_filled(egui::pos2(x, rect.top() + 8.0), 6.0, accent);
            // moved by how far the mouse went, so grabbing a handle never makes it jump
            if resp.dragged() {
                let secs = t + resp.drag_delta().x / rect.width() * span;
                if is_start {
                    new_s = secs.min(e - 0.01).max(0.0);
                } else {
                    new_e = secs.max(s + 0.01).min(dur);
                }
            }
        }
        // where the box is inside the whole song
        let (strip, strip_resp) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::click_and_drag());
        ui.painter().rect_filled(strip, 4.0, surface);
        let part = |t: f32| strip.left() + t / dur.max(0.001) * strip.width();
        let thumb = Rect::from_min_max(egui::pos2(part(from), strip.top()), egui::pos2(part(from + span).max(part(from) + 6.0), strip.bottom()));
        ui.painter().rect_filled(thumb, 4.0, muted);
        if let Some(p) = strip_resp.interact_pointer_pos() {
            from = (p.x - strip.left()) / strip.width() * dur - span / 2.0;
        }
        ui.label(RichText::new("scroll over the waveform to zoom, drag it to move along").small().color(muted));
        super::centered_row(ui, |ui| {
            // the buttons zoom around the middle of what is shown
            if ui.button("zoom in").clicked() {
                zoom_to(&mut from, &mut span, 0.5, 0.5);
            }
            if ui.button("zoom out").clicked() {
                zoom_to(&mut from, &mut span, 2.0, 0.5);
            }
            if ui.button("whole song").clicked() {
                (from, span) = (0.0, dur);
            }
            if ui.button("go to start").clicked() {
                from = new_s - span / 2.0;
            }
            if ui.button("go to end").clicked() {
                from = new_e - span / 2.0;
            }
        });
        // exact times, in hundredths of a second
        super::centered_row(ui, |ui| {
            let (low, high) = (new_s + 0.01, (new_e - 0.01).max(0.0));
            ui.label("start");
            ui.add(egui::DragValue::new(&mut new_s).speed(0.01).range(0.0..=high).fixed_decimals(2).suffix(" s"));
            ui.label("end");
            ui.add(egui::DragValue::new(&mut new_e).speed(0.01).range(low..=dur).fixed_decimals(2).suffix(" s"));
        });
        self.tools.ed.view = (from.clamp(0.0, (dur - span).max(0.0)), span);
        self.tools.ed.edit.start = new_s;
        // 0 = up to the very end. No margin: zoomed in, one move of the mouse is only a few milliseconds
        self.tools.ed.edit.end = if new_e >= dur { 0.0 } else { new_e };
        let (s, e) = (self.tools.ed.edit.start, if self.tools.ed.edit.end > 0.0 { self.tools.ed.edit.end } else { dur });
        let speed = self.tools.ed.edit.speed.max(0.1);
        ui.label(RichText::new(format!("keeps {} to {}  ·  result about {}", fmt_secs(s), fmt_secs(e), fmt_secs((e - s) / speed))).small().color(muted));
        ui.add_space(6.0);

        // ---- the edits
        ui.spacing_mut().slider_width = 280.0;
        let ed = &mut self.tools.ed.edit;
        egui::Grid::new("editor_grid").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            ui.label("fade in");
            ui.add(egui::Slider::new(&mut ed.fade_in, 0.0..=15.0).suffix(" s"));
            ui.end_row();
            ui.label("fade out");
            ui.add(egui::Slider::new(&mut ed.fade_out, 0.0..=15.0).suffix(" s"));
            ui.end_row();
            ui.label("volume");
            ui.add(egui::Slider::new(&mut ed.gain_db, -24.0..=12.0).suffix(" dB"));
            ui.end_row();
            ui.label("speed");
            let mut pct = ed.speed * 100.0;
            if ui.add(egui::Slider::new(&mut pct, 50.0..=200.0).suffix(" %")).changed() {
                ed.speed = pct / 100.0;
            }
            ui.end_row();
            ui.label("pitch");
            ui.add(egui::Slider::new(&mut ed.semitones, -12.0..=12.0).suffix(" semitones"));
            ui.end_row();
        });
        ui.checkbox(&mut ed.keep_pitch, "changing the speed does not change the pitch");
        ui.horizontal(|ui| {
            ui.checkbox(&mut ed.normalize, "make it as loud as possible");
            ui.checkbox(&mut ed.reverse, "reverse");
            ui.checkbox(&mut ed.mono, "mono");
        });
        if ui.button("reset the edits").clicked() {
            *ed = Edit::default();
        }

        // ---- listen and save
        ui.add_space(10.0);
        let previewing = self.tools.ed.previewing.load(Ordering::Relaxed);
        if previewing {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        super::centered_row(ui, |ui| {
            if previewing {
                if ui.button("stop").clicked() {
                    self.editor_stop();
                }
            } else if ui.button("listen to the result").clicked() {
                self.editor_preview();
            }
        });
        ui.add_space(6.0);
        super::centered_row(ui, |ui| {
            ui.radio_value(&mut self.tools.ed.wav, false, "mp3");
            ui.radio_value(&mut self.tools.ed.wav, true, "wav (no quality loss)");
            if !self.tools.ed.wav {
                egui::ComboBox::from_id_salt("kbps").selected_text(format!("{} kbps", self.tools.ed.kbps)).show_ui(ui, |ui| {
                    for k in [128u32, 192, 256, 320] {
                        ui.selectable_value(&mut self.tools.ed.kbps, k, format!("{k} kbps"));
                    }
                });
            }
            let busy = self.tools.ed.busy;
            if ui.add_enabled(!busy, egui::Button::new("save a copy")).clicked() {
                self.editor_export();
            }
        });
        ui.label(RichText::new("the original is never changed: the edited song is saved next to it").small().color(text.gamma_multiply(0.6)));
        let _ = Align::Min;
    }
}
