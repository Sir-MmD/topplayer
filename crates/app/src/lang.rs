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

/// Like [`tr`], then fills each `{}` in order.
pub fn trf(text: &str, values: &[&str]) -> String {
    values.iter().fold(tr(text), |t, v| t.replacen("{}", v, 1))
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
