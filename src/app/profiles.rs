//! Appearance profiles: loading, saving, colours from the cover, and .zcfg files.
use super::*;

impl App {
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

    pub(super) fn color_slot<'a>(ui: &'a mut UiProfile, key: &str) -> Option<&'a mut [u8; 3]> {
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
}
