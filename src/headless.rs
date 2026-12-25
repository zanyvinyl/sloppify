//! `sloppify --serve`: runs only the song server, with no window (for a Raspberry Pi or any always-on machine).
use crate::{config, library, server};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// asks a question in the terminal; an empty answer gives `default`
fn ask(question: &str, default: &str) -> String {
    use std::io::Write;
    if default.is_empty() {
        print!("{question}: ");
    } else {
        print!("{question} [{default}]: ");
    }
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let line = line.trim().trim_matches('"').trim_matches('\'').to_string();
    if line.is_empty() {
        default.to_string()
    } else {
        line
    }
}

/// like `ask`, but what is typed is not shown (where the terminal supports it)
fn ask_hidden(question: &str) -> String {
    let off = std::process::Command::new("stty").arg("-echo").status().map(|s| s.success()).unwrap_or(false);
    let a = ask(question, "");
    if off {
        let _ = std::process::Command::new("stty").arg("echo").status();
        println!();
    }
    a
}

/// A window-less windows program has no console: open one so there is something to type into.
#[cfg(windows)]
fn console() {
    extern "system" {
        fn AllocConsole() -> i32;
    }
    unsafe {
        AllocConsole();
    }
}

/// Asks for the music folder, port and password, and remembers them in the settings.
fn setup(st: &mut config::Settings) {
    println!("sloppify song server");
    println!("--------------------");
    let current = st.music_dirs.join(", ");
    let default_dir = if current.is_empty() {
        dirs::audio_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        current
    };
    loop {
        let answer = ask("path to your music folder (separate several with a comma)", &default_dir);
        let dirs: Vec<String> = answer.split(',').map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).collect();
        let missing: Vec<&String> = dirs.iter().filter(|d| !std::path::Path::new(d.as_str()).is_dir()).collect();
        if dirs.is_empty() {
            println!("enter at least one folder");
        } else if !missing.is_empty() {
            println!("not a folder: {}", missing.iter().map(|d| d.as_str()).collect::<Vec<_>>().join(", "));
        } else {
            st.music_dirs = dirs;
            break;
        }
    }
    loop {
        let p = ask("port", &st.server_port.to_string());
        match p.parse::<u16>() {
            Ok(n) if n >= 1024 => {
                st.server_port = n;
                break;
            }
            _ => println!("enter a number between 1024 and 65535"),
        }
    }
    loop {
        let pw = if st.server_password.is_empty() {
            ask_hidden("password (other devices need it to connect)")
        } else {
            let a = ask_hidden("password (press enter to keep the saved one)");
            if a.is_empty() {
                st.server_password.clone()
            } else {
                a
            }
        };
        if pw.len() >= 4 {
            st.server_password = pw;
            break;
        }
        println!("use at least 4 characters");
    }
    st.server_enabled = true;
    config::save("settings.json", &*st);
    println!("saved. next time, run `sloppify --serve` again and it starts right away (`--serve --setup` asks again).\n");
}

/// `args` are the command line arguments after the program name. Never returns.
pub fn run(args: &[String]) -> ! {
    #[cfg(windows)]
    console();
    let mut st = config::Settings::load();
    // without any options the first run asks questions; after that the saved answers are used
    let has_options = args.iter().any(|a| a != "--setup");
    let saved = !st.music_dirs.is_empty() && !st.server_password.is_empty() && st.server_enabled;
    if args.iter().any(|a| a == "--setup") || (!has_options && !saved) {
        setup(&mut st);
    }
    let port: u16 = arg_value(args, "--port").and_then(|p| p.parse().ok()).unwrap_or(st.server_port);
    let password = arg_value(args, "--password")
        .or_else(|| std::env::var("SLOPPIFY_PASSWORD").ok())
        .unwrap_or_else(|| st.server_password.clone());
    // every other argument is a music folder; without any, the folders from the settings are used
    let mut dirs: Vec<String> = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if a == "--port" || a == "--password" {
            skip = true;
        } else if !a.starts_with("--") {
            dirs.push(a.clone());
        }
    }
    if dirs.is_empty() {
        dirs = st.music_dirs.clone();
    }
    if dirs.is_empty() {
        eprintln!("usage: sloppify --serve [--port 8765] [--password secret] /path/to/music [/more/music ...]");
        std::process::exit(2);
    }
    let shared = Arc::new(Mutex::new(server::Shared::default()));
    let srv = match server::start(port, password, shared.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e} (use --password or set it in the settings first)");
            std::process::exit(1);
        }
    };
    println!("serving on port {} (ctrl+c to stop)", srv.port);
    if let Some(ip) = server::local_ip() {
        println!("connect to {ip}:{}", srv.port);
    }
    let skip_prefix = crate::remote::cache_dir().to_string_lossy().to_string();
    let mut cache: HashMap<String, library::Track> = config::load::<Vec<library::Track>>("library.json").into_iter().map(|t| (t.path.clone(), t)).collect();
    let share = st.share_playlists || args.iter().any(|a| a == "--share-playlists");
    loop {
        println!("scanning {}...", dirs.join(", "));
        let mut tracks = library::scan(&dirs, &[], &cache, |_| {});
        for t in tracks.iter_mut() {
            t.apply_fix(st.split_artists, &st.artist_keep);
        }
        println!("sharing {} songs", tracks.len());
        cache = tracks.iter().map(|t| (t.path.clone(), t.clone())).collect();
        if let Ok(mut sh) = shared.lock() {
            sh.set(&tracks, &skip_prefix);
            sh.lists = if share { config::load::<crate::playlists::Playlists>("playlists.json").shared() } else { Vec::new() };
        }
        // new files are picked up every 10 minutes
        std::thread::sleep(std::time::Duration::from_secs(600));
    }
}
