//! pad-probe: prints what a gamepad really sends, as the game would see it.
//!
//! Console only (no Bevy window). It sets gilrs up the way `bevy_gilrs` 0.20.1
//! does (default filters off, state updates off, `axis_dpad_to_button` filter)
//! and prints every event it would turn into a Bevy gamepad event. The same
//! lines go to `pad-probe.txt` beside the exe.
//!
//! `--nofilter`: the same gilrs setup without `axis_dpad_to_button`, so D-pad
//! hats show as their `DPadX`/`DPadY` axis values (pads whose D-pad gilrs
//! already reports as buttons look the same as without the flag). Writes
//! `pad-probe-nofilter.txt`. `--wgi`: the raw Windows view (see `wgi.rs`).

mod wgi;

use gilrs::ev::filter::axis_dpad_to_button;
use gilrs::{Axis, Button, Event, EventType, Filter, Gamepad, GamepadId, GilrsBuilder};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant};

/// Stick values with |v| below this are drift: not printed.
const DEAD_ZONE: f32 = 0.25;
/// The game's stick threshold.
const GAME_THRESHOLD: f32 = 0.5;

/// Decides which axis values are worth printing: silent inside the dead zone;
/// printed when entering or leaving it, crossing +-0.5, or moving by at least
/// 0.25 since the last printed value.
struct AxisFilter {
    last: f32,
}

impl AxisFilter {
    fn new(resting: f32) -> Self {
        Self { last: resting }
    }

    fn region(v: f32) -> i8 {
        if v <= -GAME_THRESHOLD {
            -2
        } else if v <= -DEAD_ZONE {
            -1
        } else if v < DEAD_ZONE {
            0
        } else if v < GAME_THRESHOLD {
            1
        } else {
            2
        }
    }

    /// Returns true when `v` should be printed, and remembers it if so.
    fn accept(&mut self, v: f32) -> bool {
        let dead_now = v.abs() < DEAD_ZONE;
        let dead_before = self.last.abs() < DEAD_ZONE;
        let print = if dead_now {
            !dead_before
        } else {
            dead_before
                || Self::region(v) != Self::region(self.last)
                || (v - self.last).abs() >= DEAD_ZONE
        };
        if print {
            self.last = v;
        }
        print
    }
}

/// Whether an axis event is printed: D-pad axes always (they are what
/// `--nofilter` is for), others only when `filter` accepts the value.
fn print_axis(axis: Axis, value: f32, filter: &mut AxisFilter) -> bool {
    matches!(axis, Axis::DPadX | Axis::DPadY) || filter.accept(value)
}

/// Bevy `GamepadButton` variant name for a gilrs button; `Other(code)` for
/// `Unknown`. Mirrors `convert_button` in bevy_gilrs 0.20.1, src/converter.rs.
fn bevy_button_name(button: Button, code: u32) -> String {
    let name = match button {
        Button::South => "South",
        Button::East => "East",
        Button::North => "North",
        Button::West => "West",
        Button::C => "C",
        Button::Z => "Z",
        Button::LeftTrigger => "LeftTrigger",
        Button::LeftTrigger2 => "LeftTrigger2",
        Button::RightTrigger => "RightTrigger",
        Button::RightTrigger2 => "RightTrigger2",
        Button::Select => "Select",
        Button::Start => "Start",
        Button::Mode => "Mode",
        Button::LeftThumb => "LeftThumb",
        Button::RightThumb => "RightThumb",
        Button::DPadUp => "DPadUp",
        Button::DPadDown => "DPadDown",
        Button::DPadLeft => "DPadLeft",
        Button::DPadRight => "DPadRight",
        Button::Unknown => return format!("GamepadButton::Other({code})"),
    };
    format!("GamepadButton::{name}")
}

/// Bevy `GamepadAxis` variant name for a gilrs axis, or `None` when bevy_gilrs
/// drops the event (`DPadX`/`DPadY`). Mirrors `convert_axis` in bevy_gilrs
/// 0.20.1, src/converter.rs.
fn bevy_axis_name(axis: Axis, code: u32) -> Option<String> {
    let name = match axis {
        Axis::LeftStickX => "LeftStickX",
        Axis::LeftStickY => "LeftStickY",
        Axis::LeftZ => "LeftZ",
        Axis::RightStickX => "RightStickX",
        Axis::RightStickY => "RightStickY",
        Axis::RightZ => "RightZ",
        Axis::Unknown => return Some(format!("GamepadAxis::Other({code})")),
        Axis::DPadX | Axis::DPadY => return None,
    };
    Some(format!("GamepadAxis::{name}"))
}

pub(crate) struct Out {
    pub(crate) file: Option<File>,
}

impl Out {
    fn line(&mut self, text: &str) {
        println!("{text}");
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{text}");
            let _ = file.flush();
        }
    }
}

fn button_line(
    id: GamepadId,
    kind: &str,
    button: Button,
    code: gilrs::ev::Code,
    value: Option<f32>,
) -> String {
    let raw = code.into_u32();
    let value = value.map(|v| format!(" value={v:.3}")).unwrap_or_default();
    let note = if button == Button::Unknown {
        " [Unknown button: bevy_gilrs keeps it as Other(code)]"
    } else {
        ""
    };
    format!(
        "pad {id}: {kind} {button:?} code={code} (raw {raw}){value} -> {}{note}",
        bevy_button_name(button, raw)
    )
}

fn describe(id: GamepadId, pad: Gamepad<'_>) -> String {
    let uuid: String = pad.uuid().iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "pad {id}: name={:?} os_name={:?} uuid={uuid} vendor_id={:04x?} product_id={:04x?} \
         mapping_source={:?} power={:?} ff_supported={}",
        pad.name(),
        pad.os_name(),
        pad.vendor_id(),
        pad.product_id(),
        pad.mapping_source(),
        pad.power_info(),
        pad.is_ff_supported(),
    )
}

/// Describes a pad and prints its resting axis values, seeding the axis filters.
fn announce(
    out: &mut Out,
    filters: &mut HashMap<(GamepadId, u32), AxisFilter>,
    id: GamepadId,
    pad: Gamepad<'_>,
) {
    out.line(&describe(id, pad));
    let mut resting: Vec<(u32, String, f32)> = pad
        .state()
        .axes()
        .map(|(code, data)| (code.into_u32(), code.to_string(), data.value()))
        .collect();
    resting.sort_by_key(|r| r.0);
    for (raw, code, value) in resting {
        filters.insert((id, raw), AxisFilter::new(value));
        out.line(&format!(
            "pad {id}: resting axis code={code} (raw {raw}) value={value:.3}"
        ));
    }
}

fn main() {
    if std::env::args().any(|a| a == "--wgi") {
        wgi::run();
        return;
    }
    let dpad_filter = !std::env::args().any(|a| a == "--nofilter");
    let file_name = if dpad_filter {
        "pad-probe.txt"
    } else {
        "pad-probe-nofilter.txt"
    };
    let path = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(file_name)))
        .unwrap_or_else(|| file_name.into());
    let file = File::create(&path).ok();
    let mut out = Out { file };
    out.line("Press every button one at a time (A B X Y, L R ZL ZR, + - Home Capture, the D-pad, both stick clicks), then move each stick. Close the window to stop. Run `pad-probe.exe --wgi` for the raw Windows view.");
    if !dpad_filter {
        out.line("--nofilter: gilrs as bevy_gilrs sets it up, minus the axis_dpad_to_button filter. Hold each D-pad diagonal for a second.");
    }
    if out.file.is_none() {
        println!("(could not write {}; printing only)", path.display());
    }

    let mut gilrs = match GilrsBuilder::new()
        .with_default_filters(false)
        .set_update_state(false)
        .build()
    {
        Ok(gilrs) => gilrs,
        Err(err) => {
            out.line(&format!("gilrs failed to start: {err}"));
            return;
        }
    };

    let mut filters: HashMap<(GamepadId, u32), AxisFilter> = HashMap::new();
    let ids: Vec<GamepadId> = gilrs.gamepads().map(|(id, _)| id).collect();
    if ids.is_empty() {
        out.line("no gamepad connected yet");
    }
    for id in ids {
        announce(&mut out, &mut filters, id, gilrs.gamepad(id));
    }
    let mut last_held = Instant::now();

    loop {
        loop {
            let next = if dpad_filter {
                gilrs
                    .next_event()
                    .filter_ev(&axis_dpad_to_button, &mut gilrs)
            } else {
                gilrs.next_event()
            };
            let Some(Event { id, event, .. }) = next else {
                break;
            };
            gilrs.update(&Event::new(id, event));
            match event {
                EventType::Connected => {
                    out.line("event Connected");
                    announce(&mut out, &mut filters, id, gilrs.gamepad(id));
                }
                EventType::Disconnected => out.line(&format!("pad {id}: event Disconnected")),
                EventType::Dropped => out.line(&format!("pad {id}: event Dropped")),
                EventType::ForceFeedbackEffectCompleted => {
                    out.line(&format!("pad {id}: event ForceFeedbackEffectCompleted"));
                }
                EventType::ButtonPressed(button, code) => {
                    out.line(&button_line(id, "ButtonPressed", button, code, None));
                }
                EventType::ButtonReleased(button, code) => {
                    out.line(&button_line(id, "ButtonReleased", button, code, None));
                }
                EventType::ButtonRepeated(button, code) => {
                    out.line(&button_line(id, "ButtonRepeated", button, code, None));
                }
                EventType::ButtonChanged(button, value, code) => {
                    out.line(&button_line(id, "ButtonChanged", button, code, Some(value)));
                }
                EventType::AxisChanged(axis, value, code) => {
                    let raw = code.into_u32();
                    let filter = filters
                        .entry((id, raw))
                        .or_insert_with(|| AxisFilter::new(0.0));
                    if print_axis(axis, value, filter) {
                        let bevy = bevy_axis_name(axis, raw)
                            .unwrap_or_else(|| "(dropped by bevy_gilrs)".into());
                        out.line(&format!(
                            "pad {id}: AxisChanged {axis:?} code={code} (raw {raw}) value={value:.3} -> {bevy}"
                        ));
                    }
                }
                other => out.line(&format!("pad {id}: event {other:?}")),
            }
        }
        if last_held.elapsed() >= Duration::from_secs(1) {
            last_held = Instant::now();
            for (id, pad) in gilrs.gamepads() {
                let mut held: Vec<u32> = pad
                    .state()
                    .buttons()
                    .filter(|(_, data)| data.is_pressed())
                    .map(|(code, _)| code.into_u32())
                    .collect();
                if !held.is_empty() {
                    held.sort_unstable();
                    out.line(&format!("pad {id}: raw state, pressed codes {held:?}"));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_map_to_bevy_names() {
        assert_eq!(bevy_button_name(Button::South, 1), "GamepadButton::South");
        assert_eq!(bevy_button_name(Button::Start, 1), "GamepadButton::Start");
        assert_eq!(
            bevy_button_name(Button::DPadLeft, 1),
            "GamepadButton::DPadLeft"
        );
        assert_eq!(
            bevy_button_name(Button::Unknown, 42),
            "GamepadButton::Other(42)"
        );
    }

    #[test]
    fn axes_map_to_bevy_names() {
        assert_eq!(
            bevy_axis_name(Axis::LeftStickX, 0).unwrap(),
            "GamepadAxis::LeftStickX"
        );
        assert_eq!(
            bevy_axis_name(Axis::Unknown, 7).unwrap(),
            "GamepadAxis::Other(7)"
        );
        assert_eq!(bevy_axis_name(Axis::DPadX, 0), None);
    }

    #[test]
    fn dpad_axes_always_print_and_sticks_go_through_the_filter() {
        let mut f = AxisFilter::new(0.0);
        assert!(print_axis(Axis::DPadX, -1.0, &mut f));
        assert!(print_axis(Axis::DPadY, 0.0, &mut f));
        assert!(!print_axis(Axis::LeftStickX, 0.1, &mut f));
    }

    #[test]
    fn drift_inside_the_dead_zone_is_silent() {
        let mut f = AxisFilter::new(-0.06);
        assert!(!f.accept(-0.09));
        assert!(!f.accept(0.1));
        assert!(!f.accept(0.24));
    }

    #[test]
    fn leaving_and_entering_the_dead_zone_prints() {
        let mut f = AxisFilter::new(0.0);
        assert!(f.accept(0.3));
        assert!(!f.accept(0.35));
        assert!(f.accept(0.1));
    }

    #[test]
    fn crossing_the_game_threshold_prints() {
        let mut f = AxisFilter::new(0.0);
        assert!(f.accept(0.45));
        assert!(f.accept(0.55));
        assert!(f.accept(0.45));
        assert!(f.accept(-0.6));
    }

    #[test]
    fn a_big_move_inside_one_region_prints() {
        let mut f = AxisFilter::new(0.0);
        assert!(f.accept(0.55));
        assert!(!f.accept(0.7));
        assert!(f.accept(0.9));
    }
}
