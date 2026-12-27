//! Things that need another program or the network: ffmpeg, curl, subtitle search, translation,
//! speech to text and network folders. Everything here blocks, so call it from a job.

use crate::lang::{tr, trf};
use crate::lists::{Entry, is_media};
use crate::subs::Line;
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, String>;

/// Run a program and return what it prints. The error is its last message.
pub fn run(program: &str, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { trf("{} is not installed", &[program]) } else { format!("{program}: {e}") })?;
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        pipe.write_all(input).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let all = String::from_utf8_lossy(&out.stderr);
    Err(all.lines().rev().find(|l| !l.trim().is_empty()).map_or_else(|| tr("it failed without a message"), |l| l.trim().chars().take(200).collect()))
}

pub fn ffmpeg(args: &[&str]) -> Result<()> {
    run("ffmpeg", &[&["-v", "error", "-nostdin", "-y"], args].concat(), None).map(|_| ())
}

/// One web request. Headers and body go through standard input, so keys stay out of the process list.
pub fn curl(url: &str, method: &str, headers: &[String], body: Option<&str>) -> Result<Vec<u8>> {
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "").replace('\t', "\\t");
    let mut config = format!("url = \"{}\"\nrequest = \"{method}\"\n", quote(url));
    for h in headers {
        config += &format!("header = \"{}\"\n", quote(h));
    }
    if let Some(b) = body {
        config += &format!("data-raw = \"{}\"\n", quote(b));
    }
    let agent = concat!("TopPlayer v", env!("CARGO_PKG_VERSION"));
    run("curl", &["-sS", "--fail", "-L", "--globoff", "--connect-timeout", "15", "--max-time", "120", "-A", agent, "-K", "-"], Some(config.as_bytes())).map_err(|e| e.trim_start_matches("curl: ").to_string())
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

fn read_json(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|_| "the server sent something unexpected".into())
}

// Subtitles from a video or file

/// Read a subtitle track as lines. `track` counts subtitle tracks from 0.
pub fn read_lines(file: &str, track: usize, encoding: &str) -> Result<Vec<Line>> {
    let map = format!("0:s:{track}");
    let get = |encoding: Option<&str>| {
        let mut args = vec!["-v", "error", "-nostdin"];
        if let Some(e) = encoding {
            args.extend(["-sub_charenc", e]);
        }
        args.extend(["-i", file, "-map", &map, "-f", "srt", "-"]);
        run("ffmpeg", &args, None)
    };
    let known = !["", "auto", "utf-8"].contains(&encoding);
    // Old files are rarely UTF-8, so try the common western encoding before giving up.
    let out = if known { get(Some(encoding)) } else { get(None).or_else(|e| get(Some("cp1252")).map_err(|_| e)) }?;
    let lines = crate::subs::parse(&text(out));
    if lines.is_empty() { Err("no text in this subtitle track".into()) } else { Ok(lines) }
}

// Subtitle search

pub struct Found {
    pub id: i64,
    pub name: String,
    pub language: String,
    pub downloads: i64,
    /// Made for exactly this video file.
    pub exact: bool,
}

/// The file fingerprint subtitle sites use: size plus the first and last 64 KiB as numbers.
pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    const PART: u64 = 65536;
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut sum = size;
    if size >= PART * 2 {
        let mut buffer = vec![0; PART as usize];
        for at in [0, size - PART] {
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut buffer)?;
            sum = buffer.as_chunks::<8>().0.iter().fold(sum, |s, c| s.wrapping_add(u64::from_le_bytes(*c)));
        }
    }
    Ok(format!("{sum:016x}"))
}

pub fn find_subtitles(address: &str, key: &str, languages: &str, name: &str, hash: Option<String>) -> Result<Vec<Found>> {
    if key.is_empty() {
        return Err("add your free OpenSubtitles key in Preferences, Subtitle tools".into());
    }
    let languages = languages.replace(' ', "").to_lowercase();
    let mut query = format!("languages={}", crate::drop::encode(&languages).replace("%2C", ","));
    if let Some(h) = hash {
        query += &format!("&moviehash={h}");
    }
    query += &format!("&query={}", crate::drop::encode(&name.to_lowercase()).replace('/', "%2F"));
    let reply = read_json(&curl(&format!("{address}/subtitles?{query}"), "GET", &[format!("Api-Key: {key}"), "Accept: application/json".into()], None)?)?;
    let mut out: Vec<Found> = reply["data"].as_array().into_iter().flatten().filter_map(|item| {
        let a = &item["attributes"];
        let file = &a["files"][0];
        Some(Found {
            id: file["file_id"].as_i64()?,
            name: a["release"].as_str().filter(|r| !r.is_empty()).or(file["file_name"].as_str()).unwrap_or("?").into(),
            language: a["language"].as_str().unwrap_or("?").into(),
            downloads: a["download_count"].as_i64().unwrap_or(0),
            exact: a["moviehash_match"].as_bool().unwrap_or(false),
        })
    }).collect();
    out.sort_by_key(|f| (!f.exact, -f.downloads));
    Ok(out)
}

pub fn fetch_subtitle(address: &str, key: &str, id: i64) -> Result<String> {
    let headers = [format!("Api-Key: {key}"), "Accept: application/json".into(), "Content-Type: application/json".into()];
    let reply = read_json(&curl(&format!("{address}/download"), "POST", &headers, Some(&json!({ "file_id": id }).to_string()))?)?;
    let link = reply["link"].as_str().ok_or_else(|| reply["message"].as_str().unwrap_or("no download link").to_string())?;
    curl(link, "GET", &[], None).map(text)
}

// Translation

/// Translate every line. `service` is `libre` (needs an address) or `deepl` (needs a key).
pub fn translate(lines: &[Line], service: &str, address: &str, key: &str, to: &str) -> Result<Vec<Line>> {
    let mut out = lines.to_vec();
    for part in out.chunks_mut(40) {
        let words: Vec<String> = part.iter().map(|l| crate::subs::plain(&l.text)).collect();
        let mut headers = vec!["Content-Type: application/json".to_string()];
        let (url, body) = if service == "deepl" {
            if key.is_empty() {
                return Err("add your DeepL key in Preferences, Subtitle tools".into());
            }
            headers.push(format!("Authorization: DeepL-Auth-Key {key}"));
            let host = if !address.is_empty() { address } else if key.ends_with(":fx") { "https://api-free.deepl.com" } else { "https://api.deepl.com" };
            (format!("{host}/v2/translate"), json!({ "text": words, "target_lang": to.to_uppercase() }))
        } else {
            if address.is_empty() {
                return Err("add a LibreTranslate address in Preferences, Subtitle tools".into());
            }
            let mut body = json!({ "q": words, "source": "auto", "target": to.to_lowercase(), "format": "text" });
            if !key.is_empty() {
                body["api_key"] = key.into();
            }
            (format!("{}/translate", address.trim_end_matches('/')), body)
        };
        let reply = read_json(&curl(&url, "POST", &headers, Some(&body.to_string()))?)?;
        let list = if service == "deepl" { &reply["translations"] } else { &reply["translatedText"] };
        let list = list.as_array().filter(|l| l.len() == part.len()).ok_or("the translation came back incomplete")?;
        for (line, new) in part.iter_mut().zip(list) {
            line.text = new.as_str().or(new["text"].as_str()).unwrap_or(&line.text).to_string();
        }
    }
    Ok(out)
}

// Speech to text

/// Write subtitles from the sound with whisper.cpp.
pub fn listen(program: &str, model: &Path, file: &str, track: usize, language: &str, to_english: bool) -> Result<Vec<Line>> {
    if !model.is_file() {
        return Err("get a speech model first".into());
    }
    let folder = std::env::temp_dir().join(format!("topplayer-speech-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let (sound, out) = (folder.join("sound.wav"), folder.join("out"));
    let work = || -> Result<Vec<Line>> {
        ffmpeg(&["-i", file, "-map", &format!("0:a:{track}"), "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", &sound.to_string_lossy()])?;
        let (model, sound, out) = (model.to_string_lossy(), sound.to_string_lossy(), out.to_string_lossy());
        let mut args = vec!["-m", &model, "-l", if language.is_empty() { "auto" } else { language }, "-osrt", "-of", &out, "-f", &sound, "-np", "-ml", "84", "-sow"];
        if to_english {
            args.push("-tr");
        }
        run(program, &args, None)?;
        let lines = crate::subs::parse(&std::fs::read_to_string(format!("{out}.srt")).map_err(|e| e.to_string())?);
        if lines.is_empty() { Err("no speech found".into()) } else { Ok(lines) }
    };
    let result = work();
    std::fs::remove_dir_all(&folder).ok();
    result
}

pub fn get_model(name: &str, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
    let part = to.with_extension("part");
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin");
    run("curl", &["-sS", "--fail", "-L", "--connect-timeout", "15", "-o", &part.to_string_lossy(), &url], None)?;
    std::fs::rename(part, to).map_err(|e| e.to_string())
}

// Network folders

/// What is inside an ftp, sftp, WebDAV or plain web folder: subfolders, then playable files.
pub fn folder(address: &str) -> Result<Vec<Entry>> {
    let (scheme, rest) = address.split_once("://").ok_or("not an address")?;
    let root = format!("{scheme}://{}", rest.split('/').next().unwrap_or(rest));
    let names: Vec<String> = if scheme.starts_with("ftp") || scheme == "sftp" {
        listing(&text(curl(address, "", &[], None)?))
    } else {
        // Try WebDAV first, then the index page that web servers show.
        match curl(address, "PROPFIND", &["Depth: 1".into()], None) {
            Ok(xml) => between(&text(xml), "href>", "<"),
            Err(_) => between(&text(curl(address, "GET", &[], None)?), "href=\"", "\""),
        }
    };
    let here = address.trim_end_matches('/').to_string() + "/";
    let mut out: Vec<Entry> = Vec::new();
    for name in names {
        let name = name.replace("&amp;", "&");
        let full = if name.contains("://") { name } else if name.starts_with('/') { format!("{root}{name}") } else { format!("{here}{name}") };
        // Only what is directly inside, so links to the parent or to sort orders are left out.
        let inside = full.strip_prefix(&here).or_else(|| bare(&full).strip_prefix(&bare(&here)).map(|_| &full[full.trim_end_matches('/').rfind('/').map_or(0, |i| i + 1)..]));
        let Some(inside) = inside.filter(|n| !n.trim_end_matches('/').is_empty() && !n.starts_with(['?', '#', '.']) && !n.trim_end_matches('/').contains('/')) else { continue };
        let title = crate::drop::path_of(&format!("file:///{}", inside.trim_end_matches('/')))[1..].to_string();
        if (inside.ends_with('/') || is_media(&title)) && !out.iter().any(|e| e.path == format!("{here}{inside}")) {
            out.push(Entry { title: if inside.ends_with('/') { title + "/" } else { title }, ..Entry::new(format!("{here}{inside}")) });
        }
    }
    out.sort_by(|a, b| b.is_folder().cmp(&a.is_folder()).then_with(|| crate::lists::natural(&a.title, &b.title)));
    if rest.trim_end_matches('/').contains('/') {
        let up = here.trim_end_matches('/').rfind('/').map_or(here.clone(), |i| here[..=i].to_string());
        out.insert(0, Entry { title: "../".into(), ..Entry::new(up) });
    }
    Ok(out)
}

/// The address without a user name, since servers leave it out of their links.
fn bare(address: &str) -> String {
    match address.split_once("://") {
        Some((s, r)) => { let host = r.split('/').next().unwrap_or(""); format!("{s}://{}", &r[host.rfind('@').map_or(0, |i| i + 1)..]) }
        None => address.into(),
    }
}

fn between(text: &str, open: &str, close: &str) -> Vec<String> {
    text.split(open).skip(1).filter_map(|t| t.split_once(close)).map(|t| t.0.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// Names from an ftp listing, with a slash after folders and spaces encoded for the address.
fn listing(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|row| {
            // drwxr-xr-x 2 user group 4096 Jan 1 12:00 Name with spaces
            let mut rest = row.trim_end();
            for _ in 0..8 {
                rest = rest.trim_start();
                rest = &rest[rest.find(' ')?..];
            }
            let name = rest.trim_start().split(" -> ").next().unwrap_or("");
            (!name.is_empty() && name != "." && name != "..").then(|| crate::drop::encode(name) + if row.starts_with('d') { "/" } else { "" })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    /// A small web server that answers each path with fixed text and keeps the requests.
    fn server(answers: Vec<(&'static str, String)>) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (send, seen) = std::sync::mpsc::channel();
        let here = address.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut read = BufReader::new(stream.try_clone().unwrap());
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" { break }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") { length = n.trim().parse().unwrap_or(0) }
                    head += &line;
                }
                let mut body = vec![0; length];
                read.read_exact(&mut body).ok();
                let answer = answers.iter().find(|a| head.starts_with(a.0)).map(|a| a.1.replace("{here}", &here));
                let (code, answer) = answer.map_or(("405 No", String::new()), |a| ("200 OK", a));
                write!(&stream, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).ok();
                send.send(head + &String::from_utf8_lossy(&body)).ok();
            }
        });
        (address, seen)
    }

    #[test]
    fn subtitle_search() {
        let reply = r#"{"data":[
            {"attributes":{"language":"en","download_count":900,"release":"Popular","files":[{"file_id":1,"file_name":"a"}]}},
            {"attributes":{"language":"tr","download_count":5,"release":"","moviehash_match":true,"files":[{"file_id":2,"file_name":"exact.srt"}]}}]}"#;
        let (at, seen) = server(vec![("GET /subtitles", reply.into()), ("POST /download", r#"{"link":"{here}/file"}"#.into()), ("GET /file", "1\n00:00:01,000 --> 00:00:02,000\nHi\n".into())]);
        let found = find_subtitles(&at, "KEY", "en, TR", "My Film/2", Some("00ff".into())).unwrap();
        assert_eq!((found[0].id, found[0].name.as_str(), found[1].id), (2, "exact.srt", 1));
        let request = seen.recv().unwrap();
        assert!(request.starts_with("GET /subtitles?languages=en,tr&moviehash=00ff&query=my%20film%2F2 "), "{request}");
        assert!(request.contains("Api-Key: KEY"));
        assert!(fetch_subtitle(&at, "KEY", 2).unwrap().contains("Hi"));
        assert!(seen.recv().unwrap().ends_with(r#"{"file_id":2}"#));
        assert!(find_subtitles(&at, "", "en", "x", None).is_err());
    }

    #[test]
    fn translation() {
        let lines = [Line { start: 1.0, end: 2.0, text: "<i>Say \"hi\"</i>\nnow".into() }];
        let (at, seen) = server(vec![("POST /translate", r#"{"translatedText":["Merhaba de"]}"#.into()), ("POST /v2/translate", r#"{"translations":[{"text":"Merhaba"}]}"#.into())]);
        assert_eq!(translate(&lines, "libre", &at, "", "TR").unwrap()[0].text, "Merhaba de");
        assert!(seen.recv().unwrap().contains(r#""q":["Say \"hi\"\nnow"]"#));
        assert_eq!(translate(&lines, "deepl", &at, "k", "tr").unwrap()[0].text, "Merhaba");
        let request = seen.recv().unwrap();
        assert!(request.contains("DeepL-Auth-Key k") && request.contains(r#""target_lang":"TR""#), "{request}");
    }

    #[test]
    fn folders() {
        let dav = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/films/</d:href></d:response><d:response><d:href>/films/Old%20ones/</d:href></d:response><d:response><d:href>/films/Part%2010.mkv</d:href></d:response><d:response><d:href>/films/Part%202.mkv</d:href></d:response><d:response><d:href>/films/note.txt</d:href></d:response></d:multistatus>"#;
        let page = r#"<a href="?C=N">Name</a><a href="../">Up</a><a href="b.mp4">b</a><a href="sub/">s</a><a href="http://other/x.mkv">x</a>"#;
        let (at, _seen) = server(vec![("PROPFIND /films/", dav.into()), ("GET /web/", page.into())]);
        let names = |a: String| folder(&a).unwrap().into_iter().map(|e| (e.title, e.path)).collect::<Vec<_>>();
        let n = names(format!("{at}/films/"));
        assert_eq!(n.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["../", "Old ones/", "Part 2.mkv", "Part 10.mkv"]);
        assert_eq!((n[0].1.clone(), n[2].1.clone()), (format!("{at}/"), format!("{at}/films/Part%202.mkv")));
        assert_eq!(names(format!("{at}/web/")).iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["../", "sub/", "b.mp4"]);
        assert_eq!(listing("drwxr-xr-x 2 u g 4096 Jan 1 12:00 My films\r\n-rw-r--r-- 1 u g 9 Jan 1 2020 a b.mkv\r\n"), ["My%20films/", "a%20b.mkv"]);
    }

    #[test]
    fn fingerprints() {
        let path = std::env::temp_dir().join(format!("topplayer-hash-{}", std::process::id()));
        let mut data = vec![0u8; 200_000];
        (data[0], data[199_999]) = (1, 1);
        std::fs::write(&path, &data).unwrap();
        // size + 1 from the first bytes + 1 << 56 from the last byte.
        assert_eq!(fingerprint(&path).unwrap(), format!("{:016x}", 200_000u64 + 1 + (1 << 56)));
        std::fs::remove_file(path).ok();
    }
}
