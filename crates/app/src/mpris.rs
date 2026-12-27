//! Media keys and desktop controls over D-Bus (MPRIS), and "open in the window that is running".

use crate::later;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use zbus::blocking::{Connection, Proxy, connection::Builder};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const NAME: &str = "org.mpris.MediaPlayer2.topplayer";
const PATH: &str = "/org/mpris/MediaPlayer2";

/// What the desktop shows about playback.
#[derive(Clone, Default, PartialEq)]
pub struct Now {
    pub status: &'static str,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub seconds: f64,
    pub position: f64,
    pub volume: f64,
    pub speed: f64,
    pub repeat: String,
    pub shuffle: bool,
    pub full: bool,
}

type Shared = Arc<Mutex<Now>>;

struct Root(Shared);
struct Player(Shared);
struct Opener;

/// Run a menu action on the interface thread.
fn act(id: &'static str) {
    later(move |a| a.action(id));
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        later(|a| a.raise());
    }
    fn quit(&self) {
        act("quit");
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_set_fullscreen(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn fullscreen(&self) -> bool {
        self.0.lock().unwrap().full
    }
    #[zbus(property)]
    fn set_fullscreen(&self, on: bool) {
        if self.0.lock().unwrap().full != on {
            act("fullscreen");
        }
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "TopPlayer"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "topplayer"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<&str> {
        vec!["file", "http", "https", "ftp", "rtsp", "rtmp", "udp"]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<&str> {
        vec!["video/mp4", "video/x-matroska", "video/webm", "video/quicktime", "video/x-msvideo", "video/mp2t", "audio/mpeg", "audio/flac", "audio/ogg", "audio/mp4"]
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        act("next");
    }
    fn previous(&self) {
        act("previous");
    }
    fn play_pause(&self) {
        act("play");
    }
    fn play(&self) {
        later(|a| if !a.is_playing() { a.action("play") });
    }
    fn pause(&self) {
        later(|a| a.set("pause", "yes"));
    }
    fn stop(&self) {
        act("stop");
    }
    fn seek(&self, microseconds: i64) {
        later(move |a| a.run(&["seek", &(microseconds as f64 / 1e6).to_string(), "relative+exact"]));
    }
    fn set_position(&self, _track: ObjectPath<'_>, microseconds: i64) {
        later(move |a| a.run(&["seek", &(microseconds as f64 / 1e6).to_string(), "absolute+exact"]));
    }
    fn open_uri(&self, uri: String) {
        later(move |a| a.open(vec![crate::address::path_of(&uri)]));
    }
    #[zbus(signal)]
    async fn seeked(emitter: &zbus::object_server::SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.0.lock().unwrap().status.to_string()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let now = self.0.lock().unwrap();
        let mut m = HashMap::new();
        let mut put = |key: &str, value: Value| {
            if let Ok(v) = value.try_into() {
                m.insert(key.to_string(), v);
            }
        };
        put("mpris:trackid", Value::from(ObjectPath::from_static_str_unchecked("/topplayer/current")));
        put("xesam:title", Value::from(now.title.clone()));
        put("mpris:length", Value::from((now.seconds * 1e6) as i64));
        put("xesam:url", Value::from(if now.path.contains("://") { now.path.clone() } else { format!("file://{}", crate::address::encode(&now.path)) }));
        if !now.artist.is_empty() {
            put("xesam:artist", Value::from(vec![now.artist.clone()]));
        }
        m
    }
    #[zbus(property)]
    fn loop_status(&self) -> &str {
        match self.0.lock().unwrap().repeat.as_str() {
            "one" => "Track",
            "all" => "Playlist",
            _ => "None",
        }
    }
    #[zbus(property)]
    fn set_loop_status(&self, value: String) {
        let value = match value.as_str() { "Track" => "one", "Playlist" => "all", _ => "off" };
        later(move |a| a.set_opt("repeat", value));
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.0.lock().unwrap().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, on: bool) {
        later(move |a| a.set_opt("shuffle", if on { "yes" } else { "no" }));
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.0.lock().unwrap().speed
    }
    #[zbus(property)]
    fn set_rate(&self, rate: f64) {
        later(move |a| a.set("speed", &rate.clamp(0.25, 4.0).to_string()));
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.25
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        4.0
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.0.lock().unwrap().volume
    }
    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        later(move |a| a.set("volume", &(volume.clamp(0.0, 1.5) * 100.0).to_string()));
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        (self.0.lock().unwrap().position * 1e6) as i64
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

#[zbus::interface(name = "topplayer.App")]
impl Opener {
    fn open(&self, files: Vec<String>) {
        later(move |a| {
            a.open(files);
            a.raise();
        });
    }
}

/// Hand the files to a player that is already running. False when there is none.
pub fn hand_over(files: &[String]) -> bool {
    let send = || -> zbus::Result<()> {
        let bus = Connection::session()?;
        Proxy::new(&bus, NAME, PATH, "topplayer.App")?.call::<_, _, ()>("Open", &(files,))
    };
    send().is_ok()
}

/// Offer the controls on the session bus. Send a [`Now`] whenever something changes.
pub fn start() -> Sender<Now> {
    let (send, receive) = channel();
    std::thread::Builder::new()
        .name("media keys".into())
        .spawn(move || {
            if let Err(e) = serve(&receive) {
                eprintln!("Media keys are off: {e}");
            }
        })
        .expect("thread");
    send
}

fn serve(changes: &Receiver<Now>) -> zbus::Result<()> {
    let shared: Shared = Arc::new(Mutex::new(Now { status: "Stopped", speed: 1.0, volume: 1.0, ..Default::default() }));
    let build = |name: String| -> zbus::Result<Connection> {
        Builder::session()?.name(name)?.serve_at(PATH, Root(shared.clone()))?.serve_at(PATH, Player(shared.clone()))?.serve_at(PATH, Opener)?.build()
    };
    // A second window gets its own name, as the MPRIS rules ask.
    let bus = build(NAME.into()).or_else(|_| build(format!("{NAME}.instance{}", std::process::id())))?;
    let player = bus.object_server().interface::<_, Player>(PATH)?;
    let root = bus.object_server().interface::<_, Root>(PATH)?;
    while let Ok(new) = changes.recv() {
        let old = std::mem::replace(&mut *shared.lock().unwrap(), new.clone());
        let emitter = player.signal_emitter();
        zbus::block_on(async {
            let p = player.get();
            if old.status != new.status {
                p.playback_status_changed(emitter).await?;
            }
            if (&old.path, &old.title, old.seconds as i64) != (&new.path, &new.title, new.seconds as i64) {
                p.metadata_changed(emitter).await?;
            } else if (new.position - old.position).abs() > 2.0 {
                Player::seeked(emitter, (new.position * 1e6) as i64).await?;
            }
            if old.volume != new.volume {
                p.volume_changed(emitter).await?;
            }
            if old.speed != new.speed {
                p.rate_changed(emitter).await?;
            }
            if old.repeat != new.repeat {
                p.loop_status_changed(emitter).await?;
            }
            if old.shuffle != new.shuffle {
                p.shuffle_changed(emitter).await?;
            }
            if old.full != new.full {
                root.get().fullscreen_changed(root.signal_emitter()).await?;
            }
            zbus::Result::Ok(())
        })?;
    }
    Ok(())
}
