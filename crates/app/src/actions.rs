//! Everything a key, mouse button or menu entry can do, with the default keys.

use slint::SharedString;
use slint::platform::Key;

/// Action, label, default keys separated by spaces.
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("play", "Play or pause", "Space"), ("stop", "Stop", "F4"), ("previous", "Previous file", "PageUp"), ("next", "Next file", "PageDown"),
    ("skip-back", "Short skip back", "Left"), ("skip-forward", "Short skip forward", "Right"),
    ("skip-back-2", "Medium skip back", "Ctrl+Left"), ("skip-forward-2", "Medium skip forward", "Ctrl+Right"),
    ("skip-back-3", "Long skip back", "Shift+Left"), ("skip-forward-3", "Long skip forward", "Shift+Right"),
    ("frame-back", "One frame back", "D"), ("frame-step", "One frame forward", "F"), ("start", "Go to the start", "Backspace"), ("jump", "Go to a time", "G"),
    ("slower", "Slower", "X"), ("faster", "Faster", "C"), ("normal-speed", "Normal speed", "Z"),
    ("repeat-section", "Repeat a section", "B"), ("repeat-mode", "Change repeat mode", "Ctrl+R"), ("shuffle", "Shuffle on or off", "Ctrl+H"),
    ("bookmark", "Add a bookmark", "P"), ("next-bookmark", "Next bookmark", "Shift+P"), ("next-chapter", "Next chapter", "Shift+PageDown"), ("previous-chapter", "Previous chapter", "Shift+PageUp"),
    ("louder", "Louder", "Up"), ("quieter", "Quieter", "Down"), ("mute", "Mute", "M"), ("next-sound", "Next sound track", "A"),
    ("sound-later", "Sound 50 ms later", "Shift+."), ("sound-earlier", "Sound 50 ms earlier", "Shift+,"),
    ("next-subtitle", "Next subtitle", "L"), ("subtitles", "Show or hide subtitles", "Alt+H"), ("subtitle-later", "Subtitle 0.5 s later", "."), ("subtitle-earlier", "Subtitle 0.5 s earlier", ","),
    ("subtitle-reset", "Reset subtitle timing", "/"), ("subtitle-bigger", "Bigger subtitles", "Alt+PageUp"), ("subtitle-smaller", "Smaller subtitles", "Alt+PageDown"),
    ("subtitle-up", "Subtitles up", "Ctrl+Up"), ("subtitle-down", "Subtitles down", "Ctrl+Down"), ("copy-subtitle", "Save subtitle text to a file", "Alt+C"), ("copy-text", "Copy the subtitle text", "Ctrl+Shift+C"),
    ("subtitle-tools", "Subtitle tools…", "Alt+E"), ("save-timing", "Save subtitles with this timing", "Alt+S"),
    ("brightness-down", "Darker", "W"), ("brightness-up", "Brighter", "E"), ("contrast-down", "Less contrast", "R"), ("contrast-up", "More contrast", "T"),
    ("saturation-down", "Less color", "Y"), ("saturation-up", "More color", "U"), ("hue-down", "Hue down", "I"), ("hue-up", "Hue up", "O"), ("reset-colors", "Reset colors", "Q"),
    ("rotate", "Rotate", "Alt+K"), ("mirror", "Mirror", "Ctrl+Z"), ("flip", "Upside down", "Ctrl+P"), ("shape", "Next picture shape", "Ctrl+F6"),
    ("zoom-in", "Zoom in", "+ ="), ("zoom-out", "Zoom out", "-"), ("pan-left", "Move picture left", "Ctrl+Alt+Left"), ("pan-right", "Move picture right", "Ctrl+Alt+Right"),
    ("pan-up", "Move picture up", "Ctrl+Alt+Up"), ("pan-down", "Move picture down", "Ctrl+Alt+Down"), ("reset-picture", "Reset zoom and position", "0"),
    ("vr-picture", "Next VR picture", "V"), ("vr-view", "Next VR view", "Shift+V"), ("stereo", "Next 3D source", "J"), ("stereo-output", "Next 3D output", "Shift+J"), ("swap-eyes", "Swap left and right eye", "Ctrl+J"), ("headset", "Show in the VR headset", "Ctrl+Shift+V"),
    ("look-left", "Look left", "Alt+Left"), ("look-right", "Look right", "Alt+Right"), ("look-up", "Look up", "Alt+Up"), ("look-down", "Look down", "Alt+Down"), ("look-reset", "Look straight ahead", "Home"),
    ("narrower", "Narrower view angle", "["), ("wider", "Wider view angle", "]"), ("tilt-left", "Tilt left", "Shift+["), ("tilt-right", "Tilt right", "Shift+]"),
    ("save-frame", "Save this frame", "Ctrl+E"), ("save-window", "Save the frame with subtitles", "Ctrl+Shift+E"), ("burst", "Save every frame, on or off", "Ctrl+G"), ("copy-frame", "Copy this frame", "Ctrl+C"), ("contact-sheet", "Make a contact sheet", "Alt+N"), ("record", "Record, on or off", "Shift+R"),
    ("clip", "Save the section as it is", "Ctrl+K"), ("clip-mp4", "Save the section as MP4", ""), ("clip-gif", "Save the section as an animation", ""), ("save-sound", "Save the sound track", ""), ("save-mp3", "Save the sound as MP3", ""),
    ("open", "Open files", "F3 Ctrl+O"), ("open-folder", "Open a folder", "F2"), ("open-link", "Open a link", "Ctrl+U"), ("open-subtitle", "Load subtitles", "Alt+O"), ("open-sound", "Load a sound file", "Alt+A"), ("favorite", "Add to favorites", "Alt+Insert"), ("network", "Open a network folder", "Ctrl+N"), ("remove", "Remove from the playlist", "Delete"), ("disc-menu", "Disc menu", "N"),
    ("fullscreen", "Full screen", "Enter"), ("menu", "Menu", "Menu"), ("playlist", "Playlist", "F6"), ("adjust", "Quick adjust", "F7"), ("preferences", "Preferences", "F5"), ("info", "Information", "Tab"), ("about", "About TopPlayer", "F1"), ("time-left", "Show time left", "Ctrl+T"), ("decoder", "Decode on graphics card or processor", "Ctrl+D"),
    ("on-top", "Always on top", "Ctrl+A"), ("compact", "Compact mode", "H"),
    ("half-size", "Window at half size", "1"), ("full-size", "Window at video size", "2"), ("one-half-size", "Window at 1.5 times", "3"), ("double-size", "Window at double size", "4"),
    ("minimise", "Minimise", "Ctrl+M"), ("quit", "Quit", "Ctrl+Q Alt+F4"),
];

const NAMED: &[(Key, &str)] = &[
    (Key::LeftArrow, "Left"), (Key::RightArrow, "Right"), (Key::UpArrow, "Up"), (Key::DownArrow, "Down"), (Key::PageUp, "PageUp"), (Key::PageDown, "PageDown"),
    (Key::Home, "Home"), (Key::End, "End"), (Key::Insert, "Insert"), (Key::Delete, "Delete"), (Key::Backspace, "Backspace"), (Key::Return, "Enter"), (Key::Escape, "Escape"),
    (Key::Tab, "Tab"), (Key::Backtab, "Tab"), (Key::Menu, "Menu"), (Key::F1, "F1"), (Key::F2, "F2"), (Key::F3, "F3"), (Key::F4, "F4"), (Key::F5, "F5"), (Key::F6, "F6"),
    (Key::F7, "F7"), (Key::F8, "F8"), (Key::F9, "F9"), (Key::F10, "F10"), (Key::F11, "F11"), (Key::F12, "F12"),
];
const HELD: &[Key] = &[Key::Control, Key::ControlR, Key::Shift, Key::ShiftR, Key::Alt, Key::AltGr, Key::Meta, Key::MetaR, Key::CapsLock];

/// A readable name such as `Ctrl+Left`, or nothing while only a modifier is down.
pub fn key_name(text: &str, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let is = |k: &Key| text == SharedString::from(*k).as_str();
    if text.is_empty() || HELD.iter().any(is) {
        return None;
    }
    let named = NAMED.iter().find(|(k, _)| is(k)).map(|(_, n)| (*n).to_string());
    // Shift already changes symbols, so bring them back to the key that was pressed.
    let base = named.unwrap_or_else(|| match text {
        " " => "Space".into(),
        "<" => ",".into(),
        ">" => ".".into(),
        "{" => "[".into(),
        "}" => "]".into(),
        t => t.to_uppercase(),
    });
    let shift = shift && base != "+";
    Some([(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &base)
}

/// What the window gets when a key with this name is pressed.
pub fn key_text(name: &str) -> SharedString {
    NAMED.iter().find(|n| n.1 == name).map_or_else(|| name.into(), |n| n.0.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(key_name("o", true, false, false).as_deref(), Some("Ctrl+O"));
        assert_eq!(key_name(" ", false, false, false).as_deref(), Some("Space"));
        assert_eq!(key_name(">", false, true, false).as_deref(), Some("Shift+."));
        assert_eq!(key_name(&SharedString::from(Key::LeftArrow), true, false, true).as_deref(), Some("Ctrl+Alt+Left"));
        assert_eq!(key_name(&SharedString::from(Key::Shift), false, true, false), None);
    }

    #[test]
    fn no_key_is_used_twice() {
        let mut seen = std::collections::HashMap::new();
        for (id, _, keys) in ACTIONS {
            for key in keys.split(' ').filter(|k| !k.is_empty()) {
                assert_eq!(seen.insert(key, id), None, "{key} is used by {id} and another action");
            }
        }
    }
}
