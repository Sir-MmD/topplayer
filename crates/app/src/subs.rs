//! Subtitle lines as data: reading, writing, moving in time, merging.

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Seconds from `1:02:03.456`, `02:03,4` and the like.
pub fn seconds(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() || text.split(':').count() > 3 {
        return None;
    }
    text.split(':').try_fold(0.0, |total, part| part.trim().parse::<f64>().ok().filter(|n| *n >= 0.0).map(|n| total * 60.0 + n))
}

/// `h:mm:ss` with `digits` places after `point`.
fn stamp(t: f64, point: char, digits: usize, hours: usize) -> String {
    let unit = 10u64.pow(digits as u32);
    let n = (t.max(0.0) * unit as f64).round() as u64;
    let (s, part) = (n / unit, n % unit);
    format!("{:0hours$}:{:02}:{:02}{point}{part:0digits$}", s / 3600, s / 60 % 60, s % 60)
}

pub fn show_time(t: f64) -> String {
    stamp(t, '.', 2, 1)
}

/// SRT or WebVTT.
pub fn parse(text: &str) -> Vec<Line> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<Line> = Vec::new();
    let mut open = false;
    let rows: Vec<&str> = text.lines().collect();
    for (i, row) in rows.iter().enumerate() {
        if let Some((a, b)) = row.split_once("-->") {
            // WebVTT may add settings after the end time.
            let end = b.split_whitespace().next().and_then(seconds);
            if let (Some(start), Some(end)) = (seconds(a), end) {
                // The row above is this cue's number, not text of the cue before.
                if open && let Some(last) = out.last_mut() && i > 0 && last.text.ends_with(rows[i - 1]) {
                    let keep = last.text.len() - rows[i - 1].len();
                    last.text.truncate(keep);
                    last.text = last.text.trim_end().into();
                }
                out.push(Line { start, end, text: String::new() });
                open = true;
            }
        } else if row.trim().is_empty() {
            open = false;
        } else if open && let Some(last) = out.last_mut() {
            if !last.text.is_empty() {
                last.text.push('\n');
            }
            last.text.push_str(row.trim_end());
        }
    }
    out.retain(|l| !l.text.trim().is_empty());
    out
}

pub fn to_srt(lines: &[Line]) -> String {
    lines.iter().enumerate().map(|(i, l)| format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(l.start, ',', 3, 2), stamp(l.end, ',', 3, 2), l.text.trim())).collect()
}

pub fn to_vtt(lines: &[Line]) -> String {
    "WEBVTT\n\n".to_string() + &lines.iter().map(|l| format!("{} --> {}\n{}\n\n", stamp(l.start, '.', 3, 2), stamp(l.end, '.', 3, 2), l.text.trim())).collect::<String>()
}

/// Change every time stamp of an ASS or SSA file and keep its styles.
pub fn retime_ass(text: &str, f: impl Fn(f64) -> f64) -> String {
    let row = |line: &str| -> Option<String> {
        let (kind, rest) = line.split_once(':')?;
        if !["Dialogue", "Comment"].contains(&kind) {
            return None;
        }
        let mut parts = rest.splitn(4, ',');
        let (layer, start, end, tail) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let new = |t: &str| seconds(t).map(|t| stamp(f(t), '.', 2, 1));
        Some(format!("{kind}:{layer},{},{},{tail}", new(start)?, new(end)?))
    };
    text.lines().map(|l| row(l).unwrap_or_else(|| l.to_string()) + "\n").collect()
}

/// Move lines `from` onwards by `by` seconds.
pub fn shift(lines: &mut [Line], from: usize, by: f64) {
    for l in lines.iter_mut().skip(from) {
        (l.start, l.end) = ((l.start + by).max(0.0), (l.end + by).max(0.0));
    }
}

/// The time change that puts `a.0` at `a.1` and `b.0` at `b.1`, for drifting subtitles.
pub fn stretch(a: (f64, f64), b: (f64, f64)) -> impl Fn(f64) -> f64 {
    let scale = if (b.0 - a.0).abs() < 0.001 { 1.0 } else { (b.1 - a.1) / (b.0 - a.0) };
    move |t| (a.1 + (t - a.0) * scale).max(0.0)
}

/// Both files in one: lines at the same time are stacked, `b` below `a`.
pub fn merge(a: &[Line], b: &[Line]) -> Vec<Line> {
    let mut out = a.to_vec();
    for l in b {
        let mid = (l.start + l.end) / 2.0;
        match out[..a.len()].iter_mut().find(|o| o.start <= mid && mid < o.end) {
            Some(o) => {
                o.text = format!("{}\n{}", o.text, l.text);
                (o.start, o.end) = (o.start.min(l.start), o.end.max(l.end));
            }
            None => out.push(l.clone()),
        }
    }
    out.sort_by(|x, y| x.start.total_cmp(&y.start));
    out
}

/// Text without markup, for translation and lists.
pub fn plain(text: &str) -> String {
    let (mut out, mut tag, mut brace) = (String::new(), false, false);
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            '{' => brace = true,
            '}' if brace => brace = false,
            _ if tag || brace => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\nthere\r\n\r\n2\r\n00:01:00,000 --> 00:01:02,000\r\n<i>Second</i>\r\n3\r\n01:00:00,000 --> 01:00:01,000\r\nNo gap before\r\n";

    #[test]
    fn reads_and_writes() {
        let l = parse(SRT);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0], Line { start: 1.0, end: 2.5, text: "Hello\nthere".into() });
        assert_eq!(l[1].text, "<i>Second</i>");
        assert_eq!(l[2].start, 3600.0);
        assert_eq!(parse(&to_srt(&l)), l);
        assert_eq!(parse(&to_vtt(&l)), l);
        let vtt = "WEBVTT\n\nNOTE x\n\n00:01.000 --> 00:02.000 align:start\nHi\n";
        assert_eq!(parse(vtt), [Line { start: 1.0, end: 2.0, text: "Hi".into() }]);
        assert_eq!(plain("{\\an8}<b>Up</b> 2 > 1"), "Up 2 > 1");
        assert_eq!(seconds("1:02:03,5"), Some(3723.5));
        assert_eq!(seconds("abc"), None);
    }

    #[test]
    fn moves_in_time() {
        let mut l = parse(SRT);
        shift(&mut l, 1, -2.0);
        assert_eq!((l[0].start, l[1].start), (1.0, 58.0));
        // 25 to 23.976 frames per second.
        let f = stretch((0.0, 0.0), (1000.0, 1000.0 * 25.0 / 23.976));
        assert!((f(3600.0) - 3753.75).abs() < 0.01);
        let ass = "[Events]\nFormat: Layer, Start, End, Style\nDialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\i1}Hi, you\n";
        assert_eq!(retime_ass(ass, |t| t + 1.5), "[Events]\nFormat: Layer, Start, End, Style\nDialogue: 0,0:00:02.50,0:00:04.00,Default,,0,0,0,,{\\i1}Hi, you\n");
    }

    #[test]
    fn merges() {
        let a = [Line { start: 1.0, end: 3.0, text: "One".into() }];
        let b = [Line { start: 1.2, end: 3.1, text: "Bir".into() }, Line { start: 0.0, end: 0.5, text: "Sıfır".into() }];
        let m = merge(&a, &b);
        assert_eq!((m[0].text.as_str(), m[1].text.as_str(), m[1].end), ("Sıfır", "One\nBir", 3.1));
    }
}
