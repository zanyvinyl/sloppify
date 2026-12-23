//! The lyrics maker: pick a stretch of the song, highlight the words sung in it, repeat.
use crate::app::App;
use crate::dialog::Kind;
use crate::lyrics::{self, Line, Word};
use crate::theme::c;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Key, Rect, RichText, Sense, Stroke};

struct Seg {
    line: Line,
    /// the words of the text box this was made from, to show them as used
    src: Option<(usize, usize)>,
}

impl Clone for Seg {
    fn clone(&self) -> Self {
        Seg { line: self.line.clone(), src: self.src }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    NewRange(f32),
    RangeStart,
    RangeEnd,
    Move(usize, f32),
    Left(usize),
    Right(usize),
    Seek,
}

/// What is needed to carry on making lyrics after the app was closed.
/// The timed segments themselves are in the song's draft file.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct MakerDraft {
    pub song: String,
    script: String,
    start: Option<f32>,
    end: Option<f32>,
}

pub(super) const MAKER_DRAFT: &str = "draft_maker.json";

pub struct MakerState {
    song: String,
    search: String,
    script: String,
    segs: Vec<Seg>,
    undo: Vec<Vec<Seg>>,
    /// highlighted words: (first clicked, last dragged over)
    words: Option<(usize, usize)>,
    word_drag: bool,
    start: Option<f32>,
    end: Option<f32>,
    selected: Option<usize>,
    segment_text: String,
    view_start: f32,
    view_len: f32,
    follow: bool,
    drag: Drag,
    stop_at: Option<f32>,
    /// the next word to be timed while tapping along
    tap: Option<usize>,
    dirty: bool,
    /// what was last written for carrying on later
    kept: MakerDraft,
}

impl Default for MakerState {
    fn default() -> Self {
        MakerState {
            song: String::new(),
            search: String::new(),
            script: String::new(),
            segs: Vec::new(),
            undo: Vec::new(),
            words: None,
            word_drag: false,
            start: None,
            end: None,
            selected: None,
            segment_text: String::new(),
            view_start: 0.0,
            view_len: 20.0,
            follow: true,
            drag: Drag::None,
            stop_at: None,
            tap: None,
            dirty: false,
            kept: MakerDraft::default(),
        }
    }
}

struct Token {
    row: usize,
    /// includes the trailing space, unless it is a syllable of a longer word
    text: String,
}

/// Words of the text box; `hel|lo` is split into two timed syllables.
fn tokens(script: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for (row, line) in script.lines().enumerate() {
        for word in line.split_whitespace() {
            let parts: Vec<&str> = word.split('|').filter(|p| !p.is_empty()).collect();
            for (i, p) in parts.iter().enumerate() {
                let space = if i + 1 == parts.len() { " " } else { "" };
                out.push(Token { row, text: format!("{p}{space}") });
            }
        }
    }
    out
}

/// A line whose words share the time by their length.
fn make_line(texts: &[String], start: f32, end: f32) -> Line {
    let total: usize = texts.iter().map(|t| t.trim().chars().count().max(1)).sum();
    let mut t = start;
    let words: Vec<Word> = texts
        .iter()
        .map(|text| {
            let len = (end - start) * text.trim().chars().count().max(1) as f32 / total.max(1) as f32;
            let w = Word { t, end: t + len, text: text.clone() };
            t += len;
            w
        })
        .collect();
    let text = texts.concat().trim().to_string();
    Line { t: start, end, text, words }
}

/// Moves or stretches a line and its words together.
fn retime(line: &mut Line, start: f32, end: f32) {
    let (old_t, old_len) = (line.t, (line.end - line.t).max(0.001));
    let k = (end - start) / old_len;
    for w in &mut line.words {
        w.t = start + (w.t - old_t) * k;
        w.end = start + (w.end - old_t) * k;
    }
    line.t = start;
    line.end = end;
}

fn stamp(t: f32) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}

impl MakerState {
    fn draft(&self) -> MakerDraft {
        MakerDraft { song: self.song.clone(), script: self.script.clone(), start: self.start, end: self.end }
    }

    /// The work has been saved somewhere: do not ask about it on the next start.
    fn finished(&mut self) {
        self.kept = self.draft();
        let _ = std::fs::remove_file(crate::config::dir().join(MAKER_DRAFT));
    }

    fn remember(&mut self) {
        self.undo.push(self.segs.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.dirty = true;
    }

    fn select(&mut self, i: Option<usize>) {
        self.selected = i;
        self.tap = None;
        self.segment_text = match i.and_then(|i| self.segs.get(i)) {
            Some(s) => s.line.words.iter().map(|w| if w.text.ends_with(' ') { w.text.clone() } else { format!("{}|", w.text) }).collect::<String>().trim_end().to_string(),
            None => String::new(),
        };
    }

    /// Keeps the segments in time order without losing the selected one.
    fn sort(&mut self) {
        let sel = self.selected.and_then(|i| self.segs.get(i)).map(|s| (s.line.t, s.line.text.clone()));
        self.segs.sort_by(|a, b| a.line.t.total_cmp(&b.line.t));
        self.selected = sel.and_then(|(t, text)| self.segs.iter().position(|s| s.line.t == t && s.line.text == text));
    }

    fn lines(&self) -> Vec<Line> {
        self.segs.iter().map(|s| s.line.clone()).collect()
    }

    fn load_lines(&mut self, lines: &[Line]) {
        self.remember();
        self.segs = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.text.trim().is_empty())
            .map(|(i, l)| {
                let mut line = l.clone();
                let end = lines.get(i + 1).map(|n| n.t.min(l.end)).unwrap_or(l.end).max(l.t + 0.2);
                if line.words.is_empty() {
                    let texts: Vec<String> = line.text.split_whitespace().map(|w| format!("{w} ")).collect();
                    line = make_line(&texts, l.t, end);
                }
                Seg { line, src: None }
            })
            .collect();
        self.script = self.segs.iter().map(|s| s.line.text.as_str()).collect::<Vec<_>>().join("\n");
        self.words = None;
        self.select(None);
    }

    /// Turns the highlighted words and the marked stretch into a segment.
    fn add(&mut self, toks: &[Token]) -> Result<(), &'static str> {
        let Some((a, b)) = self.words else { return Err("highlight some words first") };
        let (lo, hi) = (a.min(b), a.max(b));
        let (Some(start), Some(end)) = (self.start, self.end) else { return Err("mark a beginning and an end first") };
        if end - start < 0.05 {
            return Err("the end has to be after the beginning");
        }
        let Some(picked) = toks.get(lo..=hi) else { return Err("highlight some words first") };
        let texts: Vec<String> = picked.iter().map(|t| t.text.clone()).collect();
        self.remember();
        self.segs.push(Seg { line: make_line(&texts, start, end), src: Some((lo, hi)) });
        self.selected = Some(self.segs.len() - 1);
        self.sort();
        self.select(self.selected);
        // highlight what most likely comes next
        let next = hi + 1;
        self.words = toks.get(next).map(|first| {
            let whole_row = (lo == 0 || toks[lo - 1].row != toks[lo].row) && toks.get(next).map(|t| t.row != toks[hi].row).unwrap_or(true);
            let row_end = toks.iter().rposition(|t| t.row == first.row).unwrap_or(next);
            (next, if whole_row { row_end } else { (next + hi - lo).min(row_end) })
        });
        self.start = Some(end);
        self.end = None;
        Ok(())
    }
}

impl App {
    fn maker_playing(&self) -> bool {
        self.queue.current.as_ref().map(|t| t.path == self.tools.maker.song).unwrap_or(false)
    }

    /// Plays the maker's song from a point, starting it if something else is on.
    fn maker_play_from(&mut self, t: f32) {
        if !self.maker_playing() {
            let Some(&i) = self.by_path.get(&self.tools.maker.song) else {
                self.say("that song is not in your library any more");
                return;
            };
            self.play_indices(&[i], 0);
        }
        self.tools.maker.follow = true;
        self.seek(t.max(0.0));
        if self.paused {
            self.toggle_pause();
        }
    }

    fn maker_open(&mut self, song: String) {
        self.tools.maker = MakerState { song: song.clone(), ..Default::default() };
        if let Ok(s) = std::fs::read_to_string(lyrics::draft_path(&song)) {
            if let Some(l) = lyrics::parse_ttml(&s) {
                self.tools.maker.load_lines(&l.lines);
                self.tools.maker.undo.clear();
                self.tools.maker.dirty = false;
            }
        }
    }

    /// Carries on where the app was closed.
    pub(super) fn maker_resume(&mut self, d: MakerDraft) {
        self.maker_open(d.song.clone());
        let m = &mut self.tools.maker;
        if !d.script.is_empty() {
            m.script = d.script.clone();
        }
        m.start = d.start;
        m.end = d.end;
        m.kept = d;
        self.tools.tool = 4;
        self.view = crate::app::View::Tools;
    }

    fn maker_save_file(&mut self, kind: Kind) {
        let m = &self.tools.maker;
        let lrc = matches!(kind, Kind::SaveLrc);
        let text = if lrc { lyrics::to_lrc(&m.lines()) } else { lyrics::to_ttml(&m.lines()) };
        self.pick_then(kind, move |a, mut path| {
            let ext = if lrc { "lrc" } else { "ttml" };
            if std::path::Path::new(&path).extension().is_none() {
                path = format!("{path}.{ext}");
            }
            match std::fs::write(&path, &text) {
                Ok(()) => {
                    a.tools.maker.finished();
                    a.say(format!("saved {path}"));
                }
                Err(e) => a.say(format!("could not save: {e}")),
            }
        });
    }

    pub(super) fn lyric_maker(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt("maker").auto_shrink([false, false]).show(ui, |ui| self.lyric_maker_body(ui));
    }

    fn lyric_maker_body(&mut self, ui: &mut egui::Ui) {
        let muted = c(self.ui.muted);
        ui.label(RichText::new("lyrics maker").size(18.0).strong());
        ui.add_space(4.0);

        // ---- choose the song
        let current = self.queue.current.as_ref().map(|t| t.path.clone());
        super::centered_row(ui, |ui| {
            if ui.add_enabled(current.is_some(), egui::Button::new("use the playing song")).clicked() {
                if let Some(p) = current.clone() {
                    self.maker_open(p);
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.tools.maker.search).hint_text("or search your library").desired_width(240.0));
        });
        let q = self.tools.maker.search.trim().to_lowercase();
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
                    self.maker_open(path);
                }
            }
        }
        if self.tools.maker.song.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("choose a song to start").color(muted));
            return;
        }
        let song = self.tools.maker.song.clone();
        let track = self.by_path.get(&song).and_then(|&i| self.library.get(i)).cloned();
        let playing_here = self.maker_playing();
        let pos = if playing_here { self.position() } else { 0.0 };
        let dur = match &track {
            Some(t) if t.duration > 0 => t.duration as f32,
            _ if playing_here => self.duration(),
            _ => 0.0,
        }
        .max(self.tools.maker.segs.last().map(|s| s.line.end).unwrap_or(0.0))
        .max(10.0);
        if let Some(t) = &track {
            ui.label(RichText::new(format!("{} - {}", t.artist, t.title)).strong());
        }
        if let Some(stop) = self.tools.maker.stop_at {
            if pos >= stop || !playing_here {
                self.tools.maker.stop_at = None;
                if playing_here && !self.paused && pos < stop + 1.0 {
                    self.toggle_pause();
                }
            }
        }
        if playing_here && !self.paused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }

        // ---- the text
        ui.add_space(6.0);
        ui.label(RichText::new("1. type or paste the lyrics, one line per line (hel|lo splits a word into syllables)").color(muted));
        let box_resp = egui::ScrollArea::vertical()
            .id_salt("maker_script")
            .max_height(110.0)
            .show(ui, |ui| ui.add(egui::TextEdit::multiline(&mut self.tools.maker.script).desired_rows(4).desired_width(f32::INFINITY)))
            .inner;
        if box_resp.changed() {
            self.tools.maker.words = None;
            for s in &mut self.tools.maker.segs {
                s.src = None;
            }
        }
        ui.horizontal(|ui| {
            let synced = playing_here && self.lyrics.as_ref().map(|l| l.synced).unwrap_or(false);
            if ui.add_enabled(synced, egui::Button::new("start from the song's lyrics")).clicked() {
                if let Some(l) = self.lyrics.clone() {
                    self.tools.maker.load_lines(&l.lines);
                }
            }
            if ui.button("open a .ttml / .lrc...").clicked() {
                self.pick_then(Kind::Lyrics, |a, p| match std::fs::read_to_string(&p) {
                    Ok(s) => {
                        let l = lyrics::parse_any(&s);
                        if l.synced {
                            a.tools.maker.load_lines(&l.lines);
                        } else {
                            a.tools.maker.script = l.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n");
                            a.tools.maker.words = None;
                        }
                    }
                    Err(e) => a.say(format!("could not read that file: {e}")),
                });
            }
        });

        // ---- highlight words
        let toks = tokens(&self.tools.maker.script);
        ui.add_space(6.0);
        ui.label(RichText::new("2. highlight the words to show: click, drag across, or shift+click. the number picks a whole line").color(muted));
        self.maker_words(ui, &toks);

        // ---- timeline
        ui.add_space(6.0);
        ui.label(RichText::new("3. mark where they begin and end: drag on the timeline, or press I and O while it plays").color(muted));
        self.maker_transport(ui, pos, dur, playing_here);
        self.maker_timeline(ui, pos, dur, playing_here);

        // ---- keys
        let mut add = false;
        ui.horizontal(|ui| {
            let m = &mut self.tools.maker;
            let range = format!("{}  to  {}", m.start.map(stamp).unwrap_or_else(|| "-".into()), m.end.map(stamp).unwrap_or_else(|| "-".into()));
            ui.label(RichText::new(range).monospace());
            let ready = m.words.is_some() && matches!((m.start, m.end), (Some(a), Some(b)) if b - a >= 0.05);
            if ui.add_enabled(ready, egui::Button::new(RichText::new("add segment (enter)").strong())).clicked() {
                add = true;
            }
            if ui.add_enabled(!m.undo.is_empty(), egui::Button::new("undo")).clicked() {
                if let Some(old) = m.undo.pop() {
                    m.segs = old;
                    m.dirty = true;
                    m.select(None);
                }
            }
        });
        if !ui.ctx().wants_keyboard_input() && !self.edit_mode {
            let (i, o, enter, t) = ui.input(|k| (k.key_pressed(Key::I), k.key_pressed(Key::O), k.key_pressed(Key::Enter), k.key_pressed(Key::T)));
            if playing_here && i {
                self.tools.maker.start = Some(pos);
                if self.tools.maker.end.map(|e| e <= pos).unwrap_or(false) {
                    self.tools.maker.end = None;
                }
            }
            if playing_here && o && self.tools.maker.start.map(|s| pos > s).unwrap_or(false) {
                self.tools.maker.end = Some(pos);
            }
            add |= enter;
            if t && playing_here {
                self.maker_tap(pos);
            }
        }
        if add {
            if let Err(e) = self.tools.maker.add(&toks) {
                self.say(e);
            }
        }

        self.maker_segment(ui, pos, playing_here);

        // ---- preview
        ui.add_space(8.0);
        ui.label(RichText::new("preview").color(muted));
        let m = &self.tools.maker;
        match m.segs.iter().rev().find(|s| playing_here && s.line.t <= pos && pos <= s.line.end + 1.0) {
            Some(s) => {
                super::right::word_line(ui, &s.line, pos, 26.0, c(self.ui.text), muted);
            }
            None => {
                ui.label(RichText::new("...").size(26.0).color(muted));
            }
        }

        // ---- save
        ui.add_space(10.0);
        let has = !self.tools.maker.segs.is_empty();
        let local = std::path::Path::new(&song).is_file();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(has, egui::Button::new("download .ttml")).clicked() {
                self.maker_save_file(Kind::SaveTtml);
            }
            if ui.add_enabled(has, egui::Button::new("download .lrc (lines only)")).clicked() {
                self.maker_save_file(Kind::SaveLrc);
            }
            if ui.add_enabled(has, egui::Button::new("use for this song")).clicked() {
                let r = lyrics::save_for(&song, &lyrics::to_ttml(&self.tools.maker.lines()));
                if r.is_ok() {
                    self.tools.maker.finished();
                }
                match r {
                    Ok(()) if ["ttml", "lrc"].iter().any(|e| std::path::Path::new(&song).with_extension(e).exists()) => {
                        self.say("saved, but the lyrics file next to the song still wins. use 'save next to the song' to replace it")
                    }
                    Ok(()) => self.say("these are now the song's lyrics"),
                    Err(e) => self.say(format!("could not save: {e}")),
                }
                if self.maker_playing() {
                    self.reload_lyrics();
                }
            }
            let beside = std::path::Path::new(&song).with_extension("ttml");
            let label = if beside.exists() { "replace the .ttml next to the song" } else { "save next to the song" };
            if ui.add_enabled(has && local, egui::Button::new(label)).clicked() {
                match std::fs::write(&beside, lyrics::to_ttml(&self.tools.maker.lines())) {
                    Ok(()) => {
                        self.tools.maker.finished();
                        self.say(format!("saved {}", beside.display()));
                    }
                    Err(e) => self.say(format!("could not save: {e}")),
                }
                if self.maker_playing() {
                    self.reload_lyrics();
                }
            }
        });
        ui.label(RichText::new("unfinished work is kept for each song").small().color(muted));

        // remember where the work is, so it can be offered again after a restart
        if !ui.input(|i| i.pointer.any_down()) {
            let now = self.tools.maker.draft();
            if now != self.tools.maker.kept && (!now.script.trim().is_empty() || !self.tools.maker.segs.is_empty()) {
                crate::config::save(MAKER_DRAFT, &now);
                self.tools.maker.kept = now;
            }
        }

        // keep a draft, once the mouse is let go
        if self.tools.maker.dirty && !ui.input(|i| i.pointer.any_down()) {
            self.tools.maker.dirty = false;
            let p = lyrics::draft_path(&self.tools.maker.song);
            if self.tools.maker.segs.is_empty() {
                let _ = std::fs::remove_file(p);
            } else if let Err(e) = std::fs::write(p, lyrics::to_ttml(&self.tools.maker.lines())) {
                self.say(format!("could not keep the draft: {e}"));
            }
        }
    }

    fn maker_words(&mut self, ui: &mut egui::Ui, toks: &[Token]) {
        let (muted, accent, surface, text) = (c(self.ui.muted), self.accent_c(), c(self.ui.surface), c(self.ui.text));
        let m = &mut self.tools.maker;
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (down, shift) = ui.input(|i| (i.pointer.primary_down(), i.modifiers.shift));
        if !down {
            m.word_drag = false;
        }
        let used = |i: usize| m.segs.iter().any(|s| s.src.map(|(a, b)| i >= a && i <= b).unwrap_or(false));
        let used: Vec<bool> = (0..toks.len()).map(used).collect();
        egui::ScrollArea::vertical().id_salt("maker_words").max_height(150.0).show(ui, |ui| {
            let mut i = 0;
            let mut number = 1;
            while i < toks.len() {
                let row = toks[i].row;
                let last = toks.iter().rposition(|t| t.row == row).unwrap_or(i);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if ui.small_button(number.to_string()).clicked() {
                        m.words = Some((i, last));
                    }
                    ui.add_space(8.0);
                    for k in i..=last {
                        let t = &toks[k];
                        let on = m.words.map(|(a, b)| k >= a.min(b) && k <= a.max(b)).unwrap_or(false);
                        let col = if on { text } else if used[k] { muted.gamma_multiply(0.6) } else { text };
                        let galley = ui.painter().layout_no_wrap(t.text.trim_end().to_string(), FontId::proportional(16.0), col);
                        let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(8.0, 6.0), Sense::click_and_drag());
                        if on {
                            ui.painter().rect_filled(rect, 4.0, accent.linear_multiply(0.45));
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, surface);
                        }
                        ui.painter().galley(rect.min + vec2(4.0, 3.0), galley, col);
                        if resp.drag_started() || resp.clicked() {
                            m.words = match m.words {
                                Some((a, _)) if shift => Some((a, k)),
                                _ => Some((k, k)),
                            };
                            m.word_drag = resp.drag_started();
                        }
                        if m.word_drag && pointer.map(|p| rect.contains(p)).unwrap_or(false) {
                            if let Some((a, _)) = m.words {
                                m.words = Some((a, k));
                            }
                        }
                        // a gap between words, none between syllables
                        if t.text.ends_with(' ') {
                            ui.add_space(4.0);
                        }
                    }
                });
                i = last + 1;
                number += 1;
            }
        });
    }

    fn maker_transport(&mut self, ui: &mut egui::Ui, pos: f32, dur: f32, playing_here: bool) {
        ui.horizontal(|ui| {
            let label = if playing_here && !self.paused { "pause" } else { "play" };
            if ui.button(label).clicked() {
                self.tools.maker.stop_at = None;
                if playing_here {
                    self.tools.maker.follow = true;
                    self.toggle_pause();
                } else {
                    let from = self.tools.maker.start.unwrap_or(0.0);
                    self.maker_play_from(from);
                }
            }
            if ui.button("-2s").clicked() && playing_here {
                self.seek((pos - 2.0).max(0.0));
            }
            if ui.button("+2s").clicked() && playing_here {
                self.seek((pos + 2.0).min(dur));
            }
            if ui.add_enabled(playing_here, egui::Button::new("mark start (I)")).clicked() {
                self.tools.maker.start = Some(pos);
                if self.tools.maker.end.map(|e| e <= pos).unwrap_or(false) {
                    self.tools.maker.end = None;
                }
            }
            let can_end = playing_here && self.tools.maker.start.map(|s| pos > s).unwrap_or(false);
            if ui.add_enabled(can_end, egui::Button::new("mark end (O)")).clicked() {
                self.tools.maker.end = Some(pos);
            }
            let range = self.tools.maker.start.zip(self.tools.maker.end);
            if ui.add_enabled(range.is_some(), egui::Button::new("play selection")).clicked() {
                if let Some((a, b)) = range {
                    self.maker_play_from(a);
                    self.tools.maker.stop_at = Some(b);
                }
            }
            ui.checkbox(&mut self.tools.maker.follow, "follow");
            ui.label(RichText::new(stamp(pos)).monospace());
        });
    }

    fn maker_timeline(&mut self, ui: &mut egui::Ui, pos: f32, dur: f32, playing_here: bool) {
        let (muted, accent, surface, text) = (c(self.ui.muted), self.accent_c(), c(self.ui.surface), c(self.ui.text));
        let paused = self.paused;
        let width = ui.available_width().max(200.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 130.0), Sense::click_and_drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::Crosshair);
        let m = &mut self.tools.maker;
        m.view_len = m.view_len.clamp(3.0, dur.max(3.0));

        // wheel scrolls, ctrl + wheel (or pinch) zooms around the mouse
        if let Some(p) = resp.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            if zoom != 1.0 {
                let f = (p.x - rect.left()) / rect.width();
                let at = m.view_start + f * m.view_len;
                m.view_len = (m.view_len / zoom).clamp(3.0, dur.max(3.0));
                m.view_start = at - f * m.view_len;
            }
            let d = scroll.x + scroll.y;
            if d != 0.0 {
                m.view_start -= d / rect.width() * m.view_len;
                m.follow = false;
            }
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
        if m.follow && playing_here && !paused && m.drag == Drag::None && (pos < m.view_start || pos > m.view_start + m.view_len * 0.85) {
            m.view_start = pos - m.view_len * 0.15;
        }
        m.view_start = m.view_start.min(dur - m.view_len).max(0.0);
        let (vs, vl) = (m.view_start, m.view_len);
        let x = |t: f32| rect.left() + (t - vs) / vl * rect.width();
        let time = |px: f32| (vs + (px - rect.left()) / rect.width() * vl).clamp(0.0, dur);

        let ruler_bottom = rect.top() + 24.0;
        let lane = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 46.0), pos2(rect.right(), rect.bottom() - 6.0));
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, surface);
        p.line_segment([pos2(rect.left(), ruler_bottom), pos2(rect.right(), ruler_bottom)], Stroke::new(1.0_f32, muted.gamma_multiply(0.5)));
        let step = if vl <= 10.0 { 1.0 } else if vl <= 30.0 { 2.0 } else if vl <= 90.0 { 10.0 } else { 30.0 };
        let mut t = (vs / step).ceil() * step;
        while t <= vs + vl {
            p.line_segment([pos2(x(t), ruler_bottom - 6.0), pos2(x(t), rect.bottom())], Stroke::new(1.0_f32, muted.gamma_multiply(0.25)));
            p.text(pos2(x(t) + 3.0, rect.top() + 4.0), Align2::LEFT_TOP, format!("{}:{:02}", t as u32 / 60, t as u32 % 60), FontId::proportional(11.0), muted);
            t += step;
        }

        // the marked stretch
        if let Some(a) = m.start {
            let b = m.end.unwrap_or(if playing_here { pos.max(a) } else { a });
            p.rect_filled(Rect::from_min_max(pos2(x(a), ruler_bottom), pos2(x(b), lane.top() - 4.0)), 0.0, accent.linear_multiply(0.3));
            for t in [Some(a), m.end].into_iter().flatten() {
                p.line_segment([pos2(x(t), ruler_bottom), pos2(x(t), lane.top() - 4.0)], Stroke::new(3.0_f32, accent));
            }
        }

        // segments
        for (i, s) in m.segs.iter().enumerate() {
            let r = Rect::from_min_max(pos2(x(s.line.t), lane.top()), pos2(x(s.line.end).max(x(s.line.t) + 3.0), lane.bottom()));
            if !r.intersects(rect) {
                continue;
            }
            let on = m.selected == Some(i);
            p.rect_filled(r, 4.0, accent.linear_multiply(if on { 0.7 } else { 0.3 }));
            p.rect_stroke(r, 4.0, Stroke::new(if on { 2.0_f32 } else { 1.0 }, accent));
            p.with_clip_rect(r.intersect(rect)).text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, &s.line.text, FontId::proportional(13.0), text);
        }
        if playing_here {
            p.line_segment([pos2(x(pos), rect.top()), pos2(x(pos), rect.bottom())], Stroke::new(2.0_f32, Color32::WHITE));
        }

        // what is under the mouse
        let hit = |at: egui::Pos2, m: &MakerState| -> Drag {
            if at.y < ruler_bottom {
                return Drag::Seek;
            }
            if at.y >= lane.top() {
                for (i, s) in m.segs.iter().enumerate().rev() {
                    let (a, b) = (x(s.line.t), x(s.line.end));
                    if (at.x - a).abs() <= 6.0 {
                        return Drag::Left(i);
                    }
                    if (at.x - b).abs() <= 6.0 {
                        return Drag::Right(i);
                    }
                    if at.x > a && at.x < b {
                        return Drag::Move(i, time(at.x) - s.line.t);
                    }
                }
            } else if m.start.map(|a| (at.x - x(a)).abs() <= 7.0).unwrap_or(false) {
                return Drag::RangeStart;
            } else if m.end.map(|b| (at.x - x(b)).abs() <= 7.0).unwrap_or(false) {
                return Drag::RangeEnd;
            }
            Drag::NewRange(time(at.x))
        };
        if let Some(at) = resp.hover_pos() {
            match hit(at, m) {
                Drag::Left(_) | Drag::Right(_) | Drag::RangeStart | Drag::RangeEnd => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
                Drag::Move(..) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                Drag::Seek => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
                _ => {}
            }
        }

        let mut seek = None;
        if resp.drag_started() {
            // where the button went down, not where the drag was noticed
            if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                m.drag = hit(at, m);
                match m.drag {
                    Drag::Move(i, _) | Drag::Left(i) | Drag::Right(i) => {
                        m.remember();
                        m.select(Some(i));
                    }
                    Drag::NewRange(a) => {
                        m.start = Some(a);
                        m.end = Some(a);
                    }
                    _ => {}
                }
            }
        }
        if resp.dragged() {
            if let Some(at) = resp.interact_pointer_pos() {
                let t = time(at.x);
                match m.drag {
                    Drag::NewRange(a) => {
                        m.start = Some(a.min(t));
                        m.end = Some(a.max(t));
                    }
                    Drag::RangeStart => m.start = Some(t.min(m.end.map(|e| e - 0.05).unwrap_or(dur))),
                    Drag::RangeEnd => m.end = Some(t.max(m.start.map(|s| s + 0.05).unwrap_or(0.0))),
                    Drag::Move(i, off) => {
                        if let Some(s) = m.segs.get_mut(i) {
                            let len = s.line.end - s.line.t;
                            let a = (t - off).clamp(0.0, (dur - len).max(0.0));
                            retime(&mut s.line, a, a + len);
                        }
                    }
                    Drag::Left(i) => {
                        if let Some(s) = m.segs.get_mut(i) {
                            let end = s.line.end;
                            retime(&mut s.line, t.min(end - 0.1).max(0.0), end);
                        }
                    }
                    Drag::Right(i) => {
                        if let Some(s) = m.segs.get_mut(i) {
                            let start = s.line.t;
                            retime(&mut s.line, start, t.max(start + 0.1));
                        }
                    }
                    Drag::Seek => seek = Some(t),
                    Drag::None => {}
                }
            }
        }
        if resp.drag_stopped() {
            m.drag = Drag::None;
            m.sort();
        }
        if resp.clicked() {
            if let Some(at) = resp.interact_pointer_pos() {
                match hit(at, m) {
                    Drag::Move(i, _) | Drag::Left(i) | Drag::Right(i) => {
                        m.select(Some(i));
                        m.start = m.segs.get(i).map(|s| s.line.t);
                        m.end = m.segs.get(i).map(|s| s.line.end);
                    }
                    _ => seek = Some(time(at.x)),
                }
            }
        }
        if let Some(t) = seek {
            self.tools.maker.stop_at = None;
            if playing_here {
                self.seek(t);
            } else {
                self.maker_play_from(t);
            }
        }
        ui.label(RichText::new("scroll to move, ctrl+scroll to zoom, click to jump, drag segments or their edges").small().color(muted));
    }

    /// Gives the next word of the selected segment the current time.
    fn maker_tap(&mut self, pos: f32) {
        let m = &mut self.tools.maker;
        let (Some(i), Some(k)) = (m.selected, m.tap) else { return };
        if k == 0 {
            m.remember();
        }
        let Some(s) = m.segs.get_mut(i) else { return };
        let n = s.line.words.len();
        if k >= n {
            return;
        }
        if k == 0 {
            s.line.t = pos;
        } else {
            s.line.words[k - 1].end = pos.max(s.line.words[k - 1].t + 0.02);
        }
        s.line.words[k].t = pos;
        s.line.words[k].end = pos + 0.3;
        // words not tapped yet stay after this one
        let mut t = s.line.words[k].end;
        for w in s.line.words.iter_mut().skip(k + 1) {
            w.t = t;
            t += 0.3;
            w.end = t;
        }
        s.line.end = s.line.words[n - 1].end;
        m.tap = if k + 1 < n { Some(k + 1) } else { None };
        m.dirty = true;
    }

    /// Fine tuning of the selected segment.
    fn maker_segment(&mut self, ui: &mut egui::Ui, pos: f32, playing_here: bool) {
        let (muted, accent, surface, text) = (c(self.ui.muted), self.accent_c(), c(self.ui.surface), c(self.ui.text));
        let Some(i) = self.tools.maker.selected.filter(|&i| i < self.tools.maker.segs.len()) else { return };
        ui.add_space(8.0);
        ui.label(RichText::new("selected segment: drag the dividers to time each word").color(muted));

        // one box per word, as wide as it lasts
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(200.0), 44.0), Sense::hover());
        let m = &mut self.tools.maker;
        let (a, b) = (m.segs[i].line.t, m.segs[i].line.end);
        let len = (b - a).max(0.05);
        let x = |t: f32| rect.left() + (t - a) / len * rect.width();
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, surface);
        for (k, w) in m.segs[i].line.words.iter().enumerate() {
            let r = Rect::from_min_max(pos2(x(w.t), rect.top()), pos2(x(w.end), rect.bottom())).shrink2(vec2(1.0, 3.0));
            let lit = playing_here && pos >= w.t && pos < w.end;
            p.rect_filled(r, 4.0, accent.linear_multiply(if lit { 0.8 } else if m.tap == Some(k) { 0.55 } else { 0.25 }));
            p.with_clip_rect(r.intersect(rect)).text(r.center(), Align2::CENTER_CENTER, w.text.trim_end(), FontId::proportional(14.0), text);
        }
        let n = m.segs[i].line.words.len();
        for k in 1..n {
            let at = x(m.segs[i].line.words[k].t);
            let handle = Rect::from_center_size(pos2(at, rect.center().y), vec2(10.0, rect.height()));
            let resp = ui.interact(handle, Id::new(("word_edge", k)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            p.line_segment([pos2(at, rect.top()), pos2(at, rect.bottom())], Stroke::new(2.0_f32, text));
            if resp.drag_started() {
                m.remember();
            }
            if resp.dragged() {
                if let Some(ptr) = resp.interact_pointer_pos() {
                    let lo = m.segs[i].line.words[k - 1].t + 0.02;
                    let hi = m.segs[i].line.words[k].end - 0.02;
                    let t = (a + (ptr.x - rect.left()) / rect.width() * len).clamp(lo, hi.max(lo));
                    m.segs[i].line.words[k - 1].end = t;
                    m.segs[i].line.words[k].t = t;
                    m.dirty = true;
                }
            }
        }

        let mut play = false;
        let mut tap_start = false;
        let mut tap_now = false;
        ui.horizontal_wrapped(|ui| {
            let m = &mut self.tools.maker;
            let (mut a, mut b) = (m.segs[i].line.t, m.segs[i].line.end);
            ui.label("begins");
            let ra = ui.add(egui::DragValue::new(&mut a).speed(0.01).suffix("s").max_decimals(2));
            ui.label("ends");
            let rb = ui.add(egui::DragValue::new(&mut b).speed(0.01).suffix("s").max_decimals(2));
            if ra.drag_started() || ra.gained_focus() || rb.drag_started() || rb.gained_focus() {
                m.remember();
            }
            if ra.changed() || rb.changed() {
                let a = a.max(0.0);
                retime(&mut m.segs[i].line, a, b.max(a + 0.1));
                m.dirty = true;
            }
            play = ui.button("play it").clicked();
            match m.tap {
                None => tap_start = ui.button("tap the words in").on_hover_text("plays the segment; press T as each word starts").clicked(),
                Some(_) => tap_now = ui.button(RichText::new("tap (T)").strong()).clicked(),
            }
            if ui.button("delete").clicked() {
                m.remember();
                m.segs.remove(i);
                m.select(None);
            }
        });
        if tap_now && playing_here {
            self.maker_tap(pos);
        }
        // deleted just now
        if self.tools.maker.selected != Some(i) {
            return;
        }
        ui.horizontal(|ui| {
            let m = &mut self.tools.maker;
            ui.label("words");
            let r = ui.add(egui::TextEdit::singleline(&mut m.segment_text).desired_width(360.0));
            if r.gained_focus() {
                m.remember();
            }
            if r.changed() {
                let texts: Vec<String> = tokens(&m.segment_text).into_iter().map(|t| t.text).collect();
                if !texts.is_empty() {
                    let (a, b) = (m.segs[i].line.t, m.segs[i].line.end);
                    m.segs[i].line = make_line(&texts, a, b);
                    m.dirty = true;
                }
            }
        });
        let (a, b) = (self.tools.maker.segs[i].line.t, self.tools.maker.segs[i].line.end);
        if tap_start {
            self.tools.maker.tap = Some(0);
            self.tools.maker.stop_at = None;
            self.maker_play_from(a - 1.0);
        }
        if play {
            self.maker_play_from(a);
            self.tools.maker.stop_at = Some(b);
        }
    }
}
