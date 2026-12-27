//! What a file says about its own VR and 3D format.

use crate::{App, later};
use serde_json::Value;
use topplayer_vr::Tags;

/// Read the spherical and stereo data of the first picture track.
fn tags(probe: &Value) -> Tags {
    let stream = &probe["streams"][0];
    let mut out = Tags { covers: 1.0, ..Default::default() };
    for data in stream["side_data_list"].as_array().into_iter().flatten() {
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_string();
        match data["side_data_type"].as_str() {
            Some("Spherical Mapping") => {
                out.projection = text("projection");
                let n = |key: &str| data[key].as_f64().unwrap_or(0.0);
                let shown = stream["width"].as_f64().unwrap_or(0.0);
                let cut = n("bound_left") + n("bound_right");
                if shown > 0.0 {
                    out.covers = (shown / (shown + cut)) as f32;
                }
            }
            Some("Stereo 3D") => {
                out.stereo = text("type");
                out.inverted = data["inverted"].as_i64() == Some(1);
            }
            _ => {}
        }
    }
    out
}

fn probe(file: &str) -> Option<Value> {
    let out = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,profile,width,height:stream_side_data", "-of", "json"])
        .arg(file)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

impl App {
    /// Ask the file about its format in the background, and use the answer if nothing was changed by hand since.
    pub fn read_format(&self, path: String) {
        if !std::path::Path::new(&path).is_file() {
            return;
        }
        std::thread::spawn(move || {
            let Some(found) = probe(&path) else { return };
            later(move |a| {
                if a.player.get("path").as_deref() != Some(&path) {
                    return;
                }
                let tags = tags(&found);
                let guess = a.state.borrow().guess;
                let better = guess.with(&tags);
                let now = a.state.borrow().vr;
                if better != guess && (now.projection, now.layout, now.swap_eyes) == (guess.projection, guess.layout, guess.swap_eyes) {
                    a.state.borrow_mut().guess = better;
                    a.change_vr(None, |v| (v.projection, v.layout, v.swap_eyes) = (better.projection, better.layout, better.swap_eyes));
                }
            });
        });
    }

    /// Subtitles with their own look or made of pictures, which only mpv can draw.
    pub fn styled_subtitles(&self) -> bool {
        let codec = |track: &str| self.player.get(&format!("current-tracks/{track}/codec")).unwrap_or_default();
        ["sub", "sub2"].iter().any(|t| ["ass", "ssa", "hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "xsub", "dvb_teletext", "arib_caption"].contains(&codec(t).as_str()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_ffprobe() {
        let probe = serde_json::json!({"streams": [{"width": 4096, "side_data_list": [
            {"side_data_type": "Stereo 3D", "type": "side by side", "inverted": 1},
            {"side_data_type": "Spherical Mapping", "projection": "tiled equirectangular", "bound_left": 2048, "bound_right": 2048}]}]});
        let t = super::tags(&probe);
        assert_eq!((t.projection.as_str(), t.covers, t.stereo.as_str(), t.inverted), ("tiled equirectangular", 0.5, "side by side", true));
        assert_eq!(super::tags(&serde_json::json!({})).projection, "");
    }
}
