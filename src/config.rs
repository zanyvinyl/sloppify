use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Tests never touch the real settings: each run has a folder of its own.
#[cfg(test)]
fn home(kind: &str, _real: Option<PathBuf>) -> PathBuf {
    std::env::temp_dir().join(format!("sloppify-test-{}", std::process::id())).join(kind)
}

#[cfg(not(test))]
fn home(_kind: &str, real: Option<PathBuf>) -> PathBuf {
    real.unwrap_or_else(|| PathBuf::from(".")).join("sloppify")
}

// (looked up and created once: these are asked for many times a second)
pub fn dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = home("config", dirs::config_dir());
        let _ = std::fs::create_dir_all(&d);
        d
    })
    .clone()
}

pub fn cache_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = home("cache", dirs::cache_dir());
        let _ = std::fs::create_dir_all(&d);
        d
    })
    .clone()
}

/// How often one song has been listened to, and when it last was (unix seconds).
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct PlayStat {
    pub count: u32,
    pub last: u64,
}

pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    let path = dir().join(name);
    let Ok(s) = std::fs::read_to_string(&path) else { return T::default() };
    match serde_json::from_str(&s) {
        Ok(v) => v,
        Err(_) => {
            // keep the unreadable file instead of letting the next save overwrite it with defaults
            let _ = std::fs::rename(&path, dir().join(format!("{name}.corrupt")));
            T::default()
        }
    }
}

/// The last session. The place in it comes from the small file, unless something (an older version of the app)
/// wrote the big one after it.
pub fn load_session() -> Session {
    let mut s: Session = load("session.json");
    let written = |name: &str| std::fs::metadata(dir().join(name)).and_then(|m| m.modified()).ok();
    if let (Some(now), Some(all)) = (written("session_now.json"), written("session.json")) {
        if now >= all {
            let n: SessionNow = load("session_now.json");
            (s.current, s.position, s.pos, s.from_user) = (n.current, n.position, n.pos, n.from_user);
        }
    }
    s
}

/// Settings people may want to look at or edit: written with line breaks.
pub fn save<T: Serialize>(name: &str, value: &T) {
    replace_file(name, |out| serde_json::to_writer_pretty(out, value).is_ok());
}

/// Long lists (songs, the queue, matches): the same, without the spaces and line breaks.
pub fn save_compact<T: Serialize>(name: &str, value: &T) {
    replace_file(name, |out| serde_json::to_writer(out, value).is_ok());
}

/// Written straight to a new file that then takes the old one's place, so neither the whole text has to fit
/// in memory nor can a crash halfway leave a broken file behind.
fn replace_file(name: &str, write: impl FnOnce(&mut dyn Write) -> bool) {
    let tmp = dir().join(format!("{name}.tmp"));
    let file = std::fs::File::create(&tmp).or_else(|_| {
        // the folder may have been deleted while the app was running
        std::fs::create_dir_all(dir())?;
        std::fs::File::create(&tmp)
    });
    let Ok(file) = file else { return };
    // only the user may read these files (they can hold login keys); Windows keeps files per user already
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    let mut out = std::io::BufWriter::with_capacity(64 * 1024, file);
    let ok = write(&mut out) && out.flush().is_ok();
    drop(out);
    if ok {
        let _ = std::fs::rename(tmp, dir().join(name));
    } else {
        let _ = std::fs::remove_file(tmp);
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub music_dirs: Vec<String>,
    pub extra_files: Vec<String>,
    pub lastfm_key: String,
    pub lastfm_secret: String,
    pub lastfm_user: String,
    pub lastfm_session: String,
    pub scrobble: bool,
    pub auto_match: bool,
    pub fetch_lyrics_online: bool,
    pub discord_enabled: bool,
    /// master switch for sharing activity: discord presence and last.fm now-playing / scrobbles
    pub activity_enabled: bool,
    /// share the library over http (see server.rs)
    pub server_enabled: bool,
    pub server_port: u16,
    pub server_password: String,
    /// other devices may also download this computer's playlists
    pub share_playlists: bool,
    /// another computer's server whose songs are added to the library
    pub remote_url: String,
    pub remote_password: String,
    /// per album: true = use the animated cover, false = use the normal cover (missing = follow the fullscreen setting)
    pub anim_pref: BTreeMap<String, bool>,
    pub discord_app_id: String,
    pub discord_name: String,
    pub discord_status: u8,
    pub discord_details: String,
    pub discord_state: String,
    pub discord_large_text: String,
    pub discord_cover: bool,
    pub volume: f32,
    pub volume_exp: f32,
    /// the sound device to play on (empty: the one the system uses)
    pub output_device: String,
    /// what that one is called, for when it is not connected
    pub output_name: String,
    pub eq_on: bool,
    /// gain of each equalizer band in dB
    pub eq_bands: [f32; crate::eq::BANDS],
    pub shuffle: bool,
    pub repeat: Repeat,
    pub fade_ms: u32,
    pub crossfade_ms: u32,
    pub gapless: bool,
    /// songs in the same group play straight into each other: no gap, no crossfade, no fade
    pub group_seamless: bool,
    /// remember the song and position when the app closes and offer them again on the next start
    pub resume_session: bool,
    /// what others see while a private song plays: 0 = a placeholder, 1 = nothing at all
    pub private_mode: u8,
    pub private_details: String,
    pub private_state: String,
    pub split_artists: bool,
    pub artist_keep: Vec<String>,
    pub avatar_mode: u8,
    pub avatar_path: String,
    pub pause_fade_ms: u32,
    pub active_profile: String,
    pub app_name: String,
    pub app_icon: String,
    /// the github repository updates come from (owner/name)
    pub update_repo: String,
    /// look for an update at every start
    pub update_check: bool,
}

impl Settings {
    /// Loads settings.json and carries over what changed between versions.
    pub fn load() -> Self {
        load("settings.json")
    }
}

impl Default for Settings {
    fn default() -> Self {
        let music = dirs::audio_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            music_dirs: if music.is_empty() { vec![] } else { vec![music] },
            extra_files: vec![],
            lastfm_key: String::new(),
            lastfm_secret: String::new(),
            lastfm_user: String::new(),
            lastfm_session: String::new(),
            scrobble: true,
            auto_match: true,
            fetch_lyrics_online: true,
            discord_enabled: false,
            activity_enabled: true,
            server_enabled: false,
            server_port: 8765,
            server_password: String::new(),
            share_playlists: false,
            remote_url: String::new(),
            remote_password: String::new(),
            anim_pref: BTreeMap::new(),
            discord_app_id: String::new(),
            discord_name: "sloppify".into(),
            discord_status: 1,
            discord_details: "{title}".into(),
            discord_state: "{artist}".into(),
            discord_large_text: "{album}".into(),
            discord_cover: true,
            volume: 0.7,
            volume_exp: 3.0,
            output_device: String::new(),
            output_name: String::new(),
            eq_on: false,
            eq_bands: [0.0; crate::eq::BANDS],
            shuffle: false,
            repeat: Repeat::Off,
            fade_ms: 200,
            crossfade_ms: 0,
            gapless: true,
            group_seamless: true,
            resume_session: true,
            private_mode: 0,
            private_details: "???".into(),
            private_state: String::new(),
            split_artists: true,
            artist_keep: vec!["AC/DC".into()],
            avatar_mode: 0,
            avatar_path: String::new(),
            pause_fade_ms: 70,
            active_profile: "default".into(),
            app_name: "sloppify".into(),
            app_icon: String::new(),
            update_repo: crate::update::ORIGINAL.into(),
            update_check: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Sticker {
    pub id: u64,
    pub path: String,
    pub anchor: String,
    pub x: f32,
    pub y: f32,
    /// pixel offset applied on top of the (possibly snapped) position
    pub off_x: f32,
    pub off_y: f32,
    pub scale: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub front: bool,
    pub origin: u8,
    pub dance: u8,
    pub dance_amount: f32,
    pub dance_bounce: f32,
    pub dance_squash: f32,
    pub snap: bool,
    pub kind: String,
    pub w: f32,
    pub h: f32,
    pub color: [u8; 3],
    pub color2: [u8; 3],
    pub gradient: bool,
    pub rainbow: bool,
    pub thickness: f32,
    pub count: u32,
    pub gap: f32,
    pub smooth: f32,
    pub gain: f32,
    pub mirror: bool,
    pub rounded: bool,
    pub text: String,
    pub font_size: f32,
    pub spin: f32,
    pub pixelate: f32,
    /// pixel-art palette size (0 = keep the picture's colours)
    pub pixel_colors: u32,
    /// which of "color", "color2", "tint" take the album cover colour
    pub cover_follow: BTreeSet<String>,
    pub glow: Glow,
    pub blur: f32,
    pub grayscale: bool,
    pub tint: Option<[u8; 3]>,
}

impl Default for Sticker {
    fn default() -> Self {
        Self {
            id: 0,
            path: String::new(),
            anchor: "window".into(),
            x: 0.5,
            y: 0.5,
            off_x: 0.0,
            off_y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            opacity: 1.0,
            front: true,
            origin: 0,
            dance: 0,
            dance_amount: 0.15,
            dance_bounce: 0.6,
            dance_squash: 0.3,
            snap: true,
            kind: "image".into(),
            w: 260.0,
            h: 80.0,
            color: [122, 69, 255],
            color2: [255, 120, 220],
            gradient: false,
            rainbow: false,
            thickness: 3.0,
            count: 32,
            gap: 0.25,
            smooth: 0.6,
            gain: 1.0,
            mirror: false,
            rounded: true,
            text: "{title} - {artist}".into(),
            font_size: 20.0,
            spin: 0.0,
            pixelate: 0.0,
            pixel_colors: 0,
            cover_follow: BTreeSet::new(),
            glow: Glow::default(),
            blur: 0.0,
            grayscale: false,
            tint: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct TextFx {
    pub shadow: bool,
    pub shadow_color: [u8; 3],
    pub shadow_alpha: f32,
    pub shadow_dx: f32,
    pub shadow_dy: f32,
    pub outline: bool,
    pub outline_color: [u8; 3],
    pub outline_alpha: f32,
    pub outline_width: f32,
}

impl Default for TextFx {
    fn default() -> Self {
        Self {
            shadow: false,
            shadow_color: [0, 0, 0],
            shadow_alpha: 0.6,
            shadow_dx: 1.0,
            shadow_dy: 1.5,
            outline: false,
            outline_color: [0, 0, 0],
            outline_alpha: 1.0,
            outline_width: 1.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Knob {
    pub show: u8,
    pub size: f32,
    pub shape: u8,
    pub color: Option<[u8; 3]>,
    pub outline: f32,
    pub outline_color: [u8; 3],
    pub thickness: f32,
    /// draw the progress bar as the waveform of the song (without the dot)
    pub wave: bool,
    pub wave_height: f32,
}

impl Default for Knob {
    fn default() -> Self {
        Self {
            show: 0,
            size: 6.0,
            shape: 0,
            color: None,
            outline: 0.0,
            outline_color: [0, 0, 0],
            thickness: 4.0,
            wave: false,
            wave_height: 26.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct AnimCfg {
    pub enabled: bool,
    pub hover_scale: f32,
    pub press_scale: f32,
    pub speed_ms: f32,
}

impl Default for AnimCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            hover_scale: 1.08,
            press_scale: 0.9,
            speed_ms: 120.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct UiProfile {
    pub name: String,
    pub accent: [u8; 3],
    pub background: [u8; 3],
    pub panel: [u8; 3],
    pub surface: [u8; 3],
    pub text: [u8; 3],
    pub muted: [u8; 3],
    pub rounding: f32,
    pub font_size: f32,
    pub spacing: f32,
    pub row_height: f32,
    pub sidebar_width: f32,
    pub right_panel_width: f32,
    pub bar_height: f32,
    pub cover_size: f32,
    pub sidebar_right: bool,
    pub show_sidebar: bool,
    pub show_right_panel: bool,
    pub show_playlists_in_sidebar: bool,
    /// sidebar playlists show only their picture; the name pops up on hover
    pub hide_playlist_names: bool,
    /// the colour wash of a playlist covers the whole top of the window, not just the middle panel
    pub playlist_fade_full: bool,
    pub show_album_column: bool,
    pub show_duration_column: bool,
    pub show_track_numbers: bool,
    pub show_cover_in_bar: bool,
    pub show_row_covers: bool,
    pub album_tile_size: f32,
    pub font_path: String,
    pub dynamic_color: bool,
    /// buttons, icons and highlights use the colour of the current album cover
    pub dynamic_accent: bool,
    /// glows of the player: "bar_cover", "play", "title", "artist"
    pub glow: BTreeMap<String, Glow>,
    /// profile colours (accent, background, panel, surface, text, muted, shadow_color, outline_color)
    /// that take their colour from the album cover instead of the value below
    pub cover_colors: BTreeSet<String>,
    /// how every button looks: default, flat, outline, soft or pill
    pub button_style: String,
    /// picture used as the background of every button (empty = none)
    pub button_image: String,
    /// the big play / pause button: its own picture and shape (circle, rounded, square)
    pub play_image: String,
    pub play_shape: String,
    /// colour behind the selected tab in the sidebar: "" (follow the highlight setting), accent, surface, text, muted or cover
    pub nav_highlight: String,
    /// fade the page in when switching between tabs like songs / albums
    pub view_fade: bool,
    pub view_fade_ms: f32,
    /// split mode: which panel (0 queue, 1 lyrics, 2 info) each panel sits below; -1 = own column
    pub panel_below: [i8; 3],
    /// split mode: relative height of each panel inside a stacked column
    pub panel_weight: [f32; 3],
    /// split mode: which columns are drawn first, and so sit nearest the window edge
    pub panel_order: [u8; 3],
    /// album cover in the player bar: rotation speed in degrees per second (0 = still)
    pub bar_cover_spin: f32,
    /// album cover in the player bar drawn as a circle (like a record)
    pub bar_cover_round: bool,
    pub bg_path: String,
    pub bg_blur: f32,
    /// pixel-art block size for the background (0 = off) and its palette
    pub bg_pixel: f32,
    /// use the current album cover as the background (blur / pixel / darken apply to it)
    pub bg_cover: bool,
    pub bg_pixel_colors: u32,
    pub bg_dim: f32,
    pub panel_opacity: f32,
    pub icon_scale: f32,
    pub icon_inactive_alpha: f32,
    /// how the built-in icons are drawn: "" (default), thin, bold or outline
    pub icon_pack: String,
    /// how solid button backgrounds are
    pub button_opacity: f32,
    pub icons: BTreeMap<String, String>,
    pub stickers: Vec<Sticker>,
    pub anim: AnimCfg,
    pub text_fx: TextFx,
    pub knob: Knob,
    pub queue_cover: f32,
    pub row_cover: f32,
    pub sidebar_cover: f32,
    pub topbar_height: f32,
    pub topbar_icon: f32,
    pub split_panels: bool,
    pub queue_width: f32,
    pub lyrics_width: f32,
    pub info_width: f32,
    pub panel_sides: [bool; 3],
    /// the fullscreen player has its own layout, edited separately in edit mode
    pub fs: FsLayout,
}

/// Layout and look of the fullscreen player (part of every profile). Icons are not repeated here:
/// the fullscreen player bar uses the same icons (and custom icon pictures) as the normal one.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct FsLayout {
    /// background: "auto" (animated cover, else blurred cover, else your normal background),
    /// "cover" (blurred cover), "normal" (your usual background), "custom" (a picture / gif / video) or "color"
    pub bg_mode: String,
    pub bg_path: String,
    pub bg_color: [u8; 3],
    /// blur of the still cover background
    pub bg_blur: f32,
    /// blur of the animated cover background (0 = sharp)
    pub anim_blur: f32,
    pub bg_dim: f32,
    /// border line around the background: width in px and opacity (0 = hidden)
    pub bg_border: f32,
    pub bg_border_alpha: f32,
    /// pictures and audio-reactive elements placed on the fullscreen player (separate from the main window's)
    pub stickers: Vec<Sticker>,
    /// look for an animated album cover (artwork.m8tec.top) and use it as the background
    pub use_animated: bool,
    /// also make the window itself fullscreen
    pub window_fullscreen: bool,
    /// "side" (cover left, lyrics right), "center" (cover on top, lyrics below) or "lyrics" (big lyrics, small cover)
    pub layout: String,
    pub show_cover: bool,
    pub show_title: bool,
    pub show_artist: bool,
    pub show_album: bool,
    pub show_lyrics: bool,
    pub show_bar: bool,
    pub margin: f32,
    pub cover_size: f32,
    pub cover_round: f32,
    pub cover_shadow: bool,
    pub title_size: f32,
    pub artist_size: f32,
    pub lyrics_size: f32,
    pub bar_height: f32,
    pub bar_opacity: f32,
    /// pixel offsets of the cover, the song text and the lyrics
    pub off_cover: [f32; 2],
    pub off_text: [f32; 2],
    pub off_lyrics: [f32; 2],
}

impl Default for FsLayout {
    fn default() -> Self {
        Self {
            bg_mode: "auto".into(),
            bg_path: String::new(),
            bg_color: [12, 12, 14],
            bg_blur: 32.0,
            anim_blur: 0.0,
            bg_dim: 0.45,
            bg_border: 3.0,
            bg_border_alpha: 0.0,
            stickers: vec![],
            use_animated: true,
            window_fullscreen: true,
            layout: "side".into(),
            show_cover: true,
            show_title: true,
            show_artist: true,
            show_album: true,
            show_lyrics: true,
            show_bar: true,
            margin: 48.0,
            cover_size: 420.0,
            cover_round: 12.0,
            cover_shadow: true,
            title_size: 30.0,
            artist_size: 20.0,
            lyrics_size: 30.0,
            bar_height: 92.0,
            bar_opacity: 0.55,
            off_cover: [0.0, 0.0],
            off_text: [0.0, 0.0],
            off_lyrics: [0.0, 0.0],
        }
    }
}

impl Default for UiProfile {
    fn default() -> Self {
        Self {
            name: "default".into(),
            accent: [255, 146, 98],
            background: [15, 15, 15],
            panel: [12, 12, 12],
            surface: [15, 15, 15],
            text: [255, 255, 255],
            muted: [179, 179, 179],
            rounding: 6.0,
            font_size: 15.5,
            spacing: 4.0,
            row_height: 48.0,
            sidebar_width: 268.0,
            right_panel_width: 320.0,
            bar_height: 92.0,
            cover_size: 70.0,
            sidebar_right: false,
            show_sidebar: true,
            show_right_panel: true,
            show_playlists_in_sidebar: true,
            hide_playlist_names: false,
            playlist_fade_full: false,
            show_album_column: true,
            show_duration_column: true,
            show_track_numbers: true,
            show_cover_in_bar: true,
            show_row_covers: true,
            album_tile_size: 170.0,
            font_path: "@montserrat".into(),
            dynamic_color: true,
            dynamic_accent: false,
            glow: BTreeMap::new(),
            cover_colors: BTreeSet::new(),
            button_style: "soft".into(),
            button_image: String::new(),
            play_image: String::new(),
            play_shape: "circle".into(),
            nav_highlight: String::new(),
            view_fade: false,
            view_fade_ms: 180.0,
            panel_below: [-1; 3],
            panel_weight: [1.0; 3],
            panel_order: [0, 1, 2],
            bar_cover_spin: 0.0,
            bar_cover_round: false,
            bg_path: String::new(),
            bg_blur: 0.0,
            bg_pixel: 0.0,
            bg_cover: false,
            bg_pixel_colors: 0,
            bg_dim: 0.35,
            panel_opacity: 1.0,
            icon_scale: 1.0,
            icon_inactive_alpha: 0.4,
            icon_pack: String::new(),
            button_opacity: 1.0,
            icons: BTreeMap::new(),
            stickers: vec![],
            anim: AnimCfg::default(),
            text_fx: TextFx::default(),
            knob: Knob::default(),
            queue_cover: 40.0,
            row_cover: 0.0,
            sidebar_cover: 40.0,
            topbar_height: 52.0,
            topbar_icon: 34.0,
            split_panels: false,
            queue_width: 316.0,
            lyrics_width: 320.0,
            info_width: 320.0,
            panel_sides: [false; 3],
            fs: FsLayout::default(),
        }
    }
}

pub fn presets() -> Vec<UiProfile> {
    vec![
        UiProfile::default(),
        UiProfile {
            name: "midnight".into(),
            accent: [140, 110, 255],
            background: [14, 14, 26],
            panel: [10, 10, 20],
            surface: [14, 14, 26],
            muted: [160, 160, 185],
            ..Default::default()
        },
        UiProfile {
            name: "light".into(),
            accent: [235, 100, 50],
            background: [250, 250, 250],
            panel: [240, 240, 240],
            surface: [250, 250, 250],
            text: [20, 20, 24],
            muted: [105, 105, 112],
            ..Default::default()
        },
        UiProfile {
            name: "compact".into(),
            row_height: 32.0,
            bar_height: 76.0,
            cover_size: 44.0,
            font_size: 13.5,
            sidebar_width: 200.0,
            sidebar_cover: 28.0,
            queue_cover: 30.0,
            topbar_height: 44.0,
            show_right_panel: false,
            rounding: 4.0,
            ..Default::default()
        },
    ]
}


/// Settings that belong to individual songs (kept in songflags.json).
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct SongFlags {
    /// songs whose album cover spins in the player bar
    pub spin: BTreeSet<String>,
    /// songs that are hidden from discord and last.fm
    pub private: BTreeSet<String>,
    /// album key (or song path) -> the cover picture picked for it
    pub cover_choice: BTreeMap<String, String>,
    /// group key (first song of the group) -> colour of its line
    pub group_color: BTreeMap<String, [u8; 3]>,
}

impl SongFlags {
    /// Songs whose file is somewhere else now (old path -> new path) keep their marks.
    pub fn songs_moved(&mut self, moved: &std::collections::HashMap<String, String>) -> bool {
        let mut changed = false;
        for (old, new) in moved {
            for set in [&mut self.spin, &mut self.private] {
                if set.remove(old) {
                    set.insert(new.clone());
                    changed = true;
                }
            }
            if let Some(v) = self.cover_choice.remove(old) {
                self.cover_choice.entry(new.clone()).or_insert(v);
                changed = true;
            }
            if let Some(v) = self.group_color.remove(old) {
                self.group_color.entry(new.clone()).or_insert(v);
                changed = true;
            }
        }
        changed
    }

    /// Adds the paths to `set`, or removes them all when every one is already in it.
    pub fn toggle(set: &mut BTreeSet<String>, paths: &[String]) {
        if paths.iter().all(|p| set.contains(p)) {
            for p in paths {
                set.remove(p);
            }
        } else {
            set.extend(paths.iter().cloned());
        }
    }
}


/// What was playing when the app was closed, so it can pick up again (session.json).
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Session {
    pub current: String,
    pub position: f32,
    pub context: Vec<String>,
    pub original: Vec<String>,
    pub pos: Option<usize>,
    pub user: Vec<String>,
    pub shuffle: bool,
    pub from_user: bool,
}

/// The part of the session that moves all the time (session_now.json). It is written every few seconds, the
/// queue itself only when it changes.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct SessionNow {
    pub current: String,
    pub position: f32,
    pub pos: Option<usize>,
    pub from_user: bool,
}


/// A soft glow around an element or text.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Glow {
    pub on: bool,
    /// how far it reaches, in pixels
    pub radius: f32,
    /// 0..1
    pub strength: f32,
    pub color: [u8; 3],
    /// use the album cover colour (it fades from one cover to the next)
    pub from_cover: bool,
}

impl Default for Glow {
    fn default() -> Self {
        Self { on: false, radius: 18.0, strength: 0.7, color: [255, 255, 255], from_cover: true }
    }
}
