use std::process::Command;

#[derive(Clone, Copy)]
pub enum Kind {
    Image,
    Media,
    Lyrics,
    Font,
    Folder,
    Audio,
    Profile,
    SaveProfile,
    SaveTtml,
    SaveLrc,
    IconPack,
    SaveIconPack,
    Playlist,
    SavePlaylist,
}

#[cfg(not(any(windows, target_os = "macos")))]
fn run(cmd: &str, args: &[String]) -> Option<Option<String>> {
    match Command::new(cmd).args(args).output() {
        Ok(o) => {
            if o.status.success() {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                Some(if s.is_empty() { None } else { Some(s) })
            } else {
                Some(None)
            }
        }
        Err(_) => None,
    }
}

pub fn pick(kind: Kind) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        pick_windows(kind)
    }
    #[cfg(target_os = "macos")]
    {
        pick_mac(kind)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        pick_unix(kind)
    }
}

/// The AppleScript that shows the standard macOS file / folder chooser and returns the chosen path.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn applescript(kind: Kind) -> String {
    let (title, types) = match kind {
        Kind::Image => ("choose an image", Some("\"png\", \"jpg\", \"jpeg\", \"webp\", \"gif\"")),
        Kind::Media => ("choose an image, gif or video", Some("\"png\", \"jpg\", \"jpeg\", \"webp\", \"gif\", \"mp4\", \"webm\", \"mkv\", \"mov\"")),
        Kind::Lyrics => ("choose a lyrics file", Some("\"ttml\", \"lrc\", \"xml\", \"txt\"")),
        Kind::Font => ("choose a font", Some("\"ttf\", \"otf\"")),
        Kind::Audio => ("choose a song", Some("\"mp3\", \"flac\", \"ogg\", \"wav\", \"m4a\", \"aac\", \"opus\"")),
        Kind::Profile => ("choose a sloppify profile", Some("\"zcfg\"")),
        Kind::SaveProfile => ("save profile", None),
        Kind::SaveTtml | Kind::SaveLrc => ("save lyrics", None),
        Kind::Folder => ("choose a music folder", None),
        Kind::IconPack => ("choose an icon pack", Some("\"zico\"")),
        Kind::SaveIconPack => ("save icon pack", None),
        Kind::Playlist => ("choose a playlist file", Some("\"m3u\", \"m3u8\", \"csv\", \"txt\"")),
        Kind::SavePlaylist => ("save playlist", None),
    };
    match kind {
        Kind::Folder => format!("POSIX path of (choose folder with prompt \"{title}\")"),
        Kind::SaveProfile => format!("POSIX path of (choose file name with prompt \"{title}\" default name \"profile.zcfg\")"),
        Kind::SaveTtml => format!("POSIX path of (choose file name with prompt \"{title}\" default name \"lyrics.ttml\")"),
        Kind::SaveLrc => format!("POSIX path of (choose file name with prompt \"{title}\" default name \"lyrics.lrc\")"),
        Kind::SaveIconPack => format!("POSIX path of (choose file name with prompt \"{title}\" default name \"icons.zico\")"),
        Kind::SavePlaylist => format!("POSIX path of (choose file name with prompt \"{title}\" default name \"playlist.m3u8\")"),
        _ => format!("POSIX path of (choose file with prompt \"{title}\" of type {{{}}})", types.unwrap_or("")),
    }
}

#[cfg(target_os = "macos")]
fn pick_mac(kind: Kind) -> Result<Option<String>, String> {
    let out = Command::new("osascript")
        .arg("-e")
        .arg(applescript(kind))
        .output()
        .map_err(|e| format!("could not open the file chooser: {e}"))?;
    if !out.status.success() {
        // closing the chooser is an error (-128) for AppleScript, not a failure
        let err = String::from_utf8_lossy(&out.stderr);
        return if err.contains("-128") || err.to_lowercase().contains("cancel") { Ok(None) } else { Err(err.trim().to_string()) };
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if s.is_empty() { None } else { Some(s) })
}

/// The PowerShell program that shows the standard Windows file / folder dialog and prints the choice.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn powershell_script(kind: Kind) -> String {
    let (title, filter) = match kind {
        Kind::Image => ("choose an image", "Images|*.png;*.jpg;*.jpeg;*.webp;*.gif"),
        Kind::Media => ("choose an image, gif or video", "Media|*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4;*.webm;*.mkv;*.mov"),
        Kind::Lyrics => ("choose a lyrics file", "Lyrics|*.ttml;*.lrc;*.xml;*.txt"),
        Kind::Font => ("choose a font", "Fonts|*.ttf;*.otf"),
        Kind::Audio => ("choose a song", "Audio|*.mp3;*.flac;*.ogg;*.wav;*.m4a;*.aac;*.opus"),
        Kind::Profile => ("choose a sloppify profile", "Sloppify profiles|*.zcfg"),
        Kind::SaveProfile => ("save profile", "Sloppify profiles|*.zcfg"),
        Kind::SaveTtml => ("save lyrics", "TTML lyrics|*.ttml"),
        Kind::SaveLrc => ("save lyrics", "LRC lyrics|*.lrc"),
        Kind::Folder => ("choose a music folder", ""),
        Kind::IconPack => ("choose an icon pack", "Icon packs|*.zico"),
        Kind::SaveIconPack => ("save icon pack", "Icon packs|*.zico"),
        Kind::Playlist => ("choose a playlist file", "Playlists|*.m3u;*.m3u8;*.csv;*.txt"),
        Kind::SavePlaylist => ("save playlist", "Playlists|*.m3u8;*.m3u"),
    };
    // UTF-8 output keeps paths with accents or other alphabets intact; the invisible top-most form makes the dialog appear in front
    let head = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;Add-Type -AssemblyName System.Windows.Forms;\
$o=New-Object System.Windows.Forms.Form -Property @{TopMost=$true};";
    let body = match kind {
        Kind::Folder => format!(
            "$d=New-Object System.Windows.Forms.FolderBrowserDialog;$d.Description='{title}';\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.SelectedPath}}"
        ),
        Kind::SaveIconPack => format!(
            "$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title='{title}';$d.Filter='{filter}';\
$d.FileName='icons.zico';$d.DefaultExt='zico';$d.OverwritePrompt=$true;\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.FileName}}"
        ),
        Kind::SavePlaylist => format!(
            "$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title='{title}';$d.Filter='{filter}';\
$d.FileName='playlist.m3u8';$d.DefaultExt='m3u8';$d.OverwritePrompt=$true;\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.FileName}}"
        ),
        Kind::SaveProfile => format!(
            "$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title='{title}';$d.Filter='{filter}';\
$d.FileName='profile.zcfg';$d.DefaultExt='zcfg';$d.OverwritePrompt=$true;\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.FileName}}"
        ),
        Kind::SaveTtml | Kind::SaveLrc => {
            let ext = if matches!(kind, Kind::SaveTtml) { "ttml" } else { "lrc" };
            format!(
                "$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title='{title}';$d.Filter='{filter}';\
$d.FileName='lyrics.{ext}';$d.DefaultExt='{ext}';$d.OverwritePrompt=$true;\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.FileName}}"
            )
        }
        _ => format!(
            "$d=New-Object System.Windows.Forms.OpenFileDialog;$d.Title='{title}';$d.Filter='{filter}|All files|*.*';\
if($d.ShowDialog($o) -eq 'OK'){{Write-Output $d.FileName}}"
        ),
    };
    format!("{head}{body}")
}

#[cfg(windows)]
fn pick_windows(kind: Kind) -> Result<Option<String>, String> {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-ExecutionPolicy", "Bypass", "-Command"]).arg(powershell_script(kind));
    crate::sys::quiet(&mut cmd);
    let out = cmd.output().map_err(|e| format!("could not open the file dialog: {e}"))?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if s.is_empty() { None } else { Some(s) })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn pick_unix(kind: Kind) -> Result<Option<String>, String> {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    let (title, zen_extra, kde, filter): (&str, Vec<String>, Vec<String>, &str) = match kind {
        Kind::Image => (
            "choose an image",
            vec!["--file-filter=Images | *.png *.jpg *.jpeg *.webp *.gif".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.png *.jpg *.jpeg *.webp *.gif|Images",
        ),
        Kind::Media => (
            "choose an image, gif or video",
            vec!["--file-filter=Media | *.png *.jpg *.jpeg *.webp *.gif *.mp4 *.webm *.mkv *.mov".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.png *.jpg *.jpeg *.webp *.gif *.mp4 *.webm *.mkv *.mov|Media",
        ),
        Kind::Lyrics => (
            "choose a lyrics file",
            vec!["--file-filter=Lyrics | *.ttml *.lrc *.xml *.txt".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.ttml *.lrc *.xml *.txt|Lyrics",
        ),
        Kind::Font => (
            "choose a font",
            vec!["--file-filter=Fonts | *.ttf *.otf".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.ttf *.otf|Fonts",
        ),
        Kind::Audio => (
            "choose a song",
            vec!["--file-filter=Audio | *.mp3 *.flac *.ogg *.wav *.m4a *.aac *.opus".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.mp3 *.flac *.ogg *.wav *.m4a *.aac *.opus|Audio",
        ),
        Kind::Folder => (
            "choose a music folder",
            vec!["--directory".into()],
            vec!["--getexistingdirectory".into(), home.clone()],
            "",
        ),
        Kind::Profile => (
            "choose a sloppify profile",
            vec!["--file-filter=Profiles | *.zcfg".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.zcfg|sloppify profiles",
        ),
        Kind::SaveProfile => (
            "save profile",
            vec!["--save".into(), "--confirm-overwrite".into(), format!("--filename={home}/profile.zcfg")],
            vec!["--getsavefilename".into(), format!("{home}/profile.zcfg")],
            "*.zcfg|sloppify profiles",
        ),
        Kind::SaveTtml => (
            "save lyrics",
            vec!["--save".into(), "--confirm-overwrite".into(), format!("--filename={home}/lyrics.ttml")],
            vec!["--getsavefilename".into(), format!("{home}/lyrics.ttml")],
            "*.ttml|TTML lyrics",
        ),
        Kind::SaveLrc => (
            "save lyrics",
            vec!["--save".into(), "--confirm-overwrite".into(), format!("--filename={home}/lyrics.lrc")],
            vec!["--getsavefilename".into(), format!("{home}/lyrics.lrc")],
            "*.lrc|LRC lyrics",
        ),
        Kind::IconPack => (
            "choose an icon pack",
            vec!["--file-filter=Icon packs | *.zico".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.zico|icon packs",
        ),
        Kind::SaveIconPack => (
            "save icon pack",
            vec!["--save".into(), "--confirm-overwrite".into(), format!("--filename={home}/icons.zico")],
            vec!["--getsavefilename".into(), format!("{home}/icons.zico")],
            "*.zico|icon packs",
        ),
        Kind::Playlist => (
            "choose a playlist file",
            vec!["--file-filter=Playlists | *.m3u *.m3u8 *.csv *.txt".into()],
            vec!["--getopenfilename".into(), home.clone()],
            "*.m3u *.m3u8 *.csv *.txt|Playlists",
        ),
        Kind::SavePlaylist => (
            "save playlist",
            vec!["--save".into(), "--confirm-overwrite".into(), format!("--filename={home}/playlist.m3u8")],
            vec!["--getsavefilename".into(), format!("{home}/playlist.m3u8")],
            "*.m3u8|Playlists",
        ),
    };
    let mut zen = vec!["--file-selection".to_string(), format!("--title={title}")];
    zen.extend(zen_extra);
    if let Some(r) = run("zenity", &zen) {
        return Ok(r);
    }
    let mut k = kde;
    if !filter.is_empty() {
        k.push(filter.to_string());
    }
    if let Some(r) = run("kdialog", &k) {
        return Ok(r);
    }
    Err("install zenity or kdialog to use the file browser (sudo pacman -S zenity)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_dialog_scripts_are_complete() {
        let img = applescript(Kind::Image);
        assert!(img.contains("choose file") && img.contains("\"png\"") && img.starts_with("POSIX path of"));
        assert!(applescript(Kind::Folder).contains("choose folder"));
        let save = applescript(Kind::SaveProfile);
        assert!(save.contains("choose file name") && save.contains("profile.zcfg"));
        for k in [Kind::Image, Kind::Media, Kind::Lyrics, Kind::Font, Kind::Audio, Kind::Profile, Kind::SaveProfile, Kind::Folder, Kind::Playlist, Kind::SavePlaylist] {
            let sc = applescript(k);
            assert_eq!(sc.matches('"').count() % 2, 0, "unbalanced quotes in {sc}");
            assert_eq!(sc.matches('(').count(), sc.matches(')').count());
            assert_eq!(sc.matches('{').count(), sc.matches('}').count());
        }
    }

    #[test]
    fn windows_dialog_scripts_are_complete() {
        let img = powershell_script(Kind::Image);
        assert!(img.contains("OpenFileDialog") && img.contains("*.png;*.jpg") && img.contains("ShowDialog($o)"));
        assert!(img.contains("OutputEncoding"));
        assert!(powershell_script(Kind::Folder).contains("FolderBrowserDialog"));
        let save = powershell_script(Kind::SaveProfile);
        assert!(save.contains("SaveFileDialog") && save.contains("profile.zcfg") && save.contains("OverwritePrompt"));
        // quotes inside the single-quoted PowerShell strings would break the script
        for k in [Kind::Image, Kind::Media, Kind::Lyrics, Kind::Font, Kind::Audio, Kind::Profile, Kind::SaveProfile, Kind::Folder, Kind::Playlist, Kind::SavePlaylist] {
            let sc = powershell_script(k);
            assert_eq!(sc.matches('\'').count() % 2, 0, "unbalanced quotes in {sc}");
        }
    }
}
