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
mod listfile;
mod lyrics;
mod media;
mod output;
mod playlists;
mod pulse;
mod queue;
mod sys;
mod theme;
mod ytmeta;
mod ui;
mod update;
mod zcfg;
mod zico;

use eframe::egui;

/// Writes why the app could not run to crash.txt and, on Windows (where there is no terminal), shows it in a box.
fn report_failure(what: &str) {
    let log = config::dir().join("crash.txt");
    let text = format!("sloppify {} could not run:\n\n{what}", env!("CARGO_PKG_VERSION"));
    let _ = std::fs::write(&log, &text);
    eprintln!("{text}");
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(window: *mut std::ffi::c_void, text: *const u16, title: *const u16, flags: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let body = wide(&format!("{text}\n\nThis was also saved to {}", log.display()));
        let title = wide("sloppify");
        // 0x10: the error icon
        unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), 0x10) };
    }
}

fn main() -> eframe::Result<()> {
    sys::tune_memory();
    update::clean_up();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        // only a crash of the main thread takes the app down
        if std::thread::current().name() == Some("main") {
            report_failure(&info.to_string());
        }
    }));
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
    let result = eframe::run_native(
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
            std::thread::spawn(move || {
                let mut pause = std::time::Duration::from_millis(20);
                loop {
                    std::thread::sleep(pause);
                    pause = bg.lock().unwrap_or_else(|e| e.into_inner()).background_tick();
                }
            });
            Ok(Box::new(app::Shell(app)))
        }),
    );
    if let Err(e) = &result {
        report_failure(&format!("{e}\n\nIf this mentions OpenGL or graphics, update the graphics driver."));
    }
    result
}

