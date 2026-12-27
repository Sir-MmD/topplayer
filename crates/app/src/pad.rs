//! Gamepad control: the right stick looks around in VR, the rest drives playback.

use crate::later;
use gilrs::{Axis, Button, EventType, Gilrs};
use std::time::{Duration, Instant};

const BUTTONS: &[(Button, &str)] = &[
    (Button::South, "play"), (Button::East, "fullscreen"), (Button::West, "mute"), (Button::North, "subtitles"),
    (Button::DPadLeft, "skip-back"), (Button::DPadRight, "skip-forward"), (Button::DPadUp, "louder"), (Button::DPadDown, "quieter"),
    (Button::LeftTrigger, "previous"), (Button::RightTrigger, "next"), (Button::Start, "menu"), (Button::Select, "playlist"), (Button::RightThumb, "look-reset"),
];

/// Ignore the small values a resting stick reports, and make small moves finer.
fn curve(v: f32) -> f32 {
    const REST: f32 = 0.15;
    if v.abs() < REST { 0.0 } else { let v = (v.abs() - REST) / (1.0 - REST) * v.signum(); v * v.abs() }
}

pub fn start() {
    let watch = || {
        let mut pads = match Gilrs::new() {
            Ok(p) => p,
            Err(e) => return eprintln!("Gamepads are off: {e}"),
        };
        let (mut stick, mut zoom) = ((0.0f32, 0.0f32), [0.0f32; 2]);
        let mut last = Instant::now();
        loop {
            let moving = stick != (0.0, 0.0) || zoom != [0.0; 2];
            // Sleep until something happens, unless a stick is held.
            let event = pads.next_event_blocking(moving.then_some(Duration::from_millis(12)));
            match event.map(|e| e.event) {
                Some(EventType::AxisChanged(Axis::RightStickX, v, _)) => stick.0 = curve(v),
                Some(EventType::AxisChanged(Axis::RightStickY, v, _)) => stick.1 = curve(v),
                Some(EventType::ButtonChanged(Button::LeftTrigger2, v, _)) => zoom[0] = curve(v),
                Some(EventType::ButtonChanged(Button::RightTrigger2, v, _)) => zoom[1] = curve(v),
                Some(EventType::ButtonPressed(button, _)) => {
                    if let Some(&(_, id)) = BUTTONS.iter().find(|b| b.0 == button) {
                        later(move |a| if a.on("pad") { a.action(id) });
                    }
                }
                Some(EventType::Disconnected) => (stick, zoom) = ((0.0, 0.0), [0.0; 2]),
                _ => {}
            }
            let passed = last.elapsed().as_secs_f32();
            if passed >= 0.012 {
                last = Instant::now();
                let (passed, (x, y), z) = (passed.min(0.05), stick, zoom[1] - zoom[0]);
                if (x, y, z) != (0.0, 0.0, 0.0) {
                    later(move |a| if a.on("pad") { a.steer(x * 110.0 * passed, y * 110.0 * passed, 1.0 - z * passed) });
                }
            }
        }
    };
    std::thread::Builder::new().name("gamepads".into()).spawn(watch).expect("thread");
}

#[cfg(test)]
mod tests {
    #[test]
    fn stick_curve() {
        assert_eq!(super::curve(0.1), 0.0);
        assert_eq!(super::curve(-1.0), -1.0);
        assert!(super::curve(0.5) < 0.25);
    }
}
