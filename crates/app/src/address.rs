//! File paths as addresses, the way file managers and web servers write them.

/// A file path from a `file://` address; other addresses stay as they are.
pub fn path_of(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else { return uri.to_string() };
    let path = decode(&rest[rest.find('/').unwrap_or(0)..]);
    // `file:///C:/film.mkv`
    if cfg!(windows) && path.as_bytes().get(2) == Some(&b':') { path[1..].to_string() } else { path }
}

/// Undo percent-encoding.
pub fn decode(text: &str) -> String {
    let (mut out, bytes, mut i) = (Vec::new(), text.as_bytes(), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode a path for an address.
pub fn encode(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(path_of("file:///a%20b/%C3%BC.mkv"), "/a b/ü.mkv");
        assert_eq!(path_of("http://a/b%20c"), "http://a/b%20c");
        assert_eq!(path_of("file://host/v/100%.mkv"), "/v/100%.mkv");
        assert_eq!(decode(&encode("/x y/ü%.mkv")), "/x y/ü%.mkv");
        assert_eq!(path_of("file:///C:/Films/a.mkv"), if cfg!(windows) { "C:/Films/a.mkv" } else { "/C:/Films/a.mkv" });
    }
}
