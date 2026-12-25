#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod analysis;
mod animcover;
mod headless;
mod lfmweb;
mod remote;
mod server;
mod app;
mod audiofx;
mod config;
mod coverfind;
mod dialog;
mod discord;
mod engine;
mod eq;
mod gfx;
mod lastfm;
mod library;
mod lyrics;
mod media;
mod playlists;
mod queue;
mod sys;
mod theme;
mod ytmeta;
mod ui;
mod zcfg;
mod zico;

use eframe::egui;

fn main() -> eframe::Result<()> {
    sys::tune_memory();
    // no window: just share the music folders (see README, "song server")
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(|a| a == "--serve").unwrap_or(false) {
        headless::run(&argv[1..]);
    }
    // after ctrl+R the new copy waits a moment so the old one can let go of discord, the media keys, ...
    if let Ok(ms) = std::env::var("SLOPPIFY_RESTART_DELAY_MS") {
        std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap_or(0).min(3000)));
        std::env::remove_var("SLOPPIFY_RESTART_DELAY_MS");
    }
    let st: config::Settings = config::Settings::load();
    let name = if st.app_name.trim().is_empty() { "sloppify".to_string() } else { st.app_name.trim().to_string() };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([760.0, 480.0])
            .with_app_id("sloppify")
            .with_title(name.clone())
            .with_icon(app::icon_data(&st.app_icon)),
        ..Default::default()
    };
    eframe::run_native(
        "sloppify",
        options,
        Box::new(|cc| {
            let app = std::sync::Arc::new(std::sync::Mutex::new(app::App::new(cc)));
            if let Some(f) = std::env::args().nth(1) {
                if f.to_lowercase().ends_with(".zcfg") {
                    app.lock().unwrap().import_profile(&f);
                }
            }
            let bg = app.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(20));
                let mut a = bg.lock().unwrap_or_else(|e| e.into_inner());
                a.background_tick();
            });
            Ok(Box::new(app::Shell(app)))
        }),
    )
}

