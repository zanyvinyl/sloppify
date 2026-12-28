use crate::config::{self, Repeat, Settings, Sticker, UiProfile};
use crate::dialog;
use crate::discord::{Discord, Presence};
use crate::engine::Engine;
use crate::gfx::{self, Anim, Fx};
use crate::lastfm::{self, Creds, Match, MatchEntry, Recent, ScrobbleEntry, Top, UserInfo};
use crate::library::{self, Song, Track};
use crate::listfile;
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

mod playback;
mod playlists;
mod profiles;
mod remote;
mod session;
pub use playlists::Imported;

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
    ScanDone(Vec<Song>),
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
    /// the colours of the theme
    Global,
    Buttons,
    Text,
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
    /// where its songs are in the library
    pub songs: Vec<usize>,
}

pub struct ArtistInfo {
    pub name: String,
    /// where the songs are in the library (a song by several artists is with each of them)
    pub songs: Vec<usize>,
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
    /// part of it comes from the public page, which has no play counts and no periods
    pub public: bool,
    /// the recent songs are the ones played in this app
    pub recent_here: bool,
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
    /// None: the liked songs
    ExportPlaylist(Option<usize>),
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
    /// fingerprint of the queue in session.json
    session_saved: Option<u64>,
    /// when the window was last drawn
    drawn_at: Instant,
    last_cleanup: Instant,
    /// bringing back the last session: get the song ready but stay quiet
    restoring: bool,
    /// the song that is ready was not reported to last.fm as "now playing" yet
    announce_later: bool,
    pub force_panel_width: bool,
    /// `force_panel_width` as it was when this frame started
    pub panel_width_forced: bool,
    /// the volume to go back to after muting
    pub unmute_volume: f32,
    pub fonts: Vec<(String, String)>,
    pub font_filter: String,
    pub applied_font: String,

    pub library: Vec<Song>,
    pub by_path: HashMap<String, usize>,
    pub albums: Vec<AlbumInfo>,
    /// where an album is in `albums`, by its key
    pub album_at: HashMap<String, usize>,
    pub artists: Vec<ArtistInfo>,
    /// the songs added last (for the home page)
    pub newest: Vec<usize>,
    pub scanning: bool,
    /// something changed while a scan was running: do another one right after it
    rescan_again: bool,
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
    /// the sound devices (the name to choose one by, the name to show), once the settings were opened
    pub devices: Option<Vec<(String, String)>>,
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
    /// the window after importing a playlist
    pub imported: Option<Imported>,
    /// waveforms of recently played songs (empty while one is being worked out)
    pub waves: HashMap<String, Arc<Vec<f32>>>,
    pub started_unix: i64,
    pub seeking: Option<f32>,

    pub matches: HashMap<String, MatchEntry>,
    pub pending: Vec<ScrobbleEntry>,
    /// the listens in `pending` are being sent right now
    sending: bool,
    pub cover_urls: HashMap<String, String>,
    pub cover_urls_dirty: bool,
    pub match_win: Option<MatchWin>,
    pub meta_win: Option<MetaWin>,
    pub tools: crate::ui::ToolsState,
    pub update: crate::update::State,
    pub keep_text: String,
    pub lastfm_token: Option<String>,

    pub cover: Option<egui::TextureHandle>,
    /// the full cover picture (for the album-cover background) and a counter that changes with every cover
    pub cover_image: Option<Arc<egui::ColorImage>>,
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

    pub art: gfx::ArtCache,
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
    pub editor: crate::ui::editor::Editor,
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
    /// the clock of the elements that turn by themselves: it stands still with the music
    pub element_clock: f64,
    pub element_seen: f64,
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
    config::cache_dir().join("covers").join(format!("{:x}.jpg", md5::compute(path.as_bytes())))
}

/// reads it back (older versions wrote png files, several times the size)
fn load_saved_cover(path: &str, max: u32) -> Option<([usize; 2], Vec<u8>)> {
    let f = saved_cover(path);
    library::load_image_file(&f.to_string_lossy(), max).or_else(|| library::load_image_file(&f.with_extension("png").to_string_lossy(), max))
}

/// Keeps the folder with the covers from growing forever: the ones that were not played for the longest time go.
fn trim_saved_covers(dir: &std::path::Path, keep: usize) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, std::path::PathBuf)> =
        list.flatten().filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, e.path()))).collect();
    if files.len() <= keep {
        return;
    }
    files.sort_unstable();
    for (_, f) in &files[..files.len() - keep] {
        let _ = std::fs::remove_file(f);
    }
}

fn deliver_cover(tx: &Sender<Msg>, ctx: &egui::Context, path: &str, size: [usize; 2], rgba: Vec<u8>, remote: bool) {
    // shown first, written to the disk (for the system's media overlay) after that
    let img = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
    let _ = tx.send(Msg::Cover(path.to_string(), Some(img), remote));
    ctx.request_repaint();
    let f = saved_cover(path);
    let _ = std::fs::create_dir_all(config::cache_dir().join("covers"));
    let Some(img) = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, rgba) else { return };
    if image::DynamicImage::ImageRgba8(img).into_rgb8().save(&f).is_ok() {
        let _ = std::fs::remove_file(f.with_extension("png"));
        let _ = tx.send(Msg::CoverFile(path.to_string(), f.to_string_lossy().to_string()));
        ctx.request_repaint();
    }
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
                        .or_else(|| load_saved_cover(p, 256)),
                    ArtSrc::Image(p) => library::load_image_file(p, 512),
                    ArtSrc::Url(u) => lastfm::download(u).and_then(|b| library::decode_square(&b, 256)),
                };
                let img = r.map(|(s, rgba)| egui::ColorImage::from_rgba_unmultiplied(s, &rgba));
                let _ = tx.send(Msg::Art(job.key, img));
                ctx.request_repaint();
            }
            // pictures from the network have their own thread: a slow server never holds up local ones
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
                    let far = match &job.src {
                        ArtSrc::Audio(p) => crate::remote::is_remote(p),
                        ArtSrc::Url(_) => true,
                        ArtSrc::Image(_) => false,
                    };
                    if far {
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

        let mut library: Vec<Song> = config::load("library.json");
        library::fix_all(&mut library, settings.split_artists, &settings.artist_keep);
        let playlists: Playlists = config::load("playlists.json");
        let groups: Vec<Vec<String>> = config::load("groups.json");
        let mut matches: HashMap<String, MatchEntry> = config::load("matches.json");
        // Automatic matches without an album or a real cover came from an unreadable page (older versions kept
        // those): the song is looked up again when it plays.
        matches.retain(|_, m| m.manual || lastfm::real_cover(&m.cover_url) || (m.cover_url.is_empty() && !m.album.is_empty()));
        let pending: Vec<ScrobbleEntry> = config::load("pending.json");
        let mut cover_urls: HashMap<String, String> = config::load("cover_urls.json");
        // "nothing found" may only have been a network problem: ask again after a restart
        cover_urls.retain(|_, u| u != "none");
        // a stand-in for a missing cover was once taken for the cover, and kept as the picture of the song
        cover_urls.retain(|path, u| {
            let star = lastfm::is_star(u);
            if star {
                let _ = std::fs::remove_file(saved_cover(path));
                let _ = std::fs::remove_file(saved_cover(path).with_extension("png"));
            }
            !star
        });

        let player = Some(Engine::new(settings.volume, settings.volume_exp, &settings.output_device));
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
            session_saved: None,
            drawn_at: Instant::now(),
            last_cleanup: Instant::now(),
            restoring: false,
            announce_later: false,
            force_panel_width: true,
            panel_width_forced: false,
            unmute_volume: 0.0,
            fonts: vec![],
            font_filter: String::new(),
            applied_font: String::new(),
            library,
            by_path: HashMap::new(),
            albums: vec![],
            album_at: HashMap::new(),
            artists: vec![],
            newest: vec![],
            scanning: false,
            rescan_again: false,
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
            devices: None,
            paused: true,
            last_tick: Instant::now(),
            played: 0.0,
            scrobbled: false,
            counted: false,
            plays: config::load("plays.json"),
            song_info: None,
            share: None,
            imported: None,
            waves: HashMap::new(),
            started_unix: 0,
            seeking: None,
            matches,
            pending,
            sending: false,
            cover_urls,
            cover_urls_dirty: false,
            match_win: None,
            meta_win: None,
            tools: Default::default(),
            update: Default::default(),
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
            // about 250 album covers
            art: gfx::ArtCache::new(64 * 1024 * 1024),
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
            editor: Default::default(),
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
            element_clock: 0.0,
            element_seen: 0.0,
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
        if app.settings.update_check {
            app.check_update(true);
        }
        app.open_panels = [app.ui.show_right_panel, false, false];
        std::thread::spawn(|| trim_saved_covers(&config::cache_dir().join("covers"), 1500));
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
        // nothing dances while the window is minimized or hidden
        let seen = self.drawn_at.elapsed() < Duration::from_millis(500);
        let (level, beats, active) = match self.player.as_ref() {
            Some(p) if seen && !self.paused && p.has_track() => (p.level(), p.beats(), true),
            Some(p) => (0.0, p.beats(), false),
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

    /// the elements are still sinking back to rest after the music stopped
    pub fn is_settling(&self) -> bool {
        const REST: f32 = 0.004;
        self.dance_level > REST || self.audio.bands.iter().chain(self.audio.wave.iter()).any(|v| v.abs() > REST)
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
        library::fix_all(&mut self.library, self.settings.split_artists, &self.settings.artist_keep);
        self.rebuild_index();
    }

    /// Has to be called whenever songs were added, removed, moved or changed.
    pub fn rebuild_index(&mut self) {
        // the selection is a list of places, and the songs may have moved
        let marked: Vec<String> = if self.selected.is_empty() {
            Vec::new()
        } else {
            self.by_path.iter().filter(|(_, i)| self.selected.contains(i)).map(|(p, _)| p.clone()).collect()
        };
        self.by_path = self.library.iter().enumerate().map(|(i, t)| (t.path.clone(), i)).collect();
        self.selected = marked.iter().filter_map(|p| self.by_path.get(p).copied()).collect();
        self.sel_anchor = None;
        let mut albums: HashMap<String, AlbumInfo> = HashMap::new();
        for (i, t) in self.library.iter().enumerate() {
            let key = t.album_key();
            match albums.get_mut(&key) {
                Some(a) => a.songs.push(i),
                None => {
                    let name = if t.album.is_empty() { "Unknown Album".into() } else { t.album.clone() };
                    let artist = t.shown_album_artist().to_string();
                    albums.insert(key.clone(), AlbumInfo { key, name, artist, songs: vec![i] });
                }
            }
        }
        let mut artists: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, names) in library::artists_of(&self.library, self.settings.split_artists, &self.settings.artist_keep).into_iter().enumerate() {
            for name in names {
                artists.entry(name).or_default().push(i);
            }
        }
        let mut artists: Vec<ArtistInfo> = artists.into_iter().map(|(name, songs)| ArtistInfo { name, songs }).collect();
        // (the exact spelling decides between names that only differ in case, so the order is always the same)
        artists.sort_by_cached_key(|a| (a.name.to_lowercase(), a.name.clone()));
        self.artists = artists;
        let mut albums: Vec<AlbumInfo> = albums.into_values().collect();
        albums.sort_by_cached_key(|a| (a.artist.to_lowercase(), a.name.to_lowercase(), a.key.clone()));
        self.album_at = albums.iter().enumerate().map(|(i, a)| (a.key.clone(), i)).collect();
        self.albums = albums;
        let mut newest: Vec<usize> = (0..self.library.len()).collect();
        newest.sort_by_key(|&i| std::cmp::Reverse(self.library[i].mtime));
        newest.truncate(12);
        self.newest = newest;
        self.data_version += 1;
        self.share_library();
    }

    /// The songs of an album, as places in the library.
    pub fn album_songs(&self, key: &str) -> &[usize] {
        self.album_at.get(key).and_then(|&i| self.albums.get(i)).map(|a| a.songs.as_slice()).unwrap_or_default()
    }

    /// The songs that share a small cover picture (see `Track::art_key`).
    fn art_songs(&self, key: &str) -> Vec<usize> {
        let Some(key) = key.strip_prefix("album:") else { return Vec::new() };
        match self.album_songs(key) {
            // a song without an album has a picture of its own: the path is part of the key
            [] => key.rsplit_once('\u{1f}').and_then(|(_, p)| self.by_path.get(p)).copied().into_iter().collect(),
            songs => songs.to_vec(),
        }
    }

    /// pictures that could not be loaded are asked for again (after a scan, a tag change or connecting)
    pub fn retry_missing_art(&mut self) {
        let art = &self.art;
        self.art_pending.retain(|k| art.contains_key(k));
        self.art_tries.clear();
    }

    pub fn rescan(&mut self) {
        if self.scanning {
            // (the folders may be different by now)
            self.rescan_again = true;
            return;
        }
        self.scanning = true;
        self.scan_count = 0;
        let dirs = self.settings.music_dirs.clone();
        let extra = self.settings.extra_files.clone();
        let (en, keep) = (self.settings.split_artists, self.settings.artist_keep.clone());
        let cache: HashMap<String, Song> = self.library.iter().map(|t| (t.path.clone(), t.clone())).collect();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut tracks = library::scan(&dirs, &extra, &cache, |n| {
                let _ = tx.send(Msg::ScanProgress(n));
                ctx.request_repaint();
            });
            library::fix_all(&mut tracks, en, &keep);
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
            View::Album(key) => self.album_songs(key).to_vec(),
            View::Artist(name) => self.artists.iter().find(|a| a.name == *name).map(|a| a.songs.clone()).unwrap_or_default(),
            _ => vec![],
        };
        let q = self.search.trim().to_lowercase();
        if !q.is_empty() {
            let words: Vec<&str> = q.split_whitespace().collect();
            v.retain(|&i| library::has_words(&lib[i].hay, &words));
        }
        let keep = matches!(self.view, View::Playlist(_) | View::Liked) && self.sort == Sort::Default;
        if !keep {
            match self.sort {
                Sort::Default => v.sort_by(|&a, &b| lib[a].sort_key.cmp(&lib[b].sort_key)),
                Sort::Title => v.sort_by_cached_key(|&i| lib[i].title.to_lowercase()),
                Sort::Artist => v.sort_by_cached_key(|&i| (lib[i].artist.to_lowercase(), lib[i].sort_key.clone())),
                Sort::Album => {
                    v.sort_by_cached_key(|&i| (lib[i].album.to_lowercase(), lib[i].disc(), lib[i].track_no, lib[i].title.to_lowercase()))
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
            let a = self.anims.get(&key)?;
            a.used.set(Instant::now());
            if a.animated() {
                // back when the next picture is due, not earlier
                self.ctx.request_repaint_after(a.next_change(self.ctx.input(|i| i.time)));
            }
            return Some(a);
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
        Some((a.at(t).id(), a.size))
    }

    pub fn icon_tex(&mut self, name: &str) -> Option<(egui::TextureId, [usize; 2], bool)> {
        let path = self.ui.icons.get(name)?.clone();
        let t = self.ctx.input(|i| i.time);
        let a = self.anim(&path, 128, 0.0)?;
        Some((a.at(t).id(), a.size, a.animated()))
    }

    pub fn open_match_win(&mut self, i: usize) {
        let Some(t) = self.library.get(i).cloned() else { return };
        let (artist, title, album) = self.meta(&t);
        self.match_win = Some(MatchWin {
            path: t.path.clone(),
            artist,
            title,
            album,
            results: vec![],
            searching: false,
        });
    }

    pub fn rematch(&mut self, path: &str) {
        self.matches.remove(path);
        self.cover_urls_dirty |= self.cover_urls.remove(path).is_some();
        config::save_compact("matches.json", &self.matches);
        if let Some(t) = self.queue.current.clone() {
            if t.path == path {
                self.begin_track_refresh(t);
            }
        }
    }

    pub fn begin_track_refresh(&mut self, t: Song) {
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
            Act::ExportPlaylist(i) => self.export_playlist(i),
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

    pub fn fetch_profile(&mut self) {
        let user = self.settings.lastfm_user.clone();
        let key = self.settings.lastfm_key.trim().to_string();
        if user.is_empty() {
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
            // last.fm wants a Pro subscription for some of these now. The public page has the rest for everybody.
            let public = info.is_err() || ta.is_err() || tt.is_err() || tl.is_err();
            let (mut page, mut why) = (crate::lfmweb::UserPage::default(), None);
            if public {
                match crate::lfmweb::user_page(&user) {
                    Ok(p) => page = p,
                    Err(e) => why = Some(e),
                }
            }
            run(&tx, &ctx, move |a| {
                a.prof.loading = false;
                a.prof.loaded_for = user;
                a.prof.public = ta.is_err() || tt.is_err() || tl.is_err();
                a.prof.error = why.unwrap_or_default();
                if let Some(i) = info.ok().or(page.info) {
                    a.prof.info = Some(i);
                }
                // (visitors do not get to see the latest songs, but the app knows what it played itself)
                a.prof.recent_here = recent.is_err();
                let (r, pages, total) = recent.unwrap_or_else(|_| (a.played_here(50), 1, 0));
                a.prof.recent = r;
                a.prof.recent_page = 1;
                a.prof.recent_pages = pages;
                a.prof.recent_total = total;
                a.prof.top_artists = ta.unwrap_or(page.artists);
                a.prof.top_tracks = tt.unwrap_or(page.tracks);
                a.prof.top_albums = tl.unwrap_or(page.albums);
            });
        });
    }

    /// the songs this app played last
    fn played_here(&self, most: usize) -> Vec<Recent> {
        let mut list: Vec<(&Song, u64)> = self.library.iter().filter_map(|t| Some((t, self.plays.get(&t.path)?.last))).filter(|(_, last)| *last > 0).collect();
        list.sort_by_key(|(_, last)| std::cmp::Reverse(*last));
        list.truncate(most);
        list.into_iter()
            .map(|(t, last)| {
                let (artist, title, album) = self.meta(t);
                Recent { artist, title, album, ts: last as i64, now: false }
            })
            .collect()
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
        } else if !self.settings.lastfm_user.is_empty() {
            let (user, key) = (self.settings.lastfm_user.clone(), self.settings.lastfm_key.trim().to_string());
            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let info = lastfm::user_info(&key, &user).ok().or_else(|| crate::lfmweb::user_page(&user).ok()?.info);
                if let Some(info) = info {
                    if !info.image.is_empty() {
                        run(&tx, &ctx, move |a| {
                            art_request(&mut a.art_pending, &a.art_tx, "avatar", ArtSrc::Url(info.image));
                        });
                    }
                }
            });
        }
    }

    /// Puts a finished scan into the library.
    fn scan_done(&mut self, mut tracks: Vec<Song>) {
        self.scanning = false;
        // songs that were dropped onto the window while the scan was running are not in its list
        let found: HashSet<&str> = tracks.iter().map(|t| t.path.as_str()).collect();
        let missed: Vec<Song> = self
            .settings
            .extra_files
            .iter()
            .filter(|p| !found.contains(p.as_str()) && std::path::Path::new(p).is_file())
            .filter_map(|p| self.library.get(*self.by_path.get(p)?).cloned())
            .collect();
        tracks.extend(missed);
        tracks.sort_by(|a, b| a.path.cmp(&b.path));
        let before = std::mem::replace(&mut self.library, tracks);
        self.merge_remote();
        // most scans find nothing new: then there is nothing to work out or write either
        if self.library != before {
            self.rebuild_index();
            config::save_compact("library.json", &self.library);
        }
        if std::mem::take(&mut self.rescan_again) {
            self.rescan();
        }
    }

    pub fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::ScanProgress(n) => self.scan_count = n,
                Msg::ScanDone(tracks) => self.scan_done(tracks),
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
                            let i = Arc::new(i);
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
                        self.cover_urls_dirty = true;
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
                        config::save_compact("matches.json", &self.matches);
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
                            let list = self.art_songs(&key);
                            let songs = || list.iter().map(|&i| &self.library[i]);
                            let n = self.art_tries.entry(key.clone()).or_insert(0);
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
                        if key.starts_with("album:") || key.starts_with("pl:") {
                            if let Some(col) = gfx::dominant(&i) {
                                self.art_color.insert(key.clone(), col);
                            }
                        }
                        let tex = self.ctx.load_texture(&key, i, egui::TextureOptions::LINEAR);
                        for k in self.art.insert(key, tex) {
                            self.art_pending.remove(&k);
                        }
                    }
                }
                Msg::Status(s) => self.say(s),
                Msg::Media(e) => self.handle_media(e),
                Msg::Run(f) => f(self),
            }
        }
    }

    /// Returns how long to wait before the next one.
    pub fn background_tick(&mut self) -> Duration {
        self.poll();
        self.tick();
        self.autosave();
        // the end of a song has to be noticed right away; with nothing playing there is only the odd message
        Duration::from_millis(if self.paused && !self.is_settling() { 50 } else { 20 })
    }

    /// Lets go of pictures that were not drawn for a while (another profile's stickers, a closed page, ...).
    /// Called at the end of a frame, when everything that is still on the screen has just been drawn.
    fn drop_unused_pictures(&mut self) {
        if self.last_cleanup.elapsed() < Duration::from_secs(5) {
            return;
        }
        self.last_cleanup = Instant::now();
        self.editor_park();
        let old: Vec<String> = self.anims.iter().filter(|(_, a)| a.used.get().elapsed() > Duration::from_secs(20)).map(|(k, _)| k.clone()).collect();
        for k in old {
            self.anims.remove(&k);
            self.anim_pending.remove(&k);
        }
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
        if self.imported.take().is_some() || self.match_win.take().is_some() || self.meta_win.take().is_some() {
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
        let before = self.library.len();
        for f in files {
            if f.to_lowercase().ends_with(".zcfg") {
                self.import_profile(&f);
            } else if listfile::is_list(&f) {
                self.import_playlist(&f);
            } else if self.by_path.contains_key(&f) {
                songs.push(f);
            } else if let Some(mut t) = library::read_one(&f) {
                t.apply_fix(self.settings.split_artists, &self.settings.artist_keep);
                self.library.push(t.into());
                if !self.settings.extra_files.contains(&f) {
                    self.settings.extra_files.push(f.clone());
                }
                self.settings_dirty = true;
                songs.push(f);
            }
        }
        if songs.is_empty() {
            return;
        }
        if self.library.len() > before {
            self.rebuild_index();
        }
        let idx: Vec<usize> = songs.iter().filter_map(|f| self.by_path.get(f).copied()).collect();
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
        self.drawn_at = Instant::now();
        // whoever sent a message also asked for this frame, so it has to show the result
        self.poll();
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
        self.drop_unused_pictures();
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
