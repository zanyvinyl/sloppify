use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<String>,
    #[serde(default)]
    pub image: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Playlists {
    pub lists: Vec<Playlist>,
    pub liked: Vec<String>,
}

/// Puts the new paths in place of the old ones. A song that was already in the list is not in it twice afterwards.
/// Returns whether anything changed.
pub fn follow(list: &mut Vec<String>, moved: &HashMap<String, String>) -> bool {
    if !list.iter().any(|p| moved.contains_key(p)) {
        return false;
    }
    let mut seen = HashSet::new();
    *list = std::mem::take(list).into_iter().map(|p| moved.get(&p).cloned().unwrap_or(p)).filter(|p| seen.insert(p.clone())).collect();
    true
}

impl Playlists {
    /// Keeps the songs of `moved` (old path -> new path) in the playlists and among the liked ones.
    pub fn songs_moved(&mut self, moved: &HashMap<String, String>) -> bool {
        let mut changed = follow(&mut self.liked, moved);
        for l in &mut self.lists {
            changed |= follow(&mut l.tracks, moved);
        }
        changed
    }

    /// what the song server offers to other devices
    pub fn shared(&self) -> Vec<crate::server::SharedList> {
        let mut out: Vec<crate::server::SharedList> = self
            .lists
            .iter()
            .map(|l| crate::server::SharedList { name: l.name.clone(), image: l.image.clone(), tracks: l.tracks.clone() })
            .collect();
        if !self.liked.is_empty() {
            out.push(crate::server::SharedList { name: "liked".into(), image: String::new(), tracks: self.liked.clone() });
        }
        out
    }

    pub fn is_liked(&self, path: &str) -> bool {
        self.liked.iter().any(|p| p == path)
    }

    pub fn toggle_like(&mut self, path: &str) {
        if let Some(i) = self.liked.iter().position(|p| p == path) {
            self.liked.remove(i);
        } else {
            self.liked.push(path.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_songs_stay_in_their_playlists() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = |t: &[&str]| Playlist { name: "x".into(), tracks: v(t), image: String::new() };
        let mut p = Playlists { lists: vec![list(&["/a", "/cache/1", "/b"]), list(&["/new/1", "/cache/1"]), list(&["/a"])], liked: v(&["/cache/1"]) };
        let moved = HashMap::from([("/cache/1".to_string(), "/new/1".to_string())]);
        assert!(p.songs_moved(&moved));
        assert_eq!(p.lists[0].tracks, ["/a", "/new/1", "/b"], "in the same place");
        assert_eq!(p.lists[1].tracks, ["/new/1"], "not twice");
        assert_eq!((p.lists[2].tracks.len(), p.liked.as_slice()), (1, &v(&["/new/1"])[..]));
        assert!(!p.songs_moved(&moved), "nothing left to do");
    }
}
