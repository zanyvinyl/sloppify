use crate::config::{self, UiProfile};
use std::collections::BTreeMap;
use std::io::{Read, Write};

fn assets_of(p: &UiProfile) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    v.push(p.bg_path.clone());
    v.push(p.font_path.clone());
    v.push(p.button_image.clone());
    v.push(p.play_image.clone());
    v.push(p.fs.bg_path.clone());
    v.extend(p.icons.values().cloned());
    v.extend(p.stickers.iter().chain(p.fs.stickers.iter()).map(|s| s.path.clone()));
    v.retain(|s| !s.is_empty() && !s.starts_with('@'));
    v.sort();
    v.dedup();
    v
}

fn remap(p: &mut UiProfile, map: &BTreeMap<String, String>) {
    let f = |s: &mut String| {
        if let Some(n) = map.get(s.as_str()) {
            *s = n.clone();
        }
    };
    f(&mut p.bg_path);
    f(&mut p.font_path);
    f(&mut p.button_image);
    f(&mut p.play_image);
    f(&mut p.fs.bg_path);
    for v in p.icons.values_mut() {
        f(v);
    }
    for s in p.stickers.iter_mut().chain(p.fs.stickers.iter_mut()) {
        f(&mut s.path);
    }
}

pub fn export(profile: &UiProfile, dest: &str) -> Result<(), String> {
    let mut p = profile.clone();
    let mut map = BTreeMap::new();
    let files = assets_of(&p);
    let dest = if dest.ends_with(".zcfg") { dest.to_string() } else { format!("{dest}.zcfg") };
    let file = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::FileOptions::default();
    for (i, f) in files.iter().enumerate() {
        let name = std::path::Path::new(f)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "asset".into());
        let entry = format!("assets/{i}_{name}");
        if let Ok(bytes) = std::fs::read(f) {
            zip.start_file(entry.clone(), opts).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
            map.insert(f.clone(), format!("@{entry}"));
        }
    }
    remap(&mut p, &map);
    zip.start_file("profile.json", opts).map_err(|e| e.to_string())?;
    zip.write_all(serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?.as_bytes())
        .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn import(src: &str) -> Result<UiProfile, String> {
    let file = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut json = String::new();
    zip.by_name("profile.json")
        .map_err(|_| "not a sloppify profile".to_string())?
        .read_to_string(&mut json)
        .map_err(|e| e.to_string())?;
    let mut p: UiProfile = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out = config::dir().join("profile_assets").join(format!("{stamp}"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut map = BTreeMap::new();
    let names: Vec<String> = zip.file_names().map(|s| s.to_string()).collect();
    for n in names.into_iter().filter(|n| n.starts_with("assets/")) {
        let mut buf = Vec::new();
        if zip.by_name(&n).map_err(|e| e.to_string())?.read_to_end(&mut buf).is_ok() {
            let fname = n.trim_start_matches("assets/").replace('/', "_");
            let dest = out.join(fname);
            std::fs::write(&dest, buf).map_err(|e| e.to_string())?;
            map.insert(format!("@{n}"), dest.to_string_lossy().to_string());
        }
    }
    remap(&mut p, &map);
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_asset() {
        let dir = std::env::temp_dir().join("sloppify_test_zcfg");
        let _ = std::fs::create_dir_all(&dir);
        let asset = dir.join("bg.png");
        std::fs::write(&asset, b"fakepng").unwrap();
        let mut p = UiProfile::default();
        p.name = "t".into();
        p.bg_path = asset.to_string_lossy().to_string();
        let btn = dir.join("btn.png");
        std::fs::write(&btn, b"button").unwrap();
        p.button_image = btn.to_string_lossy().to_string();
        let z = dir.join("t.zcfg");
        export(&p, z.to_str().unwrap()).unwrap();
        let back = import(z.to_str().unwrap()).unwrap();
        assert_eq!(back.name, "t");
        assert_ne!(back.bg_path, p.bg_path);
        assert_eq!(std::fs::read(&back.bg_path).unwrap(), b"fakepng");
        // every picture the profile uses travels inside the file
        assert_ne!(back.button_image, p.button_image);
        assert_eq!(std::fs::read(&back.button_image).unwrap(), b"button");
    }
}
