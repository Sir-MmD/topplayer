//! What was played: resume positions, bookmarks, recent files and favorites.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub recent: Vec<String>,
    pub favorites: Vec<String>,
    pub positions: BTreeMap<String, f64>,
    pub bookmarks: BTreeMap<String, Vec<f64>>,
    #[serde(skip)]
    path: PathBuf,
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let mut h: Self = std::fs::read_to_string(&path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        h.path = path;
        h
    }

    pub fn save(&self) {
        std::fs::create_dir_all(self.path.parent().unwrap_or(&self.path)).ok();
        let part = self.path.with_extension("part");
        if std::fs::write(&part, toml::to_string(self).unwrap_or_default()).and_then(|()| std::fs::rename(&part, &self.path)).is_err() {
            eprintln!("Could not save the history to {}", self.path.display());
        }
    }

    pub fn played(&mut self, file: &str) {
        self.recent.retain(|f| f != file);
        self.recent.insert(0, file.into());
        self.recent.truncate(30);
    }

    /// Remember where a file stopped, unless it is short, just begun or nearly over.
    pub fn stopped(&mut self, file: &str, at: f64, length: f64) {
        if length >= 300.0 && at > 20.0 && at < length * 0.96 {
            self.positions.insert(file.into(), at);
        } else {
            self.positions.remove(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers() {
        let path = std::env::temp_dir().join(format!("topplayer-history-{}/h.toml", std::process::id()));
        let mut h = History::load(path.clone());
        (h.played("/a b.mkv"), h.played("/c.mkv"), h.played("/a b.mkv"));
        h.stopped("/a b.mkv", 700.0, 5000.0);
        h.stopped("/c.mkv", 4990.0, 5000.0);
        h.bookmarks.insert("/c.mkv".into(), vec![3.5]);
        h.save();
        let h = History::load(path.clone());
        assert_eq!(h.recent, ["/a b.mkv", "/c.mkv"]);
        assert_eq!(h.positions.get("/a b.mkv"), Some(&700.0));
        assert_eq!(h.positions.get("/c.mkv"), None);
        assert_eq!(h.bookmarks["/c.mkv"], [3.5]);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
