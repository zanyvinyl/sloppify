use crate::app::{run, App, MetaWin};
use crate::config;
use crate::dialog::Kind;
use crate::lastfm;
use crate::library::{self, TagEdit, Track};
use eframe::egui;

pub(super) fn normalize_cover(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width().max(img.height()) > 1400 { img.thumbnail(1400, 1400) } else { img };
    let mut out = std::io::Cursor::new(Vec::new());
    img.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

impl App {
    pub fn open_meta_win(&mut self, idx: &[usize]) {
        let tracks: Vec<&Track> = idx.iter().filter_map(|&i| self.library.get(i)).collect();
        if tracks.is_empty() {
            return;
        }
        let get = |f: &dyn Fn(&Track) -> String| -> (String, bool) {
            let first = f(tracks[0]);
            if tracks.iter().all(|t| f(t) == first) {
                (first, false)
            } else {
                (String::new(), true)
            }
        };
        let num = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        let rows = [
            get(&|t| t.title.clone()),
            get(&|t| if t.artist_raw.is_empty() { t.artist.clone() } else { t.artist_raw.clone() }),
            get(&|t| t.album.clone()),
            get(&|t| if t.album_artist_raw.is_empty() { t.album_artist.clone() } else { t.album_artist_raw.clone() }),
            get(&|t| num(t.track_no)),
            get(&|t| num(t.year)),
        ];
        let fields: [String; 6] = std::array::from_fn(|i| rows[i].0.clone());
        let mixed: [bool; 6] = std::array::from_fn(|i| rows[i].1);
        self.meta_win = Some(MetaWin {
            paths: tracks.iter().map(|t| t.path.clone()).collect(),
            orig: fields.clone(),
            fields,
            mixed,
            cover: None,
            cover_label: "unchanged".into(),
            variants: Vec::new(),
            variants_state: String::new(),
            anim: None,
        });
        // found without pressing "find other covers"
        self.start_anim_lookup();
    }

    pub fn draw_meta_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.meta_win.take() else { return };
        let single = w.paths.len() == 1;
        let lfm_url = self.cover_urls.get(&w.paths[0]).filter(|u| u.starts_with("http")).cloned();
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let mut pick_cover = false;
        let mut lfm_cover = false;
        let mut find = false;
        let mut pick_variant: Option<usize> = None;
        let mut pick_anim = false;
        egui::Window::new(format!("edit tags ({} file{})", w.paths.len(), if single { "" } else { "s" }))
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                egui::Grid::new("meta_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (i, label) in ["title", "artist", "album", "album artist", "track number", "year"].iter().enumerate() {
                        ui.label(*label);
                        let enabled = single || (i != 0 && i != 4);
                        ui.add_enabled(
                            enabled,
                            egui::TextEdit::singleline(&mut w.fields[i])
                                .hint_text(if w.mixed[i] { "(multiple values, leave empty to keep)" } else { "" })
                                .desired_width(280.0),
                        );
                        ui.end_row();
                    }
                    ui.label("cover");
                    super::centered_row(ui, |ui| {
                        if ui.button("choose image...").clicked() {
                            pick_cover = true;
                        }
                        if ui.add_enabled(lfm_url.is_some(), egui::Button::new("use last.fm cover")).clicked() {
                            lfm_cover = true;
                        }
                        ui.label(&w.cover_label);
                    });
                    ui.end_row();
                });
                if single {
                    ui.add_space(4.0);
                    super::centered_row(ui, |ui| {
                        if ui.button("find other covers").on_hover_text("shows different versions of this album's cover").clicked() {
                            find = true;
                        }
                    });
                    for m in [&w.variants_state] {
                        if !m.is_empty() {
                            ui.label(egui::RichText::new(m).small());
                        }
                    }
                    if !w.variants.is_empty() || w.anim.is_some() {
                        egui::ScrollArea::horizontal().id_salt("cover_variants").show(ui, |ui| {
                            ui.horizontal(|ui| {
                                // the animated version of the cover comes first, when the album has one
                                if let Some(ap) = &w.anim {
                                    let t = ui.ctx().input(|i| i.time);
                                    let resp = ui.add(egui::ImageButton::new((ap.anim.at(t).id(), egui::vec2(78.0, 78.0))));
                                    let tag = egui::Rect::from_min_size(resp.rect.left_bottom() - egui::vec2(-4.0, 16.0), egui::vec2(52.0, 13.0));
                                    ui.painter().rect_filled(tag, 3.0, egui::Color32::from_black_alpha(160));
                                    ui.painter().text(tag.center(), egui::Align2::CENTER_CENTER, "animated", egui::FontId::proportional(10.0), egui::Color32::WHITE);
                                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
                                    if resp
                                        .on_hover_text("animated cover (Apple Music). it plays as the background of the fullscreen player. click to use a still frame of it as the cover in the tags")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        pick_anim = true;
                                    }
                                }
                                for (i, (v, tex)) in w.variants.iter().enumerate() {
                                    let size = egui::vec2(78.0, 78.0);
                                    let resp = match tex {
                                        Some(t) => ui.add(egui::ImageButton::new((t.id(), size))),
                                        None => ui.add_sized(size, egui::Button::new("...")),
                                    };
                                    if resp.on_hover_text(&v.label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                        pick_variant = Some(i);
                                    }
                                }
                            });
                        });
                    }
                }
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("this writes to the audio files themselves. the artist is saved exactly as typed (use a comma or / between artists). an empty field removes that tag.")
                        .small(),
                );
                ui.horizontal(|ui| {
                    if ui.button("save").clicked() {
                        save = true;
                    }
                    if ui.button("cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if pick_cover {
            self.pick_then(Kind::Image, |a, p| {
                match std::fs::read(&p).ok().and_then(|b| normalize_cover(&b)) {
                    Some(bytes) => {
                        if let Some(w) = a.meta_win.as_mut() {
                            w.cover = Some(bytes);
                            w.cover_label = "new image chosen".into();
                        }
                    }
                    None => a.say("could not read that image"),
                }
            });
        }
        if lfm_cover {
            if let Some(url) = lfm_url {
                let (tx, ctx2) = (self.tx.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let bytes = lastfm::download(&url).and_then(|b| normalize_cover(&b));
                    run(&tx, &ctx2, move |a| match bytes {
                        Some(b) => {
                            if let Some(w) = a.meta_win.as_mut() {
                                w.cover = Some(b);
                                w.cover_label = "last.fm cover".into();
                            }
                        }
                        None => a.say("could not download the last.fm cover"),
                    });
                });
            }
        }
        if save {
            self.apply_meta(w);
        } else if open && !cancel {
            self.meta_win = Some(w);
            if find {
                self.find_variants();
            }
            if let Some(i) = pick_variant {
                self.pick_variant(i);
            }
            if pick_anim {
                self.pick_anim_still();
            }
        }
    }

    /// Looks up the animated version of the cover (artwork.m8tec.top) on its own thread; it can take longer.
    pub fn start_anim_lookup(&mut self) {
        let Some(w) = self.meta_win.as_mut() else { return };
        w.anim = None;
        let (title, artist, album) = (w.fields[0].clone(), w.fields[1].clone(), w.fields[2].clone());
        let key = w.paths[0].clone();
            let (a2, al2, ti2, key2) = (artist.clone(), album.clone(), title.clone(), key.clone());
            let (tx2, ctx2) = (self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let found = crate::animcover::lookup(&a2, &al2, &ti2).and_then(|i| crate::animcover::ensure_file(&a2, &al2, &i));
                let frames = found.as_ref().map(|f| crate::animcover::preview(&f.file, 120)).unwrap_or_default();
                run(&tx2, &ctx2, move |a| {
                    let Some(f) = found else { return };
                    if frames.is_empty() || !a.meta_win.as_ref().map(|w| w.paths[0] == key2).unwrap_or(false) {
                        return;
                    }
                    let n = frames.len();
                    let tex: Vec<egui::TextureHandle> = frames
                        .into_iter()
                        .enumerate()
                        .map(|(i, img)| a.ctx.load_texture(format!("animcover_prev:{i}"), img, egui::TextureOptions::LINEAR))
                        .collect();
                    let anim = crate::gfx::Anim { frames: tex, delays: vec![0.1; n], total: 0.1 * n as f32, size: [120, 120] };
                    if let Some(w) = a.meta_win.as_mut() {
                        w.anim = Some(crate::app::AnimPreview { file: f.file, anim });
                    }
                });
            });
    }

    /// Looks for other versions of the cover of the song in the tag editor.
    fn find_variants(&mut self) {
        let Some(w) = self.meta_win.as_mut() else { return };
        w.variants.clear();
        w.anim = None;
        w.variants_state = "searching...".into();
        let (title, artist, album) = (w.fields[0].clone(), w.fields[1].clone(), w.fields[2].clone());
        let key = w.paths[0].clone();
        self.start_anim_lookup();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let list = crate::coverfind::search(&artist, &album, &title);
            run(&tx, &ctx, move |a| {
                let Some(w) = a.meta_win.as_mut() else { return };
                if w.paths[0] != key {
                    return;
                }
                w.variants_state = if list.is_empty() { "no covers found".into() } else { format!("{} covers found: click one to use it", list.len()) };
                w.variants = list.iter().cloned().map(|v| (v, None)).collect();
                for (i, v) in list.iter().enumerate().take(16) {
                    let (tx, ctx, url) = (a.tx.clone(), a.ctx.clone(), v.thumb.clone());
                    std::thread::spawn(move || {
                        let img = lastfm::download(&url).and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                            let i = i.thumbnail(160, 160).to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                        });
                        run(&tx, &ctx, move |a| {
                            let Some(img) = img else { return };
                            let tex = a.ctx.load_texture(format!("variant:{i}"), img, egui::TextureOptions::LINEAR);
                            if let Some(w) = a.meta_win.as_mut() {
                                if w.variants.get(i).map(|x| x.0.thumb == url).unwrap_or(false) {
                                    w.variants[i].1 = Some(tex);
                                }
                            }
                        });
                    });
                }
            });
        });
    }

    /// Uses one still picture of the animated cover as the cover that is written into the tags.
    fn pick_anim_still(&mut self) {
        self.set_anim_pref(true);
        let Some(file) = self.meta_win.as_ref().and_then(|w| w.anim.as_ref().map(|a| a.file.clone())) else { return };
        if let Some(w) = self.meta_win.as_mut() {
            w.cover_label = "getting a frame...".into();
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let bytes = crate::animcover::still(&file).and_then(|b| normalize_cover(&b));
            run(&tx, &ctx, move |a| {
                let Some(w) = a.meta_win.as_mut() else { return };
                match bytes {
                    Some(b) => {
                        w.cover = Some(b);
                        w.cover_label = "still frame of the animated cover".into();
                    }
                    None => w.cover_label = "could not get a frame (ffmpeg is needed)".into(),
                }
            });
        });
    }

    /// remembers whether this album should use its animated cover (fullscreen background) or the still one
    fn set_anim_pref(&mut self, animated: bool) {
        let Some(w) = self.meta_win.as_ref() else { return };
        if w.anim.is_none() {
            return;
        }
        let id = crate::animcover::album_id(&w.fields[1], &w.fields[2]);
        self.settings.anim_pref.insert(id, animated);
        self.settings_dirty = true;
    }

    fn pick_variant(&mut self, i: usize) {
        self.set_anim_pref(false);
        let Some(v) = self.meta_win.as_ref().and_then(|w| w.variants.get(i)).map(|x| x.0.clone()) else { return };
        if let Some(w) = self.meta_win.as_mut() {
            w.cover_label = "downloading...".into();
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let bytes = lastfm::download(&v.full).and_then(|b| normalize_cover(&b));
            run(&tx, &ctx, move |a| {
                let Some(w) = a.meta_win.as_mut() else { return };
                match bytes {
                    Some(b) => {
                        w.cover = Some(b);
                        w.cover_label = format!("picked: {}", v.label);
                    }
                    None => w.cover_label = "could not download that cover".into(),
                }
            });
        });
    }

    fn apply_meta(&mut self, w: MetaWin) {
        let single = w.paths.len() == 1;
        let ch = |i: usize| -> Option<String> {
            if w.fields[i] != w.orig[i] { Some(w.fields[i].trim().to_string()) } else { None }
        };
        let edit = TagEdit {
            title: if single { ch(0) } else { None },
            artist: ch(1),
            album: ch(2),
            album_artist: ch(3),
            track: if single { ch(4).map(|s| s.parse().unwrap_or(0)) } else { None },
            year: ch(5).map(|s| s.parse().unwrap_or(0)),
            cover: w.cover.clone(),
        };
        let paths = w.paths.clone();
        self.say(format!("writing tags to {} file(s)...", paths.len()));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut errs = Vec::new();
            for p in &paths {
                if let Err(e) = library::write_tags(p, &edit) {
                    errs.push(format!("{}: {e}", std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                }
            }
            run(&tx, &ctx, move |a| {
                for p in &paths {
                    if let Some(mut t) = library::read_one(p) {
                        t.apply_fix(a.settings.split_artists, &a.settings.artist_keep);
                        if let Some(i) = a.by_path.get(p).copied() {
                            a.library[i] = t;
                        }
                    }
                }
                a.rebuild_index();
                config::save("library.json", &a.library);
                let keys: Vec<String> = a.art.keys().filter(|k| k.starts_with("album:")).cloned().collect();
                for k in keys {
                    a.art.remove(&k);
                    a.art_pending.remove(&k);
                }
                a.retry_missing_art();
                if let Some(cur) = a.queue.current.clone() {
                    if paths.contains(&cur.path) {
                        if let Some(&i) = a.by_path.get(&cur.path) {
                            a.queue.current = Some(a.library[i].clone());
                        }
                        a.sync_media();
                        a.sync_discord();
                    }
                }
                if errs.is_empty() {
                    a.say(format!("saved tags for {} file(s)", paths.len()));
                } else {
                    a.say(format!("some files failed: {}", errs.join("; ")));
                }
            });
        });
    }
}
