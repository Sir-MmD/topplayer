//! Playlists: several named lists, kept between sessions, with M3U and PLS files in and out.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Kinds of files and their endings, one kind on each line.
const MEDIA: &str = include_str!("../media.txt");

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub path: String,
    /// Name from a playlist file, empty to use the file name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub seconds: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Entry {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), ..Default::default() }
    }

    pub fn name(&self) -> String {
        if self.title.is_empty() { crate::title_of(&self.path) } else { self.title.clone() }
    }

    /// A network folder, which opens in place.
    pub fn is_folder(&self) -> bool {
        self.path.contains("://") && self.path.ends_with('/')
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub name: String,
    pub entries: Vec<Entry>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    pub shown: usize,
    pub all: Vec<List>,
    /// The list and entry that is playing.
    #[serde(skip)]
    pub playing: Option<(usize, usize)>,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Folder,
    Length,
    Reverse,
    Random,
}

impl Lists {
    pub fn load(path: PathBuf) -> Self {
        let mut l: Self = std::fs::read_to_string(&path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        l.path = path;
        if l.all.is_empty() {
            l.all.push(List { name: "Playlist".into(), entries: Vec::new() });
        }
        l.shown = l.shown.min(l.all.len() - 1);
        l
    }

    pub fn save(&self) {
        crate::history::write(&self.path, &toml::to_string(self).unwrap_or_default());
    }

    pub fn entries(&self) -> &[Entry] {
        &self.all[self.shown].entries
    }

    pub fn current(&self) -> Option<&Entry> {
        let (l, i) = self.playing?;
        self.all.get(l)?.entries.get(i)
    }

    pub fn create(&mut self, name: &str) {
        self.all.push(List { name: name.into(), entries: Vec::new() });
        self.shown = self.all.len() - 1;
    }

    pub fn delete_shown(&mut self) {
        let gone = self.shown;
        self.all.remove(gone);
        if self.all.is_empty() {
            self.all.push(List { name: "Playlist".into(), entries: Vec::new() });
        }
        self.playing = self.playing.filter(|p| p.0 != gone).map(|(l, i)| (l - usize::from(l > gone), i));
        self.shown = gone.min(self.all.len() - 1);
    }

    /// Change the shown list and keep track of the entry that is playing.
    fn rearrange(&mut self, f: impl FnOnce(&mut Vec<(usize, Entry)>)) {
        let shown = self.shown;
        let mut tagged: Vec<(usize, Entry)> = std::mem::take(&mut self.all[shown].entries).into_iter().enumerate().collect();
        f(&mut tagged);
        if let Some((l, i)) = self.playing && l == shown {
            self.playing = tagged.iter().position(|t| t.0 == i).map(|at| (l, at));
        }
        self.all[shown].entries = tagged.into_iter().map(|t| t.1).collect();
    }

    pub fn remove(&mut self, i: usize) {
        self.rearrange(|t| {
            if i < t.len() {
                t.remove(i);
            }
        });
    }

    pub fn keep(&mut self, f: impl Fn(&Entry) -> bool) {
        self.rearrange(|t| t.retain(|e| f(&e.1)));
    }

    pub fn shift(&mut self, i: usize, by: isize) -> usize {
        let to = i.saturating_add_signed(by).min(self.entries().len().saturating_sub(1));
        self.rearrange(|t| {
            if i < t.len() {
                let e = t.remove(i);
                t.insert(to, e);
            }
        });
        to
    }

    pub fn sort(&mut self, by: Sort) {
        self.rearrange(|t| match by {
            Sort::Name => t.sort_by(|a, b| natural(&a.1.name(), &b.1.name())),
            Sort::Folder => t.sort_by(|a, b| natural(&a.1.path, &b.1.path)),
            Sort::Length => t.sort_by(|a, b| a.1.seconds.total_cmp(&b.1.seconds)),
            Sort::Reverse => t.reverse(),
            Sort::Random => {
                let mut seed = crate::random();
                for i in (1..t.len()).rev() {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    t.swap(i, (seed >> 33) as usize % (i + 1));
                }
            }
        });
    }
}

/// Order names the way people do: "Part 2" before "Part 10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    let number = |c: &mut std::iter::Peekable<std::str::Chars>| {
        let mut n = 0u128;
        while let Some(d) = c.peek().and_then(|c| c.to_digit(10)) {
            n = n.saturating_mul(10).saturating_add(d.into());
            c.next();
        }
        n
    };
    loop {
        let order = match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => number(&mut a).cmp(&number(&mut b)),
            (Some(x), Some(y)) => {
                (a.next(), b.next());
                x.to_lowercase().cmp(y.to_lowercase())
            }
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

pub fn is_media(name: &str) -> bool {
    let Some(ending) = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    MEDIA.lines().filter(|l| !l.starts_with(['#', ' ']) && !l.starts_with("list")).any(|l| l.split(' ').skip(1).any(|e| e == ending))
}

/// Entries for a path: the file, everything playable in a folder, or the contents of a playlist.
pub fn expand(path: &str) -> Vec<Entry> {
    if path.contains("://") {
        return vec![Entry::new(path)];
    }
    // Lists are saved between sessions, so paths must not depend on where the player was started.
    let full = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let kind = full.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if full.is_dir() {
        if full.join("VIDEO_TS").is_dir() {
            return vec![Entry { title: crate::title_of(path), ..Entry::new(format!("dvd://menu/{}", full.display())) }];
        }
        if full.join("BDMV").is_dir() {
            return vec![Entry { title: crate::title_of(path), ..Entry::new(format!("bd://longest/{}", full.display())) }];
        }
        let mut out: Vec<Entry> = std::fs::read_dir(&full).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().into_owned()).filter(|p| is_media(p)).map(Entry::new).collect();
        out.sort_by(|a, b| natural(&a.path, &b.path));
        return out;
    }
    if ["m3u", "m3u8", "pls"].contains(&kind.as_str()) && let Ok(bytes) = std::fs::read(&full) {
        let text = String::from_utf8_lossy(&bytes);
        // An HLS stream uses the same file ending but is one video, not a list.
        if !text.contains("#EXT-X-") {
            return parse(&text, full.parent().unwrap_or(Path::new("/")));
        }
    }
    vec![Entry::new(full.to_string_lossy())]
}

/// Read an M3U or PLS playlist. Relative paths start at `base`.
pub fn parse(text: &str, base: &Path) -> Vec<Entry> {
    let place = |p: &str| {
        if p.contains("://") {
            return p.to_string();
        }
        let full = base.join(p).to_string_lossy().into_owned();
        // Lists use both kinds of slashes on Windows. One file must have one name.
        if cfg!(windows) { full.replace('/', "\\") } else { full }
    };
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().to_lowercase().starts_with("[playlist]") {
        let mut found: std::collections::BTreeMap<u32, Entry> = Default::default();
        for (key, value) in text.lines().filter_map(|l| l.trim().split_once('=')) {
            let at = key.find(|c: char| c.is_ascii_digit()).unwrap_or(key.len());
            let Ok(n) = key[at..].parse::<u32>() else { continue };
            let e = found.entry(n).or_default();
            match key[..at].to_lowercase().as_str() {
                "file" => e.path = place(value),
                "title" => e.title = value.into(),
                "length" => e.seconds = value.parse::<f64>().unwrap_or(0.0).max(0.0),
                _ => {}
            }
        }
        return found.into_values().filter(|e| !e.path.is_empty()).collect();
    }
    let (mut out, mut next) = (Vec::new(), Entry::default());
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            // TV lists put quoted fields, which may hold commas, before the name.
            let mut quoted = false;
            let comma = info.char_indices().find(|(_, c)| { quoted ^= *c == '"'; *c == ',' && !quoted }).map(|c| c.0);
            let (length, title) = comma.map_or((info, ""), |i| (&info[..i], &info[i + 1..]));
            next.seconds = length.split(' ').next().and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.0).max(0.0);
            next.title = title.trim().into();
        } else if !line.starts_with('#') {
            next.path = place(line);
            out.push(std::mem::take(&mut next));
        }
    }
    out
}

pub fn to_m3u(entries: &[Entry]) -> String {
    let line = |e: &Entry| format!("#EXTINF:{},{}\n{}\n", if e.seconds > 0.0 { e.seconds.round() } else { -1.0 }, e.name().replace('\n', " "), e.path);
    "#EXTM3U\n".to_string() + &entries.iter().map(line).collect::<String>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Lists {
        Lists { all: vec![List { name: "a".into(), entries: names.iter().map(|n| Entry::new(*n)).collect() }], ..Default::default() }
    }
    fn paths(l: &Lists) -> Vec<&str> {
        l.entries().iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn knows_media_files() {
        assert!(["a.mkv", "B.RMVB", "c.d.dts", "/x/e.S3M", "f.dvr-ms", "disc.iso"].iter().all(|n| is_media(n)));
        assert!(!["a.txt", "video", "a.m3u", "music", "a.srt", "endings", ".mkv", "a."].iter().any(|n| is_media(n)));
    }

    #[test]
    fn keeps_the_playing_entry() {
        let mut l = list(&["/Part 10.mkv", "/Part 2.mkv", "/Part 1.mkv"]);
        l.playing = Some((0, 0));
        l.sort(Sort::Name);
        assert_eq!(paths(&l), ["/Part 1.mkv", "/Part 2.mkv", "/Part 10.mkv"]);
        assert_eq!(l.playing, Some((0, 2)));
        l.remove(0);
        assert_eq!(l.playing, Some((0, 1)));
        assert_eq!(l.shift(1, -1), 0);
        assert_eq!((l.playing, paths(&l)), (Some((0, 0)), vec!["/Part 10.mkv", "/Part 2.mkv"]));
        l.remove(0);
        assert_eq!(l.playing, None);
        let mut l = list(&["1", "2", "3", "4", "5", "6", "7", "8"]);
        l.sort(Sort::Random);
        let mut p = paths(&l);
        p.sort();
        assert_eq!(p, ["1", "2", "3", "4", "5", "6", "7", "8"]);
        l.create("b");
        l.playing = Some((1, 0));
        l.shown = 0;
        l.delete_shown();
        assert_eq!((l.playing, l.shown, l.all.len()), (Some((0, 0)), 0, 1));
    }

    #[test]
    fn playlist_files() {
        let tv = "#EXTM3U\n#EXTINF:-1 tvg-id=\"n\" group-title=\"News, world\",Channel One\nhttp://tv/1.ts\n\n#EXTINF:125,Film\nsub/film.mkv\n/abs.mkv\n";
        let l = parse(tv, Path::new("/v"));
        assert_eq!((l[0].name().as_str(), l[0].path.as_str(), l[0].seconds), ("Channel One", "http://tv/1.ts", 0.0));
        assert_eq!((Path::new(&l[1].path), l[1].seconds), (Path::new("/v/sub/film.mkv"), 125.0));
        assert_eq!(l[2].name(), "abs");
        assert_eq!(parse(&to_m3u(&l), Path::new("/"))[..2], l[..2]);
        let p = parse("[playlist]\nFile1=a.mp3\nTitle1=A\nLength1=9\nFile2=http://b/\nNumberOfEntries=2\n", Path::new("/m"));
        assert_eq!(p[0], Entry { path: if cfg!(windows) { "\\m\\a.mp3" } else { "/m/a.mp3" }.into(), title: "A".into(), seconds: 9.0 });
        assert!(p[1].is_folder() && p.len() == 2);
    }
}
