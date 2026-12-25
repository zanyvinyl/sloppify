use crate::config::{self, Repeat, Settings, Sticker, UiProfile};
use crate::dialog;
use crate::discord::{Discord, Presence};
use crate::engine::Engine;
use crate::gfx::{self, Anim, Fx};
use crate::lastfm::{self, Creds, Match, MatchEntry, Recent, ScrobbleEntry, Top, UserInfo};
use crate::library::{self, Track};
use crate::lyrics::{self, Lyrics};
use crate::playlists::{Playlist, Playlists};
use crate::queue::Queue;
use crate::theme;
use crate::analysis;
use eframe::egui;
use rand::Rng;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, SeekDirection,
};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn fmt_time(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub enum Msg {
    ScanProgress(usize),
    ScanDone(Vec<Track>),
    Cover(String, Option<egui::ColorImage>, bool),
    CoverFile(String, String),
    CoverUrl(String, String),
    Lyrics(String, Option<Lyrics>),
    Matched(String, Option<MatchEntry>),
    Results(Vec<Match>),
    Art(String, Option<egui::ColorImage>),
    Status(String),
    Media(MediaControlEvent),
    Run(Box<dyn FnOnce(&mut App) + Send>),
}

pub enum ArtSrc {
    Audio(String),
    Image(String),
    Url(String),
}

pub struct ArtJob {
    pub key: String,
    pub src: ArtSrc,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Home,
    Songs,
    Albums,
    Artists,
    Liked,
    Playlist(usize),
    Album(String),
    Artist(String),
    Settings,
    Profile,
    Tools,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Default,
    Title,
    Artist,
    Album,
    Duration,
    Recent,
}

impl Sort {
    pub const ALL: [Sort; 6] = [
        Sort::Default,
        Sort::Title,
        Sort::Artist,
        Sort::Album,
        Sort::Duration,
        Sort::Recent,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Default => "default",
            Sort::Title => "title",
            Sort::Artist => "artist",
            Sort::Album => "album",
            Sort::Duration => "duration",
            Sort::Recent => "recently added",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum RightTab {
    Queue,
    Lyrics,
    Info,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Region {
    Global,
    Background,
    Stickers,
    TopBar,
    Sidebar,
    PlayerBar,
    SeekBar,
    RightPanel,
    QueuePanel,
    LyricsPanel,
    InfoPanel,
    Main,
    Icon(String),
    /// every icon in one place
    AllIcons,
    /// the fullscreen player has its own set of regions (edit mode edits its separate layout)
    FsGlobal,
    FsBackground,
    FsCover,
    FsText,
    FsLyrics,
    FsBar,
}

#[derive(Clone)]
pub struct DragRows(pub Vec<usize>);

/// A panel (0 queue, 1 lyrics, 2 info) or tab being dragged to a new place.
#[derive(Clone, Copy)]
pub struct PanelDrag(pub usize);

#[derive(Clone, Copy)]
pub struct QDrag {
    pub user: bool,
    pub idx: usize,
    /// how many neighbouring songs move together (a group moves as one block)
    pub count: usize,
}

pub struct AlbumInfo {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub count: usize,
    pub first_path: String,
}

pub struct ArtistInfo {
    pub name: String,
    pub count: usize,
}

pub struct MatchWin {
    pub path: String,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub results: Vec<Match>,
    pub searching: bool,
}

#[derive(Default)]
pub struct MetaWin {
    pub paths: Vec<String>,
    pub fields: [String; 6],
    pub orig: [String; 6],
    pub mixed: [bool; 6],
    pub cover: Option<Vec<u8>>,
    pub cover_label: String,
    /// other versions of the cover found online, with their small pictures once loaded
    pub variants: Vec<(crate::coverfind::Variant, Option<egui::TextureHandle>)>,
    /// "" = not searched, "searching", or a message
    pub variants_state: String,
    /// the animated version of the cover (artwork.m8tec.top), when there is one
    pub anim: Option<AnimPreview>,
}

/// A small looping preview of an animated album cover, shown next to the other covers in the tag editor.
pub struct AnimPreview {
    pub file: std::path::PathBuf,
    pub anim: Anim,
}

pub struct AudioFeat {
    pub wave: Vec<f32>,
    pub bands: Vec<f32>,
}

impl Default for AudioFeat {
    fn default() -> Self {
        Self { wave: vec![0.0; 256], bands: vec![0.0; analysis::BANDS] }
    }
}

#[derive(Default)]
pub struct ProfileData {
    pub info: Option<UserInfo>,
    pub recent: Vec<Recent>,
    pub recent_page: u32,
    pub recent_pages: u32,
    pub recent_total: u64,
    pub top_artists: Vec<Top>,
    pub top_tracks: Vec<Top>,
    pub top_albums: Vec<Top>,
    pub loading: bool,
    pub error: String,
    pub loaded_for: String,
}

pub enum Act {
    PlayList(Vec<usize>, usize),
    ShufflePlay(Vec<usize>),
    PlayNext(Vec<usize>),
    Enqueue(Vec<usize>),
    Like(Vec<usize>),
    AddToPlaylist(usize, Vec<usize>),
    RemoveFromPlaylist(usize, Vec<usize>),
    MoveInPlaylist(usize, usize, isize),
    Group(Vec<usize>),
    Ungroup(Vec<usize>),
    ToggleSpin(Vec<usize>),
    TogglePrivate(Vec<usize>),
    /// colour of the line of group number `usize` (None = automatic)
    GroupColor(usize, Option<[u8; 3]>),
    OpenMatch(usize),
    Info(String),
    Share(String),
    /// copy songs from the server into the first music folder
    SaveRemote(Vec<usize>),
    EditMeta(Vec<usize>),
    RenamePlaylist(usize),
    DeletePlaylist(usize),
    PlaylistImage(usize),
    ClearPlaylistImage(usize),
    Goto(View),
    Select { vi: usize, ctrl: bool, shift: bool },
}

pub struct App {
    pub ctx: egui::Context,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub art_tx: Sender<ArtJob>,

    pub settings: Settings,
    pub settings_dirty: bool,
    pub profiles: Vec<UiProfile>,
    pub ui: UiProfile,
    pub profile_name: String,
    pub theme_dirty: bool,
    pub profiles_dirty: bool,
    pub last_save: Instant,
    pub last_session_save: Instant,
    pub force_panel_width: bool,
    /// `force_panel_width` as it was when this frame started
    pub panel_width_forced: bool,
    /// the volume to go back to after muting
    pub unmute_volume: f32,
    pub fonts: Vec<(String, String)>,
    pub font_filter: String,
    pub applied_font: String,

    pub library: Vec<Track>,
    pub by_path: HashMap<String, usize>,
    pub albums: Vec<AlbumInfo>,
    pub artists: Vec<ArtistInfo>,
    pub scanning: bool,
    pub scan_count: usize,

    pub playlists: Playlists,
    pub playlists_dirty: bool,
    pub new_playlist: Option<String>,
    /// (playlist, the name being typed)
    pub rename_playlist: Option<(usize, String)>,
    pub playlist_rects: Vec<(usize, egui::Rect)>,
    pub groups: Vec<Vec<String>>,
    pub flags: config::SongFlags,
    pub flags_dirty: bool,
    pub selected: BTreeSet<usize>,
    pub sel_anchor: Option<usize>,

    pub queue: Queue,
    pub player: Option<Engine>,
    pub paused: bool,
    pub last_tick: Instant,
    pub played: f32,
    pub scrobbled: bool,
    /// whether this listen has been added to the play count
    pub counted: bool,
    /// how often each song (by path) has been listened to
    pub plays: HashMap<String, config::PlayStat>,
    pub song_info: Option<crate::ui::SongInfo>,
    pub share: Option<crate::ui::Share>,
    /// waveforms of recently played songs (empty while one is being worked out)
    pub waves: HashMap<String, Arc<Vec<f32>>>,
    pub started_unix: i64,
    pub seeking: Option<f32>,

    pub matches: HashMap<String, MatchEntry>,
    pub pending: Vec<ScrobbleEntry>,
    pub cover_urls: HashMap<String, String>,
    pub match_win: Option<MatchWin>,
    pub meta_win: Option<MetaWin>,
    pub tools: crate::ui::ToolsState,
    pub keep_text: String,
    pub lastfm_token: Option<String>,

    pub cover: Option<egui::TextureHandle>,
    /// the full cover picture (for the album-cover background) and a counter that changes with every cover
    pub cover_image: Option<egui::ColorImage>,
    pub cover_gen: u64,
    pub last_view: View,
    /// colour of the cover-following glows: moves smoothly to each new cover
    pub glow_cur: [f32; 3],
    pub glow_tex: HashMap<String, Option<(egui::TextureHandle, egui::Vec2)>>,
    /// the colours the user picked for entries that currently follow the cover
    pub color_base: std::collections::BTreeMap<String, [u8; 3]>,
    pub view_t0: f64,
    pub cover_bg: Option<(String, egui::TextureHandle)>,
    pub cover_color: Option<[u8; 3]>,
    /// dominant colour of every cover seen so far, keyed like `art`
    pub art_color: HashMap<String, [u8; 3]>,
    /// current rotation of the player-bar cover (radians)
    pub bar_cover_angle: f32,
    pub cover_file: Option<String>,
    pub cover_remote: bool,
    pub lyrics: Option<Lyrics>,
    pub lyrics_loading: bool,
    pub last_lyric: Option<usize>,

    pub art: HashMap<String, egui::TextureHandle>,
    pub art_pending: HashSet<String>,
    /// album pictures: how many of the album's songs were already tried
    art_tries: HashMap<String, usize>,
    pub anims: HashMap<String, Anim>,
    pub anim_pending: HashSet<String>,
    pub server: Option<crate::server::Server>,
    pub server_shared: Arc<Mutex<crate::server::Shared>>,
    pub remote: Vec<crate::remote::RemoteTrack>,
    pub remote_lists: Vec<crate::remote::RemoteList>,
    pub remote_dl: HashSet<String>,
    pub server_ip: Option<String>,
    pub server_ip_shown: bool,
    /// songs skipped in a row because they could not be fetched
    pub skip_chain: u8,
    pub bg_key: String,
    pub logo: Option<egui::TextureHandle>,

    pub view: View,
    pub search: String,
    /// the search box in the top bar (all songs) and whether its result list is showing
    pub global_search: String,
    pub global_open: bool,
    pub sort: Sort,
    pub visible: Vec<usize>,
    pub vis_stamp: Option<(View, String, Sort, u64)>,
    pub data_version: u64,
    pub right_tab: RightTab,
    pub right_open: bool,
    pub dropped: Vec<String>,

    pub edit_mode: bool,
    pub resume: crate::ui::Resume,
    pub edit_target: Region,
    pub regions: Vec<(Region, egui::Rect)>,
    pub sticker_rects: Vec<(u64, egui::Rect)>,
    pub sticker_sizes: HashMap<u64, egui::Vec2>,
    pub anchor_rects: HashMap<String, egui::Rect>,
    pub springs: HashMap<u64, (f32, f32)>,
    pub drag_pivot: egui::Pos2,
    pub drag_off: egui::Vec2,
    pub snap_guides: Vec<(bool, f32)>,
    /// dividers panels register while drawing so stickers can snap to them (vertical?, position)
    pub extra_dividers: Vec<(bool, f32)>,
    pub dance_beats: u32,
    pub dance_pulse: f32,
    pub dance_level: f32,
    /// smoothed strength of bass / vocals / treble (0..1) and the peaks they are measured against
    pub dance_bands: [f32; 3],
    pub band_peak: [f32; 3],
    pub level_peak: f32,
    pub beat_times: VecDeque<Instant>,
    pub bpm: f32,
    pub open_picker: Option<String>,
    pub confirm_delete: Option<usize>,
    pub sel_sticker: Option<u64>,
    pub drag_sticker: Option<u64>,

    pub prof: ProfileData,
    pub prof_tab: u8,
    pub prof_period: String,
    pub audio: AudioFeat,
    pub wsmooth: HashMap<u64, Vec<f32>>,
    pub open_panels: [bool; 3],
    /// the fullscreen player is showing
    pub fs_open: bool,
    pub fs_rt: crate::ui::FsRuntime,

    pub discord: Discord,
    pub media: Option<MediaControls>,
    pub status: String,
    pub status_at: Instant,
}

pub fn load_logo(ctx: &egui::Context, custom: &str) -> Option<egui::TextureHandle> {
    let img = (!custom.is_empty())
        .then(|| std::fs::read(custom).ok().and_then(|b| image::load_from_memory(&b).ok()))
        .flatten()
        .or_else(|| image::load_from_memory(include_bytes!("../assets/logo.png")).ok())?;
    let (size, rgba) = library::square_rgba(img, 128);
    Some(ctx.load_texture(
        "logo",
        egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
        egui::TextureOptions::NEAREST,
    ))
}

pub fn icon_data(custom: &str) -> egui::IconData {
    let img = (!custom.is_empty())
        .then(|| std::fs::read(custom).ok().and_then(|b| image::load_from_memory(&b).ok()))
        .flatten()
        .or_else(|| image::load_from_memory(include_bytes!("../assets/sloppify.png")).ok());
    match img {
        Some(i) => {
            let (size, rgba) = library::square_rgba(i, 256);
            egui::IconData { rgba, width: size[0] as u32, height: size[1] as u32 }
        }
        None => egui::IconData::default(),
    }
}

pub fn run(tx: &Sender<Msg>, ctx: &egui::Context, f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = tx.send(Msg::Run(Box::new(f)));
    ctx.request_repaint();
}

pub fn art_request(pending: &mut HashSet<String>, tx: &Sender<ArtJob>, key: &str, src: ArtSrc) {
    if pending.insert(key.to_string()) {
        let _ = tx.send(ArtJob { key: key.to_string(), src });
    }
}

/// where the big cover of a song is kept once it has been shown
fn saved_cover(path: &str) -> std::path::PathBuf {
    config::cache_dir().join("covers").join(format!("{:x}.png", md5::compute(path.as_bytes())))
}

fn deliver_cover(tx: &Sender<Msg>, ctx: &egui::Context, path: &str, size: [usize; 2], rgba: Vec<u8>, remote: bool) {
    let file = {
        let _ = std::fs::create_dir_all(config::cache_dir().join("covers"));
        let f = saved_cover(path);
        match image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, rgba.clone()) {
            Some(img) if img.save(&f).is_ok() => Some(f.to_string_lossy().to_string()),
            _ => None,
        }
    };
    let img = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
    let _ = tx.send(Msg::Cover(path.to_string(), Some(img), remote));
    if let Some(f) = file {
        let _ = tx.send(Msg::CoverFile(path.to_string(), f));
    }
    ctx.request_repaint();
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        let (art_tx, art_rx) = channel::<ArtJob>();
        {
            let tx = tx.clone();
            let ctx = cc.egui_ctx.clone();
            fn work(job: ArtJob, tx: &Sender<Msg>, ctx: &egui::Context) {
                let r = match &job.src {
                    // a cover found online for the player is used in the lists too
                    ArtSrc::Audio(p) => library::load_cover(p, 256)
                        .or_else(|| library::load_image_file(&saved_cover(p).to_string_lossy(), 256)),
                    ArtSrc::Image(p) => library::load_image_file(p, 512),
                    ArtSrc::Url(u) => lastfm::download(u).and_then(|b| library::decode_square(&b, 256)),
                };
                let img = r.map(|(s, rgba)| egui::ColorImage::from_rgba_unmultiplied(s, &rgba));
                let _ = tx.send(Msg::Art(job.key, img));
                ctx.request_repaint();
            }
            // pictures of server songs have their own thread: a slow server never holds up local ones
            let (net_tx, net_rx) = channel::<ArtJob>();
            {
                let (tx, ctx) = (tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    for job in net_rx {
                        work(job, &tx, &ctx);
                    }
                });
            }
            std::thread::spawn(move || {
                for job in art_rx {
                    if matches!(&job.src, ArtSrc::Audio(p) if crate::remote::is_remote(p)) {
                        let _ = net_tx.send(job);
                    } else {
                        work(job, &tx, &ctx);
                    }
                }
            });
        }
        let mut settings: Settings = Settings::load();
        if settings.active_profile == "spotify dark" {
            settings.active_profile = "default".into();
        }
        let mut profiles: Vec<UiProfile> = config::load("profiles.json");
        if profiles.is_empty() {
            profiles = config::presets();
            config::save("profiles.json", &profiles);
        }
        for p in profiles.iter_mut() {
            if p.name == "spotify dark" {
                p.name = "default".into();
                if p.accent == [30, 215, 96] {
                    p.accent = [122, 69, 255];
                }
            }
        }
        let ui = profiles
            .iter()
            .find(|p| p.name == settings.active_profile)
            .cloned()
            .unwrap_or_else(|| profiles[0].clone());
        theme::apply(&cc.egui_ctx, &ui, None);

        let mut library: Vec<Track> = config::load("library.json");
        for t in library.iter_mut() {
            t.apply_fix(settings.split_artists, &settings.artist_keep);
        }
        let playlists: Playlists = config::load("playlists.json");
        let groups: Vec<Vec<String>> = config::load("groups.json");
        let matches: HashMap<String, MatchEntry> = config::load("matches.json");
        let pending: Vec<ScrobbleEntry> = config::load("pending.json");
        let mut cover_urls: HashMap<String, String> = config::load("cover_urls.json");
        // "nothing found" may only have been a network problem: ask again after a restart
        cover_urls.retain(|_, u| u != "none");

        let player = Engine::new(settings.volume, settings.volume_exp);
        let mut queue = Queue::default();
        queue.shuffle = settings.shuffle;
        queue.repeat = settings.repeat;
        queue.set_groups(groups.clone());
        let app_name = if settings.app_name.trim().is_empty() { "sloppify".to_string() } else { settings.app_name.trim().to_string() };
        let media = crate::media::init(tx.clone(), cc.egui_ctx.clone(), &app_name, window_hwnd(cc));
        let logo = load_logo(&cc.egui_ctx, &settings.app_icon);

        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            tx,
            rx,
            art_tx,
            profile_name: ui.name.clone(),
            right_open: ui.show_right_panel,
            settings,
            settings_dirty: false,
            profiles,
            ui,
            theme_dirty: false,
            profiles_dirty: false,
            last_save: Instant::now(),
            last_session_save: Instant::now(),
            force_panel_width: true,
            panel_width_forced: false,
            unmute_volume: 0.0,
            fonts: vec![],
            font_filter: String::new(),
            applied_font: String::new(),
            library,
            by_path: HashMap::new(),
            albums: vec![],
            artists: vec![],
            scanning: false,
            scan_count: 0,
            playlists,
            playlists_dirty: false,
            new_playlist: None,
            rename_playlist: None,
            playlist_rects: vec![],
            groups,
            flags: config::load("songflags.json"),
            flags_dirty: false,
            selected: BTreeSet::new(),
            sel_anchor: None,
            queue,
            player,
            paused: true,
            last_tick: Instant::now(),
            played: 0.0,
            scrobbled: false,
            counted: false,
            plays: config::load("plays.json"),
            song_info: None,
            share: None,
            waves: HashMap::new(),
            started_unix: 0,
            seeking: None,
            matches,
            pending,
            cover_urls,
            match_win: None,
            meta_win: None,
            tools: Default::default(),
            keep_text: String::new(),
            lastfm_token: None,
            cover: None,
            cover_image: None,
            cover_gen: 0,
            last_view: View::Home,
            glow_cur: [255.0, 255.0, 255.0],
            glow_tex: HashMap::new(),
            color_base: Default::default(),
            view_t0: -10.0,
            cover_bg: None,
            cover_color: None,
            art_color: HashMap::new(),
            bar_cover_angle: 0.0,
            cover_file: None,
            cover_remote: false,
            lyrics: None,
            lyrics_loading: false,
            last_lyric: None,
            art: HashMap::new(),
            art_pending: HashSet::new(),
            art_tries: HashMap::new(),
            anims: HashMap::new(),
            anim_pending: HashSet::new(),
            server: None,
            server_shared: Arc::new(Mutex::new(crate::server::Shared::default())),
            remote_lists: Vec::new(),
            remote: config::load("remote.json"),
            remote_dl: HashSet::new(),
            server_ip: None,
            server_ip_shown: false,
            skip_chain: 0,
            bg_key: String::new(),
            logo,
            view: View::Home,
            search: String::new(),
            global_search: String::new(),
            global_open: false,
            sort: Sort::Default,
            visible: vec![],
            vis_stamp: None,
            data_version: 0,
            right_tab: RightTab::Queue,
            dropped: vec![],
            edit_mode: false,
            resume: Default::default(),
            edit_target: Region::Global,
            regions: vec![],
            sticker_rects: vec![],
            sticker_sizes: HashMap::new(),
            anchor_rects: HashMap::new(),
            springs: HashMap::new(),
            drag_pivot: egui::Pos2::ZERO,
            drag_off: egui::Vec2::ZERO,
            snap_guides: vec![],
            extra_dividers: vec![],
            dance_beats: 0,
            dance_pulse: 0.0,
            dance_level: 0.0,
            dance_bands: [0.0; 3],
            band_peak: [0.05; 3],
            level_peak: 0.05,
            beat_times: VecDeque::new(),
            bpm: 0.0,
            open_picker: None,
            confirm_delete: None,
            sel_sticker: None,
            drag_sticker: None,
            prof: ProfileData::default(),
            prof_tab: 0,
            prof_period: "overall".into(),
            audio: AudioFeat::default(),
            wsmooth: HashMap::new(),
            open_panels: [false; 3],
            fs_open: false,
            fs_rt: Default::default(),
            discord: Discord::new(),
            media,
            status: String::new(),
            status_at: Instant::now(),
        };
        app.keep_text = app.settings.artist_keep.join(", ");
        app.merge_remote();
        app.rebuild_index();
        crate::remote::set_sources(&app.remote, &app.settings.remote_password);
        app.apply_server();
        if app.settings.resume_session {
            app.restore_session();
        }
        app.rescan();
        app.flush_pending();
        app.refresh_avatar();
        app.scan_fonts();
        app.apply_identity();
        app.refresh_launcher();
        app.open_panels = [app.ui.show_right_panel, false, false];
        app
    }

    pub fn app_name(&self) -> String {
        let n = self.settings.app_name.trim();
        if n.is_empty() { "sloppify".into() } else { n.to_string() }
    }

    pub fn apply_identity(&mut self) {
        let name = self.app_name();
        let title = match (&self.queue.current, self.paused) {
            (Some(t), false) => format!("{} - {}", t.artist, t.title),
            _ => name,
        };
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon_data(&self.settings.app_icon)))));
        self.logo = load_logo(&self.ctx, &self.settings.app_icon);
    }

    /// Windows and macOS need no launcher entry: the taskbar / dock uses the window's own name and icon.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn write_launcher(&mut self) {
        self.say("nothing to update here: the window already uses the name and icon from the settings (on a mac the dock shows the app's own name)");
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn refresh_launcher(&mut self) {}

    /// Keeps the app menu entry in step with the name from the settings (quietly, only when it differs).
    #[cfg(not(any(windows, target_os = "macos")))]
    fn refresh_launcher(&mut self) {
        let Some(home) = dirs::home_dir() else { return };
        let file = home.join(".local/share/applications/sloppify.desktop");
        let name = self.app_name().replace('\n', " ");
        if let Ok(text) = std::fs::read_to_string(&file) {
            if !text.lines().any(|l| l == format!("Name={name}")) {
                self.write_launcher_entry(false);
            }
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn write_launcher(&mut self) {
        self.write_launcher_entry(true);
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn write_launcher_entry(&mut self, announce: bool) {
        let Some(home) = dirs::home_dir() else { return };
        let name = self.app_name().replace('\n', " ");
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "sloppify".into());
        let icon_dir = home.join(".local/share/icons/hicolor/512x512/apps");
        let apps = home.join(".local/share/applications");
        let _ = std::fs::create_dir_all(&icon_dir);
        let _ = std::fs::create_dir_all(&apps);
        let img = (!self.settings.app_icon.is_empty())
            .then(|| std::fs::read(&self.settings.app_icon).ok().and_then(|b| image::load_from_memory(&b).ok()))
            .flatten()
            .or_else(|| image::load_from_memory(include_bytes!("../assets/sloppify.png")).ok());
        if let Some(i) = img {
            let (s, rgba) = library::square_rgba(i, 512);
            if let Some(buf) = image::RgbaImage::from_raw(s[0] as u32, s[1] as u32, rgba) {
                let _ = buf.save(icon_dir.join("sloppify.png"));
            }
        }
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nComment=music player with lots of features\nExec={exe} %f\nIcon=sloppify\nCategories=AudioVideo;Audio;Player;Music;\nMimeType=application/x-sloppify-profile;\nStartupWMClass=sloppify\nTerminal=false\n"
        );
        match std::fs::write(apps.join("sloppify.desktop"), desktop) {
            Ok(()) => {
                let _ = std::process::Command::new("update-desktop-database").arg(&apps).status();
                let _ = std::process::Command::new("gtk-update-icon-cache")
                    .args(["-f", "-t"])
                    .arg(home.join(".local/share/icons/hicolor"))
                    .status();
                if announce {
                    self.say("launcher entry updated, you may need to log out for the menu to refresh");
                }
            }
            Err(e) => self.say(format!("could not write the launcher entry: {e}")),
        }
    }

    fn dance_tick(&mut self, dt: f32) {
        let (level, beats, active) = match self.player.as_ref() {
            Some(p) if !self.paused && p.has_track() => (p.level(), p.beats(), true),
            _ => (0.0, self.dance_beats, false),
        };
        if active && beats != self.dance_beats {
            self.dance_pulse = 1.0;
            self.beat_times.push_back(Instant::now());
            while self.beat_times.len() > 14 {
                self.beat_times.pop_front();
            }
            if self.beat_times.len() >= 6 {
                let mut iv: Vec<f32> = self
                    .beat_times
                    .iter()
                    .zip(self.beat_times.iter().skip(1))
                    .map(|(a, b)| b.duration_since(*a).as_secs_f32())
                    .collect();
                iv.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let med = iv[iv.len() / 2].max(0.05);
                let mut bpm = 60.0 / med;
                while bpm > 190.0 {
                    bpm /= 2.0;
                }
                while bpm < 70.0 {
                    bpm *= 2.0;
                }
                self.bpm = bpm;
            }
        }
        self.dance_beats = beats;
        self.dance_pulse *= (-dt * 7.0).exp();
        // Songs are mastered to a nearly constant loudness, so the raw level hardly moves. Measure it against
        // the recent peak instead, so loud and quiet moments really show.
        self.level_peak = (self.level_peak * (-dt * 0.25).exp()).max(level).max(0.02);
        let rel = ((level / self.level_peak) - 0.45) / 0.55;
        let target = if active { rel.clamp(0.0, 1.0).powf(1.3) } else { 0.0 };
        self.dance_level += (target - self.dance_level) * (1.0 - (-dt * 14.0).exp());
        if !active {
            self.dance_pulse = 0.0;
        }
        if active {
            let mut buf = [0.0f32; 1024];
            if let Some(p) = self.player.as_ref() {
                let rate = p.snapshot(&mut buf);
                self.audio.bands = analysis::spectrum(&buf, rate.max(8000));
                let r = rate.max(8000);
                let raw = [
                    analysis::band_energy(&self.audio.bands, r, analysis::DANCE_BASS.0, analysis::DANCE_BASS.1),
                    analysis::band_energy(&self.audio.bands, r, analysis::DANCE_VOCALS.0, analysis::DANCE_VOCALS.1),
                    analysis::band_energy(&self.audio.bands, r, analysis::DANCE_TREBLE.0, analysis::DANCE_TREBLE.1),
                ];
                for i in 0..3 {
                    self.band_peak[i] = (self.band_peak[i] * (-dt * 0.25).exp()).max(raw[i]).max(0.08);
                    let rel = ((raw[i] / self.band_peak[i]) - 0.4) / 0.6;
                    let t = rel.clamp(0.0, 1.0).powf(1.3);
                    self.dance_bands[i] += (t - self.dance_bands[i]) * (1.0 - (-dt * 16.0).exp());
                }
                for i in 0..256 {
                    self.audio.wave[i] = buf[512 + i * 2];
                }
            }
        } else {
            for b in self.audio.bands.iter_mut() {
                *b *= (-dt * 9.0).exp();
            }
            for w in self.audio.wave.iter_mut() {
                *w *= (-dt * 9.0).exp();
            }
        }
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.status_at = Instant::now();
    }

    pub fn creds(&self) -> Creds {
        Creds {
            key: self.settings.lastfm_key.trim().to_string(),
            secret: self.settings.lastfm_secret.trim().to_string(),
            session: self.settings.lastfm_session.clone(),
        }
    }

    /// last.fm activity is shared only when logged in and the activity toggle is on
    pub fn scrobbling(&self) -> bool {
        self.settings.activity_enabled && self.logged_in()
    }

    pub fn set_activity(&mut self, on: bool) {
        self.settings.activity_enabled = on;
        self.settings_dirty = true;
        self.sync_discord();
    }

    pub fn logged_in(&self) -> bool {
        !self.settings.lastfm_session.is_empty() && !self.settings.lastfm_key.trim().is_empty()
    }

    pub fn meta(&self, t: &Track) -> (String, String, String) {
        match self.matches.get(&t.path) {
            Some(m) => (m.artist.clone(), m.title.clone(), m.album.clone()),
            None => (t.first_artist(), lastfm::clean(&t.title, false), t.album.clone()),
        }
    }

    pub fn position(&self) -> f32 {
        self.player.as_ref().map(|p| p.position()).unwrap_or(0.0)
    }

    /// The accent colour: the profile's, or the album cover's when the profile asks for that.
    pub fn accent_c(&self) -> egui::Color32 {
        if self.ui.dynamic_accent {
            if let Some(col) = self.cover_color {
                return theme::c(col);
            }
        }
        theme::c(self.ui.accent)
    }

    pub fn duration(&self) -> f32 {
        match &self.queue.current {
            Some(t) if t.duration > 0 => t.duration as f32,
            _ => self.player.as_ref().map(|p| p.duration()).unwrap_or(0.0),
        }
    }

    pub fn reapply_library_settings(&mut self) {
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        for t in self.library.iter_mut() {
            t.apply_fix(en, &keep);
        }
        self.rebuild_index();
    }

    pub fn rebuild_index(&mut self) {
        self.by_path = self.library.iter().enumerate().map(|(i, t)| (t.path.clone(), i)).collect();
        let mut albums: HashMap<String, AlbumInfo> = HashMap::new();
        let mut artists: HashMap<String, usize> = HashMap::new();
        for t in &self.library {
            albums
                .entry(t.album_key())
                .and_modify(|a| a.count += 1)
                .or_insert_with(|| AlbumInfo {
                    key: t.album_key(),
                    name: if t.album.is_empty() { "Unknown Album".into() } else { t.album.clone() },
                    artist: t.shown_album_artist().to_string(),
                    count: 1,
                    first_path: t.path.clone(),
                });
            *artists.entry(t.artist.clone()).or_insert(0) += 1;
        }
        let mut albums: Vec<AlbumInfo> = albums.into_values().collect();
        albums.sort_by_key(|a| (a.artist.to_lowercase(), a.name.to_lowercase()));
        let mut artists: Vec<ArtistInfo> = artists.into_iter().map(|(name, count)| ArtistInfo { name, count }).collect();
        artists.sort_by_key(|a| a.name.to_lowercase());
        self.albums = albums;
        self.artists = artists;
        self.data_version += 1;
        let prefix = crate::remote::cache_dir().to_string_lossy().to_string();
        if let Ok(mut sh) = self.server_shared.lock() {
            sh.set(&self.library, &prefix);
        }
        self.share_lists();
    }

    /// puts the songs of the remote server into the library (replacing the ones that were there)
    pub fn merge_remote(&mut self) {
        let prefix = crate::remote::cache_dir().to_string_lossy().to_string();
        self.library.retain(|t| !t.path.starts_with(&prefix));
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        // a song you already have as a file is not listed a second time
        let have: HashSet<(String, String)> = self.library.iter().map(|t| (t.title.to_lowercase(), t.first_artist().to_lowercase())).collect();
        let list: Vec<Track> = self
            .remote
            .iter()
            .map(|r| {
                let mut t = r.track.clone();
                t.apply_fix(en, &keep);
                t
            })
            .filter(|t| !have.contains(&(t.title.to_lowercase(), t.first_artist().to_lowercase())))
            .collect();
        self.library.extend(list);
        self.library.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        crate::remote::set_sources(&self.remote, &self.settings.remote_password);
        self.retry_missing_art();
    }

    /// pictures that could not be loaded are asked for again (after a scan, a tag change or connecting)
    pub fn retry_missing_art(&mut self) {
        let art = &self.art;
        self.art_pending.retain(|k| art.contains_key(k));
        self.art_tries.clear();
    }

    /// starts or stops the song server to match the settings
    pub fn apply_server(&mut self) {
        self.server = None;
        self.server_ip_shown = false;
        if !self.settings.server_enabled {
            return;
        }
        self.server_ip = crate::server::local_ip();
        match crate::server::start(self.settings.server_port, self.settings.server_password.clone(), self.server_shared.clone()) {
            Ok(s) => self.server = Some(s),
            Err(e) => {
                self.settings.server_enabled = false;
                self.settings_dirty = true;
                self.say(e);
            }
        }
        let prefix = crate::remote::cache_dir().to_string_lossy().to_string();
        if let Ok(mut sh) = self.server_shared.lock() {
            sh.set(&self.library, &prefix);
        }
        self.share_lists();
    }

    /// hands the playlists to the song server, or takes them away when sharing is off
    pub fn share_lists(&self) {
        let lists = if self.settings.share_playlists { self.playlists.shared() } else { Vec::new() };
        if let Ok(mut sh) = self.server_shared.lock() {
            sh.lists = lists;
        }
    }

    /// copies a shared playlist here: the songs, their covers and lyrics, and the playlist itself
    pub fn download_playlist(&mut self, n: usize) {
        let Some(list) = self.remote_lists.get(n).cloned() else { return };
        let Some(music) = self.settings.music_dirs.first().cloned() else {
            self.say("add a music folder in settings first");
            return;
        };
        let remote_dir = crate::remote::cache_dir().to_string_lossy().to_string();
        // songs that are already here as files are not downloaded again
        let have: HashMap<(String, String), String> = self
            .library
            .iter()
            .filter(|t| !t.path.starts_with(&remote_dir))
            .map(|t| ((t.title.to_lowercase(), t.first_artist().to_lowercase()), t.path.clone()))
            .collect();
        let items: Vec<(String, Track, String)> = list
            .songs
            .iter()
            .filter_map(|id| {
                let tail = format!("/api/stream/{id}");
                self.remote.iter().find(|r| r.url.ends_with(&tail)).map(|r| (id.clone(), r.track.clone(), r.url.clone()))
            })
            .collect();
        let (url, pw) = (self.settings.remote_url.clone(), self.settings.remote_password.clone());
        self.say(format!("downloading {} ({} songs)...", list.name, items.len()));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let clean = |s: &str| s.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(90).collect::<String>();
            let mut folder = clean(&list.name);
            if folder.trim_matches(['.', ' ']).is_empty() {
                folder = "playlist".into();
            }
            let dir = std::path::Path::new(&music).join("server playlists").join(folder);
            let _ = std::fs::create_dir_all(&dir);
            let mut paths: Vec<String> = Vec::new();
            let mut failed = 0;
            for (id, t, song_url) in items {
                let path = match have.get(&(t.title.to_lowercase(), t.first_artist().to_lowercase())) {
                    Some(p) => p.clone(),
                    None => {
                        let ext = std::path::Path::new(&t.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp3".into());
                        let target = dir.join(format!("{} - {}.{ext}", clean(&t.first_artist()), clean(&t.title))).to_string_lossy().to_string();
                        if !std::path::Path::new(&target).exists() {
                            if crate::remote::download(&song_url, &pw, &target).is_err() {
                                failed += 1;
                                continue;
                            }
                            // a cover that was only a picture next to the file on the other computer is put inside it
                            if library::load_cover(&target, 8).is_none() {
                                if let Some(b) = crate::remote::cover(&t.path) {
                                    let _ = library::write_tags(&target, &library::TagEdit { cover: Some(b), ..Default::default() });
                                }
                            }
                        }
                        target
                    }
                };
                // lyrics the person already has for this song are left alone
                if crate::lyrics::local(&path).is_none() {
                    if let Some((ext, text)) = crate::remote::lyrics(&url, &pw, &id) {
                        let _ = std::fs::write(std::path::Path::new(&path).with_extension(ext), text);
                    }
                }
                paths.push(path);
            }
            let mut image = String::new();
            if list.has_image {
                if let Some(b) = crate::remote::playlist_image(&url, &pw, list.index) {
                    // the name tells later whether the picture moves
                    let file = dir.join(if b.starts_with(b"GIF8") { ".playlist-picture.gif" } else { ".playlist-picture" });
                    if std::fs::write(&file, b).is_ok() {
                        image = file.to_string_lossy().to_string();
                    }
                }
            }
            run(&tx, &ctx, move |a| {
                let count = paths.len();
                match a.playlists.lists.iter().position(|l| l.name == list.name) {
                    Some(i) => {
                        let l = &mut a.playlists.lists[i];
                        // downloading again adds what is new and keeps what was added here
                        for p in paths {
                            if !l.tracks.contains(&p) {
                                l.tracks.push(p);
                            }
                        }
                        if l.image.is_empty() {
                            l.image = image;
                        }
                    }
                    None => a.playlists.lists.push(Playlist { name: list.name.clone(), tracks: paths, image }),
                }
                a.playlists_dirty = true;
                if failed > 0 {
                    a.say(format!("got {count} songs of {}, {failed} could not be downloaded", list.name));
                } else {
                    a.say(format!("got {} ({count} songs)", list.name));
                }
                a.rescan();
            });
        });
    }

    /// reads the song list of the other computer
    pub fn sync_remote(&mut self) {
        let (url, pw) = (self.settings.remote_url.clone(), self.settings.remote_password.clone());
        if url.trim().is_empty() {
            self.say("enter the address of the server first");
            return;
        }
        self.say("connecting...");
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = crate::remote::sync(&url, &pw);
            let lists = if r.is_ok() { crate::remote::playlists(&url, &pw) } else { Vec::new() };
            run(&tx, &ctx, move |a| match r {
                Ok(list) => {
                    if crate::remote::NO_COVERS.load(std::sync::atomic::Ordering::Relaxed) {
                        a.say("the server is running an older sloppify that cannot send album covers: update it and restart it");
                    } else {
                        a.say(format!("added {} songs from the server", list.len()));
                    }
                    a.remote = list;
                    a.remote_lists = lists;
                    config::save("remote.json", &a.remote);
                    a.merge_remote();
                    a.rebuild_index();
                    config::save("library.json", &a.library);
                }
                Err(e) => a.say(e),
            });
        });
    }

    pub fn clear_remote(&mut self) {
        self.remote.clear();
        self.remote_lists.clear();
        config::save("remote.json", &self.remote);
        self.merge_remote();
        self.rebuild_index();
        config::save("library.json", &self.library);
    }

    /// a song that lives on the server is downloaded first, then played
    fn fetch_remote(&mut self, track: &Track) -> bool {
        if std::path::Path::new(&track.path).exists() {
            return false;
        }
        if !self.remote.iter().any(|r| r.track.path == track.path) {
            return false;
        }
        self.say(format!("downloading {}...", track.title));
        self.spawn_download(track);
        true
    }

    /// downloads a server song in the background (once). When it is done and it is the current song, it starts.
    fn spawn_download(&mut self, track: &Track) {
        let Some(url) = self.remote.iter().find(|r| r.track.path == track.path).map(|r| r.url.clone()) else { return };
        if !self.remote_dl.insert(track.path.clone()) {
            return;
        }
        let (tx, ctx, t, pw) = (self.tx.clone(), self.ctx.clone(), track.clone(), self.settings.remote_password.clone());
        std::thread::spawn(move || {
            let r = crate::remote::download(&url, &pw, &t.path);
            run(&tx, &ctx, move |a| {
                a.remote_dl.remove(&t.path);
                match r {
                    Ok(()) => {
                        // only start it if it is still the song the person wants
                        if a.queue.current.as_ref().map(|c| c.path == t.path).unwrap_or(false) {
                            a.start_track(t);
                        }
                    }
                    Err(e) => {
                        // a background fetch of an upcoming song fails quietly; the current song is skipped
                        if a.queue.current.as_ref().map(|c| c.path == t.path).unwrap_or(false) {
                            a.say(format!("{} isn't available ({e})", t.title));
                            if a.skip_chain < 3 {
                                a.skip_chain += 1;
                                a.next_track(true);
                            } else {
                                a.skip_chain = 0;
                                if let Some(p) = a.player.as_mut() {
                                    p.stop();
                                }
                                a.paused = true;
                            }
                        }
                    }
                }
            });
        });
    }

    /// the next song of the queue is fetched from the server while the current one plays
    fn prefetch_next(&mut self) {
        if let Some(t) = self.queue.peek_next() {
            if !std::path::Path::new(&t.path).exists() {
                self.spawn_download(&t);
            }
        }
    }

    /// copies songs from the server into the first music folder, so they are ordinary local songs
    pub fn save_remote(&mut self, idx: &[usize]) {
        let Some(dest) = self.settings.music_dirs.first().cloned() else {
            self.say("add a music folder in settings first");
            return;
        };
        let items: Vec<(Track, String)> = idx
            .iter()
            .filter_map(|&i| self.library.get(i))
            .filter_map(|t| self.remote.iter().find(|r| r.track.path == t.path).map(|r| (t.clone(), r.url.clone())))
            .collect();
        if items.is_empty() {
            return;
        }
        self.say(format!("downloading {} song(s)...", items.len()));
        let (tx, ctx, pw) = (self.tx.clone(), self.ctx.clone(), self.settings.remote_password.clone());
        std::thread::spawn(move || {
            let mut saved: Vec<String> = Vec::new();
            let mut err = String::new();
            for (t, url) in items {
                if !std::path::Path::new(&t.path).exists() {
                    if let Err(e) = crate::remote::download(&url, &pw, &t.path) {
                        err = e;
                        continue;
                    }
                }
                let clean = |s: &str| s.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>();
                let ext = std::path::Path::new(&t.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp3".into());
                let base = format!("{} - {}", clean(&t.first_artist()), clean(&t.title));
                let mut target = std::path::Path::new(&dest).join(format!("{base}.{ext}"));
                let mut n = 2;
                while target.exists() {
                    target = std::path::Path::new(&dest).join(format!("{base} ({n}).{ext}"));
                    n += 1;
                }
                match std::fs::copy(&t.path, &target) {
                    Ok(_) => {
                        let _ = std::fs::remove_file(&t.path);
                        saved.push(t.path.clone());
                    }
                    Err(e) => err = format!("could not save {}: {e}", t.title),
                }
            }
            run(&tx, &ctx, move |a| {
                if !saved.is_empty() {
                    a.remote.retain(|r| !saved.contains(&r.track.path));
                    config::save("remote.json", &a.remote);
                    a.say(format!("saved {} song(s) to your music folder", saved.len()));
                    a.merge_remote();
                    a.rebuild_index();
                    a.rescan();
                } else if !err.is_empty() {
                    a.say(err);
                }
            });
        });
    }

    pub fn rescan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.scan_count = 0;
        let dirs = self.settings.music_dirs.clone();
        let extra = self.settings.extra_files.clone();
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        let cache: HashMap<String, Track> = self.library.iter().map(|t| (t.path.clone(), t.clone())).collect();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut tracks = library::scan(&dirs, &extra, &cache, |n| {
                let _ = tx.send(Msg::ScanProgress(n));
                ctx.request_repaint();
            });
            for t in tracks.iter_mut() {
                t.apply_fix(en, &keep);
            }
            let _ = tx.send(Msg::ScanDone(tracks));
            ctx.request_repaint();
        });
    }

    pub fn scan_fonts(&self) {
        let roots = crate::sys::font_dirs();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut out: Vec<(String, String)> = Vec::new();
            for r in roots {
                for e in walkdir::WalkDir::new(r).follow_links(true).into_iter().filter_map(|e| e.ok()) {
                    let p = e.path();
                    let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if ext == "ttf" || ext == "otf" {
                        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        out.push((name, p.to_string_lossy().to_string()));
                    }
                }
            }
            out.sort_by_key(|(n, _)| n.to_lowercase());
            out.dedup_by(|a, b| a.0 == b.0);
            run(&tx, &ctx, move |a| a.fonts = out);
        });
    }

    pub fn refresh_views(&mut self) {
        let stamp = (self.view.clone(), self.search.clone(), self.sort, self.data_version);
        if self.vis_stamp.as_ref() == Some(&stamp) {
            return;
        }
        self.vis_stamp = Some(stamp);
        let lib = &self.library;
        let mut v: Vec<usize> = match &self.view {
            View::Songs => (0..lib.len()).collect(),
            View::Liked => self.playlists.liked.iter().filter_map(|p| self.by_path.get(p).copied()).collect(),
            View::Playlist(i) => self
                .playlists
                .lists
                .get(*i)
                .map(|l| l.tracks.iter().filter_map(|p| self.by_path.get(p).copied()).collect())
                .unwrap_or_default(),
            View::Album(key) => (0..lib.len()).filter(|&i| lib[i].album_key() == *key).collect(),
            View::Artist(name) => (0..lib.len()).filter(|&i| lib[i].artist == *name).collect(),
            _ => vec![],
        };
        let q = self.search.trim().to_lowercase();
        if !q.is_empty() {
            v.retain(|&i| lib[i].hay.contains(&q));
        }
        let keep = matches!(self.view, View::Playlist(_) | View::Liked) && self.sort == Sort::Default;
        if !keep {
            match self.sort {
                Sort::Default => v.sort_by(|&a, &b| lib[a].sort_key.cmp(&lib[b].sort_key)),
                Sort::Title => v.sort_by_cached_key(|&i| lib[i].title.to_lowercase()),
                Sort::Artist => v.sort_by_cached_key(|&i| (lib[i].artist.to_lowercase(), lib[i].sort_key.clone())),
                Sort::Album => {
                    v.sort_by_cached_key(|&i| (lib[i].album.to_lowercase(), lib[i].track_no, lib[i].title.to_lowercase()))
                }
                Sort::Duration => v.sort_by_key(|&i| lib[i].duration),
                Sort::Recent => v.sort_by_key(|&i| std::cmp::Reverse(lib[i].mtime)),
            }
        }
        self.visible = v;
    }

    pub fn anim(&mut self, path: &str, max: u32, blur: f32) -> Option<&Anim> {
        self.anim_fx(path, Fx::plain(max, blur))
    }

    pub fn anim_fx(&mut self, path: &str, fx: Fx) -> Option<&Anim> {
        let key = fx.key(path);
        if self.anims.contains_key(&key) {
            return self.anims.get(&key);
        }
        if self.anim_pending.insert(key.clone()) {
            // other versions of the same picture at the same size (older slider values) are dropped, so dragging
            // a blur or pixel slider cannot pile up copies of every step in memory
            let prefix = format!("{path}|{}|", fx.max);
            let stale: Vec<String> = self.anims.keys().filter(|k| k.starts_with(&prefix) && **k != key).cloned().collect();
            // (a few variants are legitimate, e.g. one sticker picture drawn with different effects)
            if stale.len() >= 4 {
                for k in stale {
                    self.anims.remove(&k);
                    self.anim_pending.remove(&k);
                }
            }
            let (tx, ctx, path) = (self.tx.clone(), self.ctx.clone(), path.to_string());
            std::thread::spawn(move || {
                let a = gfx::load_anim(&ctx, &key, &path, &fx);
                run(&tx, &ctx.clone(), move |app| match a {
                    Some(a) => {
                        // a newer slider value may have been requested while this one was loading
                        if app.anim_pending.contains(&key) {
                            app.anims.insert(key, a);
                        }
                    }
                    None => app.say(format!("could not load {path}, videos need ffmpeg installed")),
                });
            });
        }
        None
    }

    /// The current frame of a playlist picture that moves. None for still pictures (and while the
    /// gif is loading), which are drawn from the ordinary picture cache.
    pub fn playlist_gif(&mut self, image: &str) -> Option<(egui::TextureId, [usize; 2])> {
        if !image.to_lowercase().ends_with(".gif") {
            return None;
        }
        let t = self.ctx.input(|i| i.time);
        let a = self.anim(image, 256, 0.0)?;
        let frame = (a.at(t).id(), a.size);
        if a.animated() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        Some(frame)
    }

    pub fn icon_tex(&mut self, name: &str) -> Option<(egui::TextureId, [usize; 2], bool)> {
        let path = self.ui.icons.get(name)?.clone();
        let t = self.ctx.input(|i| i.time);
        let a = self.anim(&path, 128, 0.0)?;
        Some((a.at(t).id(), a.size, a.animated()))
    }

    pub fn play_indices(&mut self, idx: &[usize], start: usize) {
        let tracks: Vec<Track> = idx.iter().filter_map(|&i| self.library.get(i).cloned()).collect();
        if let Some(t) = self.queue.play_context(tracks, start) {
            self.start_track(t);
        }
    }

    pub fn start_track(&mut self, track: Track) {
        if self.fetch_remote(&track) {
            // silence the previous song: otherwise its end would skip the song being downloaded
            if let Some(p) = self.player.as_mut() {
                p.stop();
            }
            return;
        }
        let fade = self.settings.fade_ms;
        let Some(p) = self.player.as_mut() else {
            self.say("no audio output device found");
            return;
        };
        p.fade_ms = fade;
        if let Err(e) = p.play_now(&track.path) {
            p.stop();
            self.say(format!("cannot play {}: {e}", track.title));
            if self.skip_chain < 3 {
                self.skip_chain += 1;
                self.next_track(true);
            } else {
                self.skip_chain = 0;
                self.paused = true;
            }
            return;
        }
        p.resume();
        self.paused = false;
        self.skip_chain = 0;
        self.begin_track(track);
        self.prefetch_next();
    }

    fn begin_track(&mut self, track: Track) {
        self.played = 0.0;
        self.scrobbled = false;
        self.counted = false;
        self.started_unix = now_unix();
        self.last_tick = Instant::now();
        self.cover = None;
        self.cover_image = None;
        self.cover_gen += 1;
        self.fs_rt.cover_bg = None;
        self.cover_color = None;
        self.cover_file = None;
        self.theme_dirty = true;
        self.lyrics = None;
        self.lyrics_loading = true;
        self.last_lyric = None;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{} - {}", track.artist, track.title)));

        let creds = self.creds();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let t = track.clone();
        let existing = self.matches.get(&t.path).cloned();
        let existing_url = self.cover_urls.get(&t.path).cloned();
        let auto = self.settings.auto_match;
        // private songs are never sent to last.fm
        let now_playing = self.settings.scrobble && self.scrobbling() && !self.flags.private.contains(&track.path);
        let online = self.settings.fetch_lyrics_online;
        let siblings: Vec<String> = if track.album.is_empty() {
            Vec::new()
        } else {
            let key = track.album_key();
            self.library.iter().filter(|x| x.path != track.path && x.album_key() == key).take(6).map(|x| x.path.clone()).collect()
        };
        std::thread::spawn(move || {
            let local = library::load_cover(&t.path, 640).or_else(|| siblings.iter().find_map(|p| library::load_cover(p, 640)));
            let has_local = local.is_some();
            if let Some((size, rgba)) = local {
                deliver_cover(&tx, &ctx, &t.path, size, rgba, false);
            }
            let entry = match existing {
                Some(e) => Some(e),
                None if auto => {
                    let r = lastfm::auto_match(&creds.key, &t.path, &t.artist, &t.title, &t.album);
                    let _ = tx.send(Msg::Matched(t.path.clone(), r.clone()));
                    r
                }
                None => None,
            };
            let mut url = existing_url;
            if url.is_none() {
                if let Some(e) = &entry {
                    if e.cover_url.starts_with("http") {
                        url = Some(e.cover_url.clone());
                    }
                }
            }
            if url.is_none() {
                let (a, ti, al) = match &entry {
                    Some(e) => (e.artist.clone(), e.title.clone(), e.album.clone()),
                    None => (t.first_artist(), lastfm::clean(&t.title, true), t.album.clone()),
                };
                url = Some(lastfm::find_cover(&creds.key, &a, &ti, &al).unwrap_or_else(|| "none".into()));
            }
            if let Some(u) = &url {
                let _ = tx.send(Msg::CoverUrl(t.path.clone(), u.clone()));
                ctx.request_repaint();
                if !has_local && u.starts_with("http") {
                    if let Some((size, rgba)) = lastfm::download(u).and_then(|b| library::decode_square(&b, 640)) {
                        deliver_cover(&tx, &ctx, &t.path, size, rgba, true);
                    }
                }
            }
            let (a, ti, al) = match &entry {
                Some(e) => (e.artist.clone(), e.title.clone(), e.album.clone()),
                None => (t.first_artist(), lastfm::clean(&t.title, false), t.album.clone()),
            };
            if now_playing {
                let _ = lastfm::now_playing(&creds, &a, &ti, &al, t.duration);
            }
            let ly = lyrics::get(&t.path, &a, &ti, &al, t.duration, online, library::embedded_lyrics(&t.path));
            let _ = tx.send(Msg::Lyrics(t.path.clone(), ly));
            ctx.request_repaint();
        });

        self.sync_media();
        self.sync_discord();
        self.flush_pending();
    }

    pub fn refetch_lyrics(&mut self) {
        if let Some(t) = self.queue.current.as_ref() {
            lyrics::forget(&t.path);
        }
        self.reload_lyrics();
    }

    pub fn reload_lyrics(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        self.lyrics = None;
        self.lyrics_loading = true;
        let (a, ti, al) = self.meta(&t);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let online = self.settings.fetch_lyrics_online;
        std::thread::spawn(move || {
            let ly = lyrics::get(&t.path, &a, &ti, &al, t.duration, online, library::embedded_lyrics(&t.path));
            let _ = tx.send(Msg::Lyrics(t.path.clone(), ly));
            ctx.request_repaint();
        });
    }

    pub fn import_lyrics(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::Lyrics) {
            Ok(Some(f)) => {
                let r = lyrics::import_file(&t.path, &f);
                run(&tx, &ctx, move |a| match r {
                    Ok(()) => a.reload_lyrics(),
                    Err(e) => a.say(format!("could not import lyrics: {e}")),
                });
            }
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn toggle_pause(&mut self) {
        let has = self.player.as_ref().map(|p| p.has_track()).unwrap_or(false);
        if !has {
            if let Some(t) = self.queue.current.clone().or_else(|| self.queue.next(true)) {
                self.start_track(t);
            }
            return;
        }
        let was_paused = self.paused;
        let fade = self.settings.fade_ms;
        if let Some(p) = self.player.as_mut() {
            p.fade_ms = fade;
            if was_paused {
                p.resume();
            } else {
                p.pause();
            }
        }
        self.paused = !was_paused;
        self.last_tick = Instant::now();
        self.sync_discord();
        self.sync_media();
    }

    pub fn next_track(&mut self, manual: bool) {
        match self.queue.next(manual) {
            Some(t) => self.start_track(t),
            None => {
                if let Some(p) = self.player.as_mut() {
                    p.stop();
                }
                self.paused = true;
                self.sync_discord();
                self.sync_media();
            }
        }
    }

    pub fn prev_track(&mut self) {
        if self.position() > 3.0 {
            self.seek(0.0);
        } else if let Some(t) = self.queue.prev() {
            self.start_track(t);
        } else {
            self.seek(0.0);
        }
    }

    pub fn seek(&mut self, secs: f32) {
        if let Some(p) = self.player.as_ref() {
            p.seek(secs);
        }
        self.last_lyric = None;
        self.sync_discord();
        self.sync_media();
    }

    pub fn set_volume(&mut self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        if let Some(p) = self.player.as_mut() {
            p.set_volume(v);
        }
        self.settings.volume = v;
        self.settings_dirty = true;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.queue.set_shuffle(on);
        self.settings.shuffle = on;
        self.settings_dirty = true;
    }

    pub fn cycle_repeat(&mut self) {
        self.queue.repeat = match self.queue.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.settings.repeat = self.queue.repeat;
        self.settings_dirty = true;
    }

    pub fn set_discord(&mut self, on: bool) {
        self.settings.discord_enabled = on;
        self.settings_dirty = true;
        if on && self.settings.discord_app_id.trim().is_empty() {
            self.say("set a discord application id in settings first");
        }
        self.sync_discord();
    }

    pub fn sync_discord(&mut self) {
        if !self.settings.discord_enabled || !self.settings.activity_enabled || self.paused || self.queue.current.is_none() {
            self.discord.clear();
            return;
        }
        let Some(t) = self.queue.current.clone() else { return };
        let start = now_unix() - self.position() as i64;
        if self.flags.private.contains(&t.path) {
            // others only see that something is playing, not what
            if self.settings.private_mode == 1 {
                self.discord.clear();
            } else {
                let s = &self.settings;
                self.discord.set(Presence {
                    app_id: s.discord_app_id.clone(),
                    name: s.discord_name.clone(),
                    details: s.private_details.clone(),
                    state: s.private_state.clone(),
                    large_text: String::new(),
                    large_image: None,
                    start,
                    end: None,
                    // the status line shows the first line ("???")
                    status_display: 2,
                });
            }
            return;
        }
        let (a, ti, al) = self.meta(&t);
        let dur = self.duration();
        let s = &self.settings;
        let exp = |tpl: &str| tpl.replace("{title}", &ti).replace("{artist}", &a).replace("{album}", &al);
        let image = self.cover_urls.get(&t.path).filter(|u| u.starts_with("http")).cloned();
        self.discord.set(Presence {
            app_id: s.discord_app_id.clone(),
            name: s.discord_name.clone(),
            details: exp(&s.discord_details),
            state: exp(&s.discord_state),
            large_text: exp(&s.discord_large_text),
            large_image: if s.discord_cover { image } else { None },
            start,
            end: if dur > 0.0 { Some(start + dur as i64) } else { None },
            status_display: s.discord_status,
        });
    }

    pub fn sync_media(&mut self) {
        let meta = self.queue.current.clone().map(|t| (self.meta(&t), t.duration));
        let pos = self.position();
        let paused = self.paused;
        let cover = self.cover_file.as_ref().map(|f| format!("file://{f}"));
        let Some(mc) = self.media.as_mut() else { return };
        if let Some(((a, t, al), dur)) = &meta {
            let _ = mc.set_metadata(MediaMetadata {
                title: Some(t),
                artist: Some(a),
                album: Some(al),
                cover_url: cover.as_deref(),
                duration: Some(Duration::from_secs(*dur as u64)),
            });
        }
        let progress = Some(MediaPosition(Duration::from_secs_f32(pos)));
        let _ = mc.set_playback(if paused {
            MediaPlayback::Paused { progress }
        } else {
            MediaPlayback::Playing { progress }
        });
    }

    fn handle_media(&mut self, e: MediaControlEvent) {
        match e {
            MediaControlEvent::Play => {
                if self.paused {
                    self.toggle_pause();
                }
            }
            MediaControlEvent::Pause | MediaControlEvent::Stop => {
                if !self.paused {
                    self.toggle_pause();
                }
            }
            MediaControlEvent::Toggle => self.toggle_pause(),
            MediaControlEvent::Next => self.next_track(true),
            MediaControlEvent::Previous => self.prev_track(),
            MediaControlEvent::SetPosition(MediaPosition(d)) => self.seek(d.as_secs_f32()),
            MediaControlEvent::SeekBy(dir, d) => {
                let delta = d.as_secs_f32();
                let target = match dir {
                    SeekDirection::Forward => self.position() + delta,
                    SeekDirection::Backward => self.position() - delta,
                };
                self.seek(target);
            }
            MediaControlEvent::Seek(dir) => {
                let target = match dir {
                    SeekDirection::Forward => self.position() + 5.0,
                    SeekDirection::Backward => self.position() - 5.0,
                };
                self.seek(target);
            }
            _ => {}
        }
    }

    pub fn flush_pending(&mut self) {
        if self.pending.is_empty() || !self.logged_in() {
            return;
        }
        let batch = std::mem::take(&mut self.pending);
        config::save("pending.json", &self.pending);
        self.send_scrobbles(batch);
    }

    fn send_scrobbles(&self, batch: Vec<ScrobbleEntry>) {
        let creds = self.creds();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = lastfm::scrobble(&creds, &batch);
            run(&tx, &ctx, move |a| {
                if let Err(e) = r {
                    a.pending.extend(batch);
                    config::save("pending.json", &a.pending);
                    a.say(format!("scrobble failed, will retry later ({e})"));
                }
            });
        });
    }

    fn scrobble_now(&mut self) {
        let Some(t) = self.queue.current.clone() else { return };
        if self.flags.private.contains(&t.path) {
            return;
        }
        let (artist, title, album) = self.meta(&t);
        let entry = ScrobbleEntry {
            artist,
            title,
            album,
            timestamp: self.started_unix,
            duration: t.duration,
        };
        let mut batch = std::mem::take(&mut self.pending);
        batch.push(entry);
        config::save("pending.json", &self.pending);
        self.send_scrobbles(batch);
    }

    pub fn open_match_win(&mut self, i: usize) {
        let Some(t) = self.library.get(i).cloned() else { return };
        let (artist, title, album) = self.meta(&t);
        self.match_win = Some(MatchWin {
            path: t.path,
            artist,
            title,
            album,
            results: vec![],
            searching: false,
        });
    }

    pub fn rematch(&mut self, path: &str) {
        self.matches.remove(path);
        self.cover_urls.remove(path);
        config::save("matches.json", &self.matches);
        if let Some(t) = self.queue.current.clone() {
            if t.path == path {
                self.begin_track_refresh(t);
            }
        }
    }

    pub fn begin_track_refresh(&mut self, t: Track) {
        let creds = self.creds();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let has_local = self.cover.is_some() && !self.cover_remote;
        let existing = self.matches.get(&t.path).cloned();
        std::thread::spawn(move || {
            let entry = match existing {
                Some(e) => Some(e),
                None => {
                    let r = lastfm::auto_match(&creds.key, &t.path, &t.artist, &t.title, &t.album);
                    let _ = tx.send(Msg::Matched(t.path.clone(), r.clone()));
                    r
                }
            };
            let (a, ti, al) = match &entry {
                Some(e) => (e.artist.clone(), e.title.clone(), e.album.clone()),
                None => (t.first_artist(), lastfm::clean(&t.title, true), t.album.clone()),
            };
            let url = entry
                .as_ref()
                .map(|e| e.cover_url.clone())
                .filter(|u| u.starts_with("http"))
                .or_else(|| lastfm::find_cover(&creds.key, &a, &ti, &al))
                .unwrap_or_else(|| "none".into());
            let _ = tx.send(Msg::CoverUrl(t.path.clone(), url.clone()));
            if !has_local && url.starts_with("http") {
                if let Some((size, rgba)) = lastfm::download(&url).and_then(|b| library::decode_square(&b, 640)) {
                    deliver_cover(&tx, &ctx, &t.path, size, rgba, true);
                }
            }
            let msg = if entry.is_some() { "matched on last.fm" } else { "no last.fm match found, assign one manually" };
            let _ = tx.send(Msg::Status(msg.into()));
            ctx.request_repaint();
        });
    }

    pub fn select(&mut self, vi: usize, ctrl: bool, shift: bool) {
        let Some(&li) = self.visible.get(vi) else { return };
        if shift {
            let a = self.sel_anchor.unwrap_or(vi);
            let (lo, hi) = (a.min(vi), a.max(vi));
            if !ctrl {
                self.selected.clear();
            }
            for i in lo..=hi {
                if let Some(&x) = self.visible.get(i) {
                    self.selected.insert(x);
                }
            }
        } else if ctrl {
            if !self.selected.remove(&li) {
                self.selected.insert(li);
            }
            self.sel_anchor = Some(vi);
        } else {
            self.selected.clear();
            self.selected.insert(li);
            self.sel_anchor = Some(vi);
        }
    }

    fn set_groups(&mut self, groups: Vec<Vec<String>>) {
        self.groups = groups.into_iter().filter(|g| g.len() > 1).collect();
        config::save("groups.json", &self.groups);
        self.queue.set_groups(self.groups.clone());
        self.data_version += 1;
    }

    pub fn apply(&mut self, act: Act) {
        match act {
            Act::PlayList(idx, start) => self.play_indices(&idx, start),
            Act::ShufflePlay(idx) => {
                if idx.is_empty() {
                    return;
                }
                self.set_shuffle(true);
                let start = rand::thread_rng().gen_range(0..idx.len());
                self.play_indices(&idx, start);
            }
            Act::PlayNext(idx) => {
                for &i in idx.iter().rev() {
                    if let Some(t) = self.library.get(i).cloned() {
                        self.queue.play_next(t);
                    }
                }
                self.say(format!("{} playing next", idx.len()));
                if self.queue.current.is_none() {
                    self.next_track(true);
                }
            }
            Act::Enqueue(idx) => {
                for &i in &idx {
                    if let Some(t) = self.library.get(i).cloned() {
                        self.queue.enqueue(t);
                    }
                }
                self.say(format!("{} added to queue", idx.len()));
                if self.queue.current.is_none() {
                    self.next_track(true);
                }
            }
            Act::Like(idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                let all = paths.iter().all(|p| self.playlists.is_liked(p));
                for p in paths {
                    if all || !self.playlists.is_liked(&p) {
                        self.playlists.toggle_like(&p);
                    }
                }
                self.playlists_dirty = true;
                self.data_version += 1;
            }
            Act::AddToPlaylist(pl, idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                if let Some(list) = self.playlists.lists.get_mut(pl) {
                    let mut n = 0;
                    for p in paths {
                        if !list.tracks.contains(&p) {
                            list.tracks.push(p);
                            n += 1;
                        }
                    }
                    let name = list.name.clone();
                    self.playlists_dirty = true;
                    self.data_version += 1;
                    self.say(format!("added {n} to {name}"));
                }
            }
            Act::RemoveFromPlaylist(pl, idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                if let Some(list) = self.playlists.lists.get_mut(pl) {
                    list.tracks.retain(|p| !paths.contains(p));
                    self.playlists_dirty = true;
                    self.data_version += 1;
                }
            }
            Act::MoveInPlaylist(pl, li, delta) => {
                let Some(path) = self.library.get(li).map(|t| t.path.clone()) else { return };
                if let Some(list) = self.playlists.lists.get_mut(pl) {
                    if let Some(pos) = list.tracks.iter().position(|p| *p == path) {
                        let j = pos as isize + delta;
                        if j >= 0 && (j as usize) < list.tracks.len() {
                            list.tracks.swap(pos, j as usize);
                            self.playlists_dirty = true;
                            self.data_version += 1;
                        }
                    }
                }
            }
            Act::Group(idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                if paths.len() < 2 {
                    self.say("select at least two songs to group");
                    return;
                }
                let mut groups: Vec<Vec<String>> = self
                    .groups
                    .iter()
                    .map(|g| g.iter().filter(|p| !paths.contains(p)).cloned().collect())
                    .collect();
                groups.push(paths);
                self.set_groups(groups);
                self.say("songs grouped, they will always play in this order");
            }
            Act::Ungroup(idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                let groups = self
                    .groups
                    .iter()
                    .map(|g| g.iter().filter(|p| !paths.contains(p)).cloned().collect())
                    .collect();
                self.set_groups(groups);
            }
            Act::ToggleSpin(idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                config::SongFlags::toggle(&mut self.flags.spin, &paths);
                self.flags_dirty = true;
            }
            Act::TogglePrivate(idx) => {
                let paths: Vec<String> = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                config::SongFlags::toggle(&mut self.flags.private, &paths);
                self.flags_dirty = true;
                self.sync_discord();
            }
            Act::GroupColor(g, col) => {
                if let Some(key) = self.queue.groups.get(g).and_then(|m| m.first()).cloned() {
                    match col {
                        Some(c) => self.flags.group_color.insert(key, c),
                        None => self.flags.group_color.remove(&key),
                    };
                    self.flags_dirty = true;
                }
            }
            Act::OpenMatch(i) => self.open_match_win(i),
            Act::Info(p) => self.open_song_info(&p),
            Act::Share(p) => self.share_song(&p),
            Act::SaveRemote(idx) => self.save_remote(&idx),
            Act::EditMeta(idx) => self.open_meta_win(&idx),
            Act::RenamePlaylist(i) => {
                if let Some(l) = self.playlists.lists.get(i) {
                    self.rename_playlist = Some((i, l.name.clone()));
                    self.view = View::Playlist(i);
                }
            }
            Act::DeletePlaylist(i) => self.confirm_delete = Some(i),
            Act::PlaylistImage(i) => self.pick_playlist_image(i),
            Act::ClearPlaylistImage(i) => {
                if let Some(l) = self.playlists.lists.get_mut(i) {
                    l.image.clear();
                    self.playlists_dirty = true;
                }
            }
            Act::Goto(v) => {
                self.view = v;
            }
            Act::Select { vi, ctrl, shift } => self.select(vi, ctrl, shift),
        }
    }

    pub fn create_playlist(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.playlists.lists.push(Playlist {
            name: name.to_string(),
            tracks: vec![],
            image: String::new(),
        });
        self.playlists_dirty = true;
        self.view = View::Playlist(self.playlists.lists.len() - 1);
    }

    pub fn delete_playlist(&mut self, i: usize) {
        if i < self.playlists.lists.len() {
            self.playlists.lists.remove(i);
            self.playlists_dirty = true;
            self.data_version += 1;
            // only leave the page when it was the deleted playlist; later ones move up by one
            if let View::Playlist(v) = self.view {
                if v == i {
                    self.view = View::Songs;
                } else if v > i {
                    self.view = View::Playlist(v - 1);
                }
            }
            self.rename_playlist = None;
        }
    }

    pub fn pick_playlist_image(&self, idx: usize) {
        let Some(name) = self.playlists.lists.get(idx).map(|l| l.name.clone()) else { return };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::Image) {
            Ok(Some(f)) => {
                let dir = config::dir().join("playlist_art");
                let _ = std::fs::create_dir_all(&dir);
                let gif = f.to_lowercase().ends_with(".gif");
                let ext = if gif { "gif" } else { "png" };
                let dest = dir.join(format!("{:x}.{ext}", md5::compute(format!("{f}{}", now_unix()).as_bytes())));
                let still = library::load_image_file(&f, 512);
                let saved = if gif {
                    // kept as it is, so it goes on moving
                    still.is_some() && std::fs::copy(&f, &dest).is_ok()
                } else {
                    still
                        .and_then(|(s, rgba)| image::RgbaImage::from_raw(s[0] as u32, s[1] as u32, rgba))
                        .map(|img| img.save(&dest).is_ok())
                        .unwrap_or(false)
                };
                run(&tx, &ctx, move |a| {
                    if saved {
                        let at = if a.playlists.lists.get(idx).map_or(false, |l| l.name == name) {
                            Some(idx)
                        } else {
                            a.playlists.lists.iter().position(|l| l.name == name)
                        };
                        if let Some(l) = at.and_then(|i| a.playlists.lists.get_mut(i)) {
                            let old = format!("pl:{}", l.image);
                            l.image = dest.to_string_lossy().to_string();
                            a.art.remove(&old);
                            a.art_pending.remove(&old);
                            a.playlists_dirty = true;
                        }
                    } else {
                        a.say("could not read that image");
                    }
                });
            }
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn load_profile(&mut self, name: &str) {
        if let Some(p) = self.profiles.iter().find(|p| p.name == name).cloned() {
            self.right_open = p.show_right_panel;
            self.profile_name = p.name.clone();
            self.settings.active_profile = p.name.clone();
            self.ui = p;
            self.color_base.clear();
            self.theme_dirty = true;
            self.force_panel_width = true;
            self.settings_dirty = true;
        }
    }

    fn color_slot<'a>(ui: &'a mut UiProfile, key: &str) -> Option<&'a mut [u8; 3]> {
        Some(match key {
            "accent" => &mut ui.accent,
            "background" => &mut ui.background,
            "panel" => &mut ui.panel,
            "surface" => &mut ui.surface,
            "text" => &mut ui.text,
            "muted" => &mut ui.muted,
            "shadow_color" => &mut ui.text_fx.shadow_color,
            "outline_color" => &mut ui.text_fx.outline_color,
            _ => return None,
        })
    }

    /// Colours that follow the album cover are replaced every frame while the cover is known.
    /// The colours the user picked are kept in `color_base` and are what gets saved.
    pub fn sync_cover_colors(&mut self) {
        let follow: Vec<String> = self.ui.cover_colors.iter().cloned().collect();
        // entries that stopped following get their own colour back
        let stale: Vec<String> = self.color_base.keys().filter(|k| !follow.contains(k)).cloned().collect();
        for k in stale {
            if let Some(v) = self.color_base.remove(&k) {
                if let Some(slot) = Self::color_slot(&mut self.ui, &k) {
                    *slot = v;
                }
                self.theme_dirty = true;
            }
        }
        let cc = self.cover_color;
        for k in follow {
            let Some(cur) = Self::color_slot(&mut self.ui, &k).map(|s| *s) else { continue };
            let base = *self.color_base.entry(k.clone()).or_insert(cur);
            let want = match cc {
                Some(cc) => gfx::derive_from_cover(&k, cc, base),
                None => base,
            };
            if let Some(slot) = Self::color_slot(&mut self.ui, &k) {
                if *slot != want {
                    *slot = want;
                    self.theme_dirty = true;
                }
            }
        }
    }

    /// The profile as it should be stored: with the user's own colours, not the cover-derived ones.
    pub fn ui_for_save(&self) -> UiProfile {
        let mut p = self.ui.clone();
        for (k, v) in &self.color_base {
            if let Some(slot) = Self::color_slot(&mut p, k) {
                *slot = *v;
            }
        }
        p
    }

    /// A sticker with the colours that follow the album cover filled in.
    pub fn eff_sticker(&self, mut s: config::Sticker) -> config::Sticker {
        if let Some(cc) = self.cover_color {
            for k in s.cover_follow.clone() {
                match k.as_str() {
                    "color" => s.color = cc,
                    "color2" => s.color2 = gfx::derive_from_cover("accent_dark", cc, s.color2),
                    "tint" => s.tint = Some(cc),
                    _ => {}
                }
            }
        }
        s
    }

    pub fn save_profile(&mut self) {
        let name = self.profile_name.trim().to_string();
        if name.is_empty() {
            self.say("give the profile a name first");
            return;
        }
        self.ui.name = name.clone();
        let saved = self.ui_for_save();
        match self.profiles.iter_mut().find(|p| p.name == name) {
            Some(p) => *p = saved,
            None => self.profiles.push(saved),
        }
        self.settings.active_profile = name.clone();
        self.settings_dirty = true;
        self.profiles_dirty = true;
        self.say(format!("saved profile {name}"));
    }

    pub fn delete_profile(&mut self) {
        if self.profiles.len() <= 1 {
            self.say("keep at least one profile");
            return;
        }
        let name = self.ui.name.clone();
        self.profiles.retain(|p| p.name != name);
        self.profiles_dirty = true;
        let first = self.profiles[0].name.clone();
        self.load_profile(&first);
    }

    pub fn export_profile(&self) {
        let p = self.ui_for_save();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::SaveProfile) {
            Ok(Some(dest)) => {
                let r = crate::zcfg::export(&p, &dest);
                run(&tx, &ctx, move |a| match r {
                    Ok(()) => a.say(format!("exported to {dest}")),
                    Err(e) => a.say(format!("export failed: {e}")),
                });
            }
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn import_profile_dialog(&self) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || match dialog::pick(dialog::Kind::Profile) {
            Ok(Some(f)) => run(&tx, &ctx, move |a| a.import_profile(&f)),
            Ok(None) => {}
            Err(e) => run(&tx, &ctx, move |a| a.say(e)),
        });
    }

    pub fn import_profile(&mut self, path: &str) {
        match crate::zcfg::import(path) {
            Ok(mut p) => {
                let base = p.name.clone();
                let mut n = 2;
                while self.profiles.iter().any(|x| x.name == p.name) {
                    p.name = format!("{base} {n}");
                    n += 1;
                }
                let name = p.name.clone();
                self.profiles.push(p);
                self.profiles_dirty = true;
                self.load_profile(&name);
                self.say(format!("imported profile {name}"));
            }
            Err(e) => self.say(format!("import failed: {e}")),
        }
    }

    pub fn fetch_profile(&mut self) {
        let user = self.settings.lastfm_user.clone();
        let key = self.settings.lastfm_key.trim().to_string();
        if user.is_empty() || key.is_empty() {
            return;
        }
        self.prof.loading = true;
        self.prof.error.clear();
        let period = self.prof_period.clone();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let info = lastfm::user_info(&key, &user);
            let recent = lastfm::recent(&key, &user, 1);
            let ta = lastfm::top(&key, &user, "artists", &period);
            let tt = lastfm::top(&key, &user, "tracks", &period);
            let tl = lastfm::top(&key, &user, "albums", &period);
            run(&tx, &ctx, move |a| {
                a.prof.loading = false;
                a.prof.loaded_for = user;
                match info {
                    Ok(i) => a.prof.info = Some(i),
                    Err(e) => a.prof.error = e,
                }
                if let Ok((r, pages, total)) = recent {
                    a.prof.recent = r;
                    a.prof.recent_page = 1;
                    a.prof.recent_pages = pages;
                    a.prof.recent_total = total;
                }
                a.prof.top_artists = ta.unwrap_or_default();
                a.prof.top_tracks = tt.unwrap_or_default();
                a.prof.top_albums = tl.unwrap_or_default();
            });
        });
    }

    pub fn fetch_more_recent(&mut self) {
        let user = self.settings.lastfm_user.clone();
        let key = self.settings.lastfm_key.trim().to_string();
        let page = self.prof.recent_page + 1;
        self.prof.loading = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = lastfm::recent(&key, &user, page);
            run(&tx, &ctx, move |a| {
                a.prof.loading = false;
                if let Ok((mut list, pages, _)) = r {
                    a.prof.recent.append(&mut list);
                    a.prof.recent_page = page;
                    a.prof.recent_pages = pages;
                }
            });
        });
    }

    pub fn refresh_avatar(&mut self) {
        self.art.remove("avatar");
        self.art_pending.remove("avatar");
        if self.settings.avatar_mode == 1 {
            if !self.settings.avatar_path.is_empty() {
                art_request(&mut self.art_pending, &self.art_tx, "avatar", ArtSrc::Image(self.settings.avatar_path.clone()));
            }
        } else if self.logged_in() || (!self.settings.lastfm_user.is_empty() && !self.settings.lastfm_key.is_empty()) {
            let (user, key) = (self.settings.lastfm_user.clone(), self.settings.lastfm_key.trim().to_string());
            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                if let Ok(info) = lastfm::user_info(&key, &user) {
                    if !info.image.is_empty() {
                        run(&tx, &ctx, move |a| {
                            art_request(&mut a.art_pending, &a.art_tx, "avatar", ArtSrc::Url(info.image));
                        });
                    }
                }
            });
        }
    }

    pub fn save_all(&mut self) {
        config::save("settings.json", &self.settings);
        config::save("playlists.json", &self.playlists);
        self.share_lists();
        config::save("profiles.json", &self.profiles);
        config::save("matches.json", &self.matches);
        config::save("pending.json", &self.pending);
        config::save("cover_urls.json", &self.cover_urls);
        config::save("songflags.json", &self.flags);
        self.flags_dirty = false;
        self.settings_dirty = false;
        self.playlists_dirty = false;
        self.profiles_dirty = false;
        self.last_save = Instant::now();
    }

    /// Writes what is playing (song, position, queue) so the next start can pick it up.
    pub fn save_session(&self) {
        let paths = |v: &[Track]| v.iter().map(|t| t.path.clone()).collect::<Vec<_>>();
        let s = match &self.queue.current {
            Some(cur) => config::Session {
                current: cur.path.clone(),
                position: self.position(),
                context: paths(&self.queue.context),
                original: paths(&self.queue.original),
                pos: self.queue.pos,
                user: self.queue.user.iter().map(|t| t.path.clone()).collect(),
                shuffle: self.queue.shuffle,
                from_user: self.queue.from_user,
            },
            None => config::Session::default(),
        };
        config::save("session.json", &s);
    }

    /// Brings back the song and queue from the last session, paused at the saved position.
    fn restore_session(&mut self) {
        let s: config::Session = config::load("session.json");
        if s.current.is_empty() {
            return;
        }
        let find = |app: &Self, p: &str| app.by_path.get(p).and_then(|&i| app.library.get(i)).cloned();
        let Some(cur) = find(self, &s.current) else { return };
        if !std::path::Path::new(&cur.path).exists() {
            return;
        }
        let list = |app: &Self, v: &[String]| v.iter().filter_map(|p| find(app, p)).collect::<Vec<Track>>();
        let (context, original, user) = (list(self, &s.context), list(self, &s.original), list(self, &s.user));
        self.queue.context = context;
        self.queue.original = original;
        // tracks missing from the library shift indexes, so find the current song again
        let len = self.queue.context.len();
        self.queue.pos = self.queue.context.iter().position(|t| t.path == cur.path).or(s.pos.filter(|p| *p < len));
        self.queue.user = user.into();
        self.queue.shuffle = s.shuffle;
        self.queue.from_user = s.from_user;
        self.queue.current = Some(cur.clone());
        self.start_track(cur);
        if self.player.as_ref().map(|p| p.has_track()).unwrap_or(false) {
            // stop a little before the very end so "finish the rest" still has a rest
            let dur = self.duration();
            let pos = if dur > 5.0 { s.position.min(dur - 3.0) } else { s.position };
            if let Some(p) = self.player.as_mut() {
                if pos > 1.0 {
                    p.seek(pos);
                }
            }
            if !self.paused {
                self.toggle_pause();
            }
        }
        self.apply_identity();
    }

    /// Ctrl+R: saves everything, starts a fresh copy of the app and closes this one.
    pub fn restart(&mut self) {
        self.save_all();
        self.save_session();
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .args(std::env::args().skip(1))
                .env("SLOPPIFY_RESTART_DELAY_MS", "600")
                .spawn();
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.say("could not find the program to restart it");
        }
    }

    fn autosave(&mut self) {
        // while music plays, keep the resume point fresh in case the app is killed
        if self.queue.current.is_some() && !self.paused && self.last_session_save.elapsed() > Duration::from_secs(10) {
            self.save_session();
            self.last_session_save = Instant::now();
        }
        if (self.settings_dirty || self.playlists_dirty || self.profiles_dirty || self.flags_dirty)
            && self.last_save.elapsed() > Duration::from_secs(1)
        {
            self.save_all();
        }
    }

    pub fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::ScanProgress(n) => self.scan_count = n,
                Msg::ScanDone(tracks) => {
                    self.library = tracks;
                    self.merge_remote();
                    self.scanning = false;
                    self.rebuild_index();
                    config::save("library.json", &self.library);
                }
                Msg::Cover(path, img, remote) => {
                    // the lists may have given up on this album before the player found its cover
                    if let Some(key) = self.by_path.get(&path).and_then(|&i| self.library.get(i)).map(|t| t.art_key()) {
                        if !self.art.contains_key(&key) {
                            self.art_pending.insert(key.clone());
                            let _ = self.art_tx.send(ArtJob { key, src: ArtSrc::Audio(path.clone()) });
                        }
                    }
                    if self.queue.current.as_ref().map(|t| t.path.as_str()) == Some(path.as_str()) {
                        if let Some(i) = img {
                            self.cover_color = gfx::dominant(&i);
                            self.cover_image = Some(i.clone());
                            self.cover_gen += 1;
                            self.cover = Some(self.ctx.load_texture("cover", i, egui::TextureOptions::LINEAR));
                            self.cover_remote = remote;
                            self.theme_dirty = true;
                        }
                    }
                }
                Msg::CoverFile(path, file) => {
                    if self.queue.current.as_ref().map(|t| t.path.as_str()) == Some(path.as_str()) {
                        self.cover_file = Some(file);
                        self.sync_media();
                    }
                }
                Msg::CoverUrl(path, url) => {
                    let current = self.queue.current.as_ref().map(|t| t.path.as_str()) == Some(path.as_str());
                    if self.cover_urls.get(&path) != Some(&url) {
                        self.cover_urls.insert(path, url);
                        self.settings_dirty = true;
                    }
                    if current {
                        self.sync_discord();
                    }
                }
                Msg::Lyrics(path, l) => {
                    if self.queue.current.as_ref().map(|t| t.path.as_str()) == Some(path.as_str()) {
                        self.lyrics = l;
                        self.lyrics_loading = false;
                    }
                }
                Msg::Matched(path, entry) => {
                    let manual = self.matches.get(&path).map(|m| m.manual).unwrap_or(false);
                    if let (Some(e), false) = (entry, manual) {
                        self.matches.insert(path, e);
                        config::save("matches.json", &self.matches);
                        self.sync_media();
                        self.sync_discord();
                    }
                }
                Msg::Results(r) => {
                    if let Some(w) = self.match_win.as_mut() {
                        w.results = r;
                        w.searching = false;
                    }
                }
                Msg::Art(key, img) => {
                    if img.is_none() {
                        // this song has no usable picture: try the other songs of the same album,
                        // then a cover address that was found online for one of them
                        if key.starts_with("album:") {
                            let n = self.art_tries.entry(key.clone()).or_insert(0);
                            let songs = || self.library.iter().filter(|t| t.art_key() == key);
                            let next = if *n < 8 { songs().nth(*n) } else { None };
                            if let Some(t) = next {
                                let _ = self.art_tx.send(ArtJob { key: key.clone(), src: ArtSrc::Audio(t.path.clone()) });
                                *n += 1;
                            } else if *n < 100 {
                                if let Some(u) = songs().find_map(|t| self.cover_urls.get(&t.path).filter(|u| u.starts_with("http"))) {
                                    let _ = self.art_tx.send(ArtJob { key: key.clone(), src: ArtSrc::Url(u.clone()) });
                                }
                                *n = 100;
                            }
                        }
                    }
                    if let Some(i) = img {
                        if self.art.len() > 400 {
                            let keep: Vec<String> = self
                                .art
                                .keys()
                                .filter(|k| !k.starts_with("album:") && !k.starts_with("row:"))
                                .cloned()
                                .collect();
                            let old: Vec<String> = self.art.keys().filter(|k| !keep.contains(k)).cloned().collect();
                            for k in old {
                                self.art.remove(&k);
                                self.art_pending.remove(&k);
                            }
                        }
                        if key.starts_with("album:") || key.starts_with("pl:") {
                            if let Some(col) = gfx::dominant(&i) {
                                self.art_color.insert(key.clone(), col);
                            }
                        }
                        let tex = self.ctx.load_texture(&key, i, egui::TextureOptions::LINEAR);
                        self.art.insert(key, tex);
                    }
                }
                Msg::Status(s) => self.say(s),
                Msg::Media(e) => self.handle_media(e),
                Msg::Run(f) => f(self),
            }
        }
    }

    fn advance_after_transition(&mut self) {
        let promoted = self.player.as_mut().map(|p| p.promote()).unwrap_or(false);
        match self.queue.next(false) {
            Some(t) => {
                let same = self.player.as_ref().and_then(|p| p.current_path()).as_deref() == Some(t.path.as_str());
                if promoted && same {
                    self.begin_track(t);
                } else {
                    self.start_track(t);
                }
            }
            None => {
                if let Some(p) = self.player.as_mut() {
                    p.stop();
                }
                self.paused = true;
                self.sync_discord();
                self.sync_media();
            }
        }
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let (fade, cf, gapless) = (self.settings.fade_ms, self.settings.crossfade_ms, self.settings.gapless);
        let exp = self.settings.volume_exp;
        let pause_fade = self.settings.pause_fade_ms;
        self.dance_tick(dt.min(0.1));
        if let Some(p) = self.player.as_mut() {
            p.fade_ms = fade;
            p.pause_fade_ms = pause_fade;
            if (p.exp - exp).abs() > 0.001 {
                p.set_exp(exp);
            }
            p.set_eq(self.settings.eq_on, self.settings.eq_bands);
        }
        let has = self.player.as_ref().map(|p| p.has_track()).unwrap_or(false);
        if self.queue.current.is_none() || !has {
            return;
        }
        if !self.paused {
            self.played += dt.min(1.0);
        }
        // two neighbouring songs of the same group are one piece: never crossfade them, always have the next one ready
        let in_group_next = self.settings.group_seamless && {
            let cur_g = self.queue.current.as_ref().and_then(|t| self.queue.group_id(&t.path));
            let next_g = self.queue.peek_next().and_then(|t| self.queue.group_id(&t.path));
            cur_g.is_some() && cur_g == next_g
        };
        let want = if gapless || cf > 0 || in_group_next { self.queue.peek_next().map(|t| t.path) } else { None };
        let (dur, pos, paused) = (self.duration(), self.position(), self.paused);
        let mut action = 0;
        if let Some(p) = self.player.as_mut() {
            // songs that run straight into each other also lose the silence at the join
            p.set_trim(in_group_next || (gapless && cf == 0));
            match &want {
                Some(w) => p.preload(w),
                None => p.clear_next(),
            }
            let remaining = dur - pos;
            if cf > 0 && !in_group_next && !paused && p.next_path().is_some() && dur > 0.0 && remaining > 0.0 && remaining <= cf as f32 / 1000.0 {
                p.begin_crossfade(cf);
                action = 1;
            } else if p.current_finished() {
                action = if p.next_started() { 1 } else { 2 };
            }
        }
        match action {
            1 => self.advance_after_transition(),
            2 => self.next_track(false),
            _ => {}
        }
        // a listen counts after half the song, or four minutes of a long one
        if !self.counted {
            let dur = self.duration();
            if dur > 0.0 && self.played >= (dur * 0.5).min(240.0) {
                self.counted = true;
                if let Some(t) = self.queue.current.as_ref() {
                    let stat = self.plays.entry(t.path.clone()).or_default();
                    stat.count += 1;
                    stat.last = now_unix() as u64;
                    config::save("plays.json", &self.plays);
                }
            }
        }
        if !self.scrobbled && self.settings.scrobble && self.scrobbling() {
            let dur = self.duration();
            if dur >= 30.0 && self.played >= (dur * 0.5).min(240.0) {
                self.scrobbled = true;
                self.scrobble_now();
            }
        }
    }

    pub fn background_tick(&mut self) {
        self.poll();
        self.tick();
        self.autosave();
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        // works even while a text box has focus (ctrl+R does nothing in a text box)
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::R)) {
            self.restart();
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        // F11 opens / closes the fullscreen player, Escape closes it
        let (f11, esc) = ctx.input(|i| (i.key_pressed(egui::Key::F11), i.key_pressed(egui::Key::Escape)));
        if f11 {
            self.set_fs(!self.fs_open);
        } else if esc {
            // Escape closes the window on top first, then fullscreen
            if !self.close_dialog() && self.fs_open {
                self.set_fs(false);
            }
        }
        let (space, next, prev, up, down) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowLeft),
                i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowUp),
                i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowDown),
            )
        });
        if space {
            self.toggle_pause();
        }
        if next {
            self.next_track(true);
        }
        if prev {
            self.prev_track();
        }
        let vol = self.settings.volume;
        if up {
            self.set_volume(vol + 0.05);
        }
        if down {
            self.set_volume(vol - 0.05);
        }
    }

    /// Closes one open pop-up window, like its "cancel" would. False when there was none.
    fn close_dialog(&mut self) -> bool {
        if self.confirm_delete.take().is_some() || self.share.take().is_some() || self.song_info.take().is_some() {
            return true;
        }
        if self.match_win.take().is_some() || self.meta_win.take().is_some() {
            return true;
        }
        if !self.dropped.is_empty() {
            self.dropped.clear();
            return true;
        }
        false
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let files: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref().map(|p| p.to_string_lossy().to_string()))
                .collect()
        });
        if files.is_empty() {
            return;
        }
        let pointer = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
        let mut songs = Vec::new();
        for f in files {
            if f.to_lowercase().ends_with(".zcfg") {
                self.import_profile(&f);
            } else if library::read_one(&f).is_some() {
                songs.push(f);
            }
        }
        if songs.is_empty() {
            return;
        }
        let mut idx = Vec::new();
        for f in songs {
            if !self.by_path.contains_key(&f) {
                if let Some(mut t) = library::read_one(&f) {
                    t.apply_fix(self.settings.split_artists, &self.settings.artist_keep);
                    self.library.push(t);
                    self.settings.extra_files.push(f.clone());
                    self.settings_dirty = true;
                    self.rebuild_index();
                }
            }
            if let Some(&i) = self.by_path.get(&f) {
                idx.push(i);
            }
        }
        let target = pointer
            .and_then(|p| self.playlist_rects.iter().find(|(_, r)| r.contains(p)).map(|(i, _)| *i))
            .or(if let View::Playlist(i) = self.view { Some(i) } else { None });
        match target {
            Some(pl) => self.apply(Act::AddToPlaylist(pl, idx)),
            None => {
                self.dropped = idx.iter().filter_map(|&i| self.library.get(i).map(|t| t.path.clone())).collect();
                self.say("added to your library");
            }
        }
    }

    pub fn update_ui(&mut self, ctx: &egui::Context) {
        self.handle_keys(ctx);
        self.handle_drops(ctx);
        self.refresh_views();
        if self.ui.font_path != self.applied_font {
            match theme::apply_font(ctx, &self.ui.font_path) {
                Ok(()) => {}
                Err(e) => {
                    self.say(e);
                    self.ui.font_path.clear();
                    let _ = theme::apply_font(ctx, "");
                }
            }
            self.applied_font = self.ui.font_path.clone();
        }
        if self.theme_dirty {
            let dynamic = if self.ui.dynamic_color || self.ui.dynamic_accent { self.cover_color } else { None };
            theme::apply(ctx, &self.ui, dynamic);
            self.theme_dirty = false;
        }
        if !self.status.is_empty() && self.status_at.elapsed() > Duration::from_secs(5) {
            self.status.clear();
        }
        self.draw(ctx);
        if !self.paused && self.queue.current.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

pub struct Shell(pub Arc<Mutex<App>>);

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        a.update_ui(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let mut a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        a.keep_ui_draft(true);
        a.save_all();
        a.save_session();
        a.discord.quit();
    }
}

#[allow(dead_code)]
pub fn unused(_: Sticker) {}


/// The native window handle: Windows needs it for the media keys / "now playing" overlay.
#[allow(unused_variables)]
fn window_hwnd(cc: &eframe::CreationContext) -> Option<*mut std::ffi::c_void> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                return Some(w.hwnd.get() as *mut std::ffi::c_void);
            }
        }
    }
    None
}
