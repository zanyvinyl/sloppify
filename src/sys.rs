//! Things that differ between Linux and Windows.
use std::path::PathBuf;
use std::process::Command;

/// Stops a console window from flashing up when a program is started from the windowed app (Windows).
pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = quiet(Command::new("rundll32").args(["url.dll,FileProtocolHandler", url])).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// The operating system's own interface font, or None when it cannot be found.
pub fn system_font() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        let win = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        for f in ["segoeui.ttf", "arial.ttf"] {
            cands.push(win.join("Fonts").join(f));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for f in ["SFNS.ttf", "SFNSText.ttf", "Helvetica.ttc", "HelveticaNeue.ttc"] {
            cands.push(PathBuf::from("/System/Library/Fonts").join(f));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // ask fontconfig which file "sans-serif" really is on this desktop
        if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{file}", "sans-serif"]).output() {
            let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !p.is_empty() {
                cands.push(PathBuf::from(p));
            }
        }
        for f in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/cantarell/Cantarell-Regular.otf",
        ] {
            cands.push(PathBuf::from(f));
        }
    }
    cands.into_iter().find(|p| p.is_file())
}

/// System fonts that cover Japanese, Korean and Chinese (up to three files), used for characters the chosen font lacks.
pub fn fallback_fonts() -> Vec<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        let win = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        for f in ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc", "msyh.ttc", "malgun.ttf"] {
            cands.push(win.join("Fonts").join(f));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for f in ["Hiragino Sans GB.ttc", "PingFang.ttc", "AppleSDGothicNeo.ttc", "STHeiti Light.ttc", "AppleGothic.ttf"] {
            cands.push(PathBuf::from("/System/Library/Fonts").join(f));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        for lang in ["ja", "ko", "zh-cn"] {
            if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{file}", &format!("sans:lang={lang}")]).output() {
                let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !p.is_empty() {
                    cands.push(PathBuf::from(p));
                }
            }
        }
        for f in [
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
        ] {
            cands.push(PathBuf::from(f));
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for p in cands {
        if p.is_file() && !out.contains(&p) {
            out.push(p);
        }
        if out.len() == 3 {
            break;
        }
    }
    out
}

/// Folders that hold installed fonts.
pub fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        let win = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        v.push(win.join("Fonts"));
        if let Some(local) = dirs::data_local_dir() {
            v.push(local.join("Microsoft").join("Windows").join("Fonts"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        v.push(PathBuf::from("/System/Library/Fonts"));
        v.push(PathBuf::from("/Library/Fonts"));
        if let Some(h) = dirs::home_dir() {
            v.push(h.join("Library/Fonts"));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        v.push(PathBuf::from("/usr/share/fonts"));
        v.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(h) = dirs::home_dir() {
            v.push(h.join(".local/share/fonts"));
            v.push(h.join(".fonts"));
        }
    }
    v
}

/// ffmpeg (used for video backgrounds): a copy next to the app wins over the one on the PATH.
/// yt-dlp, found next to the app, in the usual install folders, or on the PATH.
pub fn ytdlp() -> Command {
    let name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let mut found = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name))).filter(|p| p.exists());
    if found.is_none() && cfg!(target_os = "macos") {
        found = ["/opt/homebrew/bin/yt-dlp", "/usr/local/bin/yt-dlp"].iter().map(PathBuf::from).find(|p| p.exists());
    }
    if found.is_none() {
        if let Some(h) = dirs::home_dir() {
            found = [".local/bin/yt-dlp"].iter().map(|r| h.join(r)).find(|p| p.exists());
        }
    }
    let mut c = Command::new(found.unwrap_or_else(|| PathBuf::from(name)));
    quiet(&mut c);
    c
}

pub fn ffmpeg() -> Command {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut found = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name))).filter(|p| p.exists());
    // an app started from Finder does not see the PATH of a terminal, so the usual install folders are tried
    if found.is_none() && cfg!(target_os = "macos") {
        found = ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/local/bin/ffmpeg"].iter().map(PathBuf::from).find(|p| p.exists());
    }
    let mut c = Command::new(found.unwrap_or_else(|| PathBuf::from(name)));
    quiet(&mut c);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_fonts_live() {
        assert!(!font_dirs().is_empty());
    }

    #[test]
    fn ffmpeg_command_is_built() {
        let c = ffmpeg();
        assert!(c.get_program().to_string_lossy().contains("ffmpeg"));
    }
}

/// glibc keeps big freed buffers (video frames, decoded pictures) for later use, and the app's memory
/// creeps up with them. A fixed limit makes it hand anything over 1 MB straight back to the system.
pub fn tune_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" {
            fn mallopt(param: i32, value: i32) -> i32;
        }
        const M_MMAP_THRESHOLD: i32 = -3;
        // SAFETY: mallopt only changes a setting of the allocator, before any other thread runs
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
        }
    }
}
