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
    /// what the song server offers to other devices
    pub fn shared(&self) -> Vec<crate::server::SharedList> {
        let mut out: Vec<crate::server::SharedList> = self
            .lists
            .iter()
            .map(|l| crate::server::SharedList { name: l.name.clone(), image: l.image.clone(), tracks: l.tracks.clone() })
            .collect();
        if !self.liked.is_empty() {
            out.push(crate::server::SharedList { name: "liked songs".into(), image: String::new(), tracks: self.liked.clone() });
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
