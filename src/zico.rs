//! Icon packs (.zico): a zip with `pack.json` (the built-in style) and one picture per replaced icon.
use crate::config;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Manifest {
    /// how the icons without a picture are drawn
    style: String,
}

pub struct Pack {
    pub style: String,
    /// icon name -> picture on disk
    pub icons: BTreeMap<String, String>,
}

pub fn export(style: &str, icons: &BTreeMap<String, String>, dest: &str) -> Result<String, String> {
    let dest = if dest.ends_with(".zico") { dest.to_string() } else { format!("{dest}.zico") };
    let file = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::FileOptions::default();
    zip.start_file("pack.json", opts).map_err(|e| e.to_string())?;
    let manifest = serde_json::to_string_pretty(&Manifest { style: style.to_string() }).map_err(|e| e.to_string())?;
    zip.write_all(manifest.as_bytes()).map_err(|e| e.to_string())?;
    for (name, path) in icons {
        let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read the picture of {name}: {e}"))?;
        zip.start_file(format!("icons/{name}.{ext}"), opts).map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Unpacks into the app's own folder. Only files named after a known icon are taken.
pub fn import(src: &str, known: &[&str]) -> Result<Pack, String> {
    let file = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "not an icon pack".to_string())?;
    let mut json = String::new();
    zip.by_name("pack.json")
        .map_err(|_| "not an icon pack".to_string())?
        .take(1 << 16)
        .read_to_string(&mut json)
        .map_err(|e| e.to_string())?;
    let manifest: Manifest = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let out = config::dir().join("icon_packs").join(stamp.to_string());
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut icons = BTreeMap::new();
    let entries: Vec<String> = zip.file_names().map(|s| s.to_string()).collect();
    for entry in entries {
        let Some((name, ext)) = entry.strip_prefix("icons/").and_then(|f| f.rsplit_once('.')) else { continue };
        if !known.contains(&name) || !PICTURES.contains(&ext) {
            continue;
        }
        let mut bytes = Vec::new();
        zip.by_name(&entry).map_err(|e| e.to_string())?.take(16 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let dest = out.join(format!("{name}.{ext}"));
        std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
        icons.insert(name.to_string(), dest.to_string_lossy().to_string());
    }
    Ok(Pack { style: manifest.style, icons })
}
