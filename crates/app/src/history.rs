//! What was played: resume positions, bookmarks, recent files and favorites.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub recent: Vec<String>,
    pub favorites: Vec<String>,
    pub positions: BTreeMap<String, f64>,
    pub bookmarks: BTreeMap<String, Vec<f64>>,
    pub timers: Vec<crate::library::Timer>,
    #[serde(skip)]
    path: PathBuf,
}

/// Write a private file beside the old one, then swap, so a crash cannot leave half a file.
pub fn write(path: &Path, text: &str) {
    use std::io::Write;
    let save = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        let part = path.with_extension("part");
        let mut how = std::fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
        how.write(true).create(true).truncate(true).open(&part)?.write_all(text.as_bytes())?;
        std::fs::rename(part, path)
    };
    if let Err(e) = save() {
        eprintln!("Could not save {}: {e}", path.display());
    }
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let mut h: Self = std::fs::read_to_string(&path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        h.path = path;
        h
    }

    pub fn save(&self) {
        write(&self.path, &toml::to_string(self).unwrap_or_default());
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
