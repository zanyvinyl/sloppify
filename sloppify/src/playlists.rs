use serde::{Deserialize, Serialize};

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

impl Playlists {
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
