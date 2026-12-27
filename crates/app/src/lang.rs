//! Interface languages. English text is the key; a language file maps it to the translation.

use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

const BUILT_IN: &[(&str, &str)] = &[("tr", include_str!("../lang/tr.toml")), ("de", include_str!("../lang/de.toml")), ("es", include_str!("../lang/es.toml"))];

static WORDS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

/// The text in the chosen language, or as it is when there is no translation.
pub fn tr(text: &str) -> String {
    WORDS.read().ok().and_then(|w| w.as_ref().and_then(|w| w.get(text).cloned())).unwrap_or_else(|| text.to_string())
}

/// Like [`tr`], then fills each `{}` in order. A value that is one of our own texts, such as the
/// reason of a failure, is translated as well.
pub fn trf(text: &str, values: &[&str]) -> String {
    let text = tr(text);
    let mut parts = text.split("{}");
    let mut out = parts.next().unwrap_or("").to_string();
    for (i, part) in parts.enumerate() {
        out += &values.get(i).map_or_else(String::new, |v| tr(v));
        out += part;
    }
    out
}

/// Switch language. `auto` follows the system; a file named CODE.toml in `folder` wins over ours.
pub fn load(code: &str, folder: &Path) {
    let system = || ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
    let code = if code == "auto" { system().split(['_', '.']).next().unwrap_or("").to_string() } else { code.to_string() };
    let own = std::fs::read_to_string(folder.join(format!("{code}.toml"))).ok();
    let text = own.or_else(|| BUILT_IN.iter().find(|b| b.0 == code).map(|b| b.1.to_string()));
    let words = text.and_then(|t| toml::from_str(&t).map_err(|e| eprintln!("Language {code}: {e}")).ok());
    if let Ok(mut w) = WORDS.write() {
        *w = words;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TABS, actions, menu, options};
    use std::collections::BTreeSet;

    /// Not shown to anyone, or the same in every language.
    const SAME: &[&str] = &[
        "400 nits", "600 nits", "800 nits", "1000 nits", "1500 nits", "2000 nits", "4000 nits",
        "Atmos", "Barlow", "DivX3", "Dolby Vision", "Opus", "TopPlayer", "TopPlayer {}", "TopPlayer v", "TrueHD", "Vorbis", "Webcam", "Spherical Mapping", "Stereo 3D", "Comment", "Dialogue", "Dialogue: ",
        "Part 2", "Part 10", "Speed 1×", "Language {code}: {e}", "OpenGL: {} on {}", "Media keys are off: {e}", "Gamepads are off: {e}", "Could not start video output: {e}", "Always on top needs KDE or X11: {e}", "Cancel: {}", "Recording {stamp}.mkv",
        "English", "Deutsch", "Español", "Türkçe", "Api-Key: {key}", "Authorization: DeepL-Auth-Key {key}", "NVIDIA", "Vulkan", "Could not save {}: {e}", "Depth: 1",
        "Backspace", "Enter", "Escape", "Home", "Ctrl+J", "8 bit", "10 bit", "44.1 kHz", "48 kHz", "96 kHz", "192 kHz", "50 MB", "150 MB", "500 MB", "1 GB", "AVIF", "JPEG", "PNG", "WebP", "UTF-8", "sRGB", "Display P3",
        "BT.2020", "BT.2390", "BT.2446a", "Hable", "Mobius", "Reinhard", "Mono", "Blu-ray", "DeepL", "LibreTranslate", "VA-API (Intel, AMD)",
    ];

    /// Texts the rules below do not find.
    const MORE: &[&str] = &[
        "Red/cyan", "Green/magenta", "Yellow/blue", "Red/blue", "Red/green", "low ghosting", "color", "half color", "gray", "ready", "not here yet", "{} is not installed", "it failed without a message", "output", "second output",
        "no download link", "the second eye could not be decoded", "Red/cyan glasses",
    ];

    /// The text literals of a source file, without its tests and comments.
    fn literals(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]").next().unwrap_or("");
        let mut out = Vec::new();
        for line in source.lines().filter(|l| !l.trim_start().starts_with("//")) {
            let line = line.replace("'\"'", "");
            let mut at = 0;
            while let Some(from) = line[at..].find('"').map(|i| i + at) {
                let body = &line[from + 1..];
                let mut escaped = false;
                let Some(to) = body.find(|c| { let end = c == '"' && !escaped; escaped = c == '\\' && !escaped; end }) else { break };
                // Remember what stands before it, to tell messages from other text.
                out.push(format!("{}\u{1}{}", &line[..from], body[..to].replace("\\\"", "\"")));
                at = from + 1 + to + 1;
            }
        }
        out
    }

    fn shown() -> BTreeSet<String> {
        let mut all: BTreeSet<String> = MORE.iter().map(|t| t.to_string()).collect();
        all.extend(actions::ACTIONS.iter().map(|a| a.1.to_string()));
        all.extend(menu::MAIN.iter().map(|m| m.1.to_string()));
        all.extend(TABS.iter().map(|t| t.to_string()));
        for o in options::OPTIONS {
            all.extend([o.page, o.name, o.help].map(String::from));
            if let options::Kind::Pick(list) = &o.kind {
                all.extend(list.iter().map(|p| p.0.to_string()));
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |folder: &str| std::fs::read_dir(root.join(folder)).unwrap().flatten().map(|f| (f.file_name().into_string().unwrap(), std::fs::read_to_string(f.path()).unwrap())).collect::<Vec<_>>();
        for (_, source) in read("ui") {
            for l in literals(&source) {
                let (before, text) = l.split_once('\u{1}').unwrap();
                if before.ends_with("Words.t(") || before.contains("for p[i] in [") {
                    all.insert(text.to_string());
                }
            }
        }
        for (name, source) in read("src").into_iter().chain(read("../xr/src")) {
            if ["actions.rs", "options.rs"].contains(&name.as_str()) {
                continue;
            }
            for l in literals(&source) {
                let (before, text) = l.split_once('\u{1}').unwrap();
                let failure = ["Err(", "ok_or(", "map_err(|_| "].iter().any(|b| before.ends_with(b));
                let mut c = text.chars();
                let sentence = c.next().is_some_and(char::is_uppercase) && c.next().is_some_and(|c| c.is_lowercase() || c == ' ') && !text.contains(['/', '_', '=', '\\', '%']) && !text.contains("::") && !text.contains(": 0");
                let named = ["tr(", "trf(", "say(", "item("].iter().any(|b| before.ends_with(b));
                if failure || sentence || named {
                    all.insert(text.to_string());
                }
            }
        }
        all.retain(|t| t.chars().any(char::is_alphabetic) && !SAME.contains(&t.as_str()));
        all
    }

    #[test]
    fn every_text_has_a_translation() {
        let all = shown();
        assert!(all.len() > 500, "found only {} texts", all.len());
        let mut wrong = Vec::new();
        for (code, file) in BUILT_IN {
            let words: HashMap<String, String> = toml::from_str(file).unwrap_or_else(|e| panic!("{code}: {e}"));
            wrong.extend(all.iter().filter(|t| !words.contains_key(*t)).map(|t| format!("{code} lacks: {t}")));
            wrong.extend(words.keys().filter(|t| !all.contains(*t)).map(|t| format!("{code} has an unused text: {t}")));
            let holes = |t: &str| t.matches("{}").count();
            wrong.extend(words.iter().filter(|(a, b)| holes(a) != holes(b) || b.is_empty() || b.contains('\u{2014}')).map(|(a, _)| format!("{code} is wrong for: {a}")));
        }
        assert!(wrong.is_empty(), "{} problems\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn values_fill_in_order() {
        assert_eq!(trf("{} to {}", &["a {}", "b"]), "a {} to b");
    }
}
