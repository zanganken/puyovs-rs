//! pad-probe: prints what a gamepad really sends, as the game would see it.
//!
//! Console only (no Bevy window). It sets gilrs up the way `bevy_gilrs` 0.20.1
//! does (default filters off, state updates off, `axis_dpad_to_button` filter)
//! and prints every event it would turn into a Bevy gamepad event. The same
//! lines go to `pad-probe.txt` beside the exe.

use gilrs::ev::filter::axis_dpad_to_button;
use gilrs::{Axis, Button, Event, EventType, Filter, Gamepad, GamepadId, GilrsBuilder};
use std::fs::File;
use std::io::Write;
use std::time::Duration;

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

struct Out {
    file: Option<File>,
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

fn main() {
    let path = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("pad-probe.txt")))
        .unwrap_or_else(|| "pad-probe.txt".into());
    let file = File::create(&path).ok();
    let mut out = Out { file };
    out.line("Press every button and move every stick; close the window to stop.");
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

    let pads: Vec<String> = gilrs
        .gamepads()
        .map(|(id, pad)| describe(id, pad))
        .collect();
    if pads.is_empty() {
        out.line("no gamepad connected yet");
    }
    for pad in pads {
        out.line(&pad);
    }

    loop {
        while let Some(Event { id, event, .. }) = gilrs
            .next_event()
            .filter_ev(&axis_dpad_to_button, &mut gilrs)
        {
            gilrs.update(&Event::new(id, event));
            match event {
                EventType::Connected => {
                    out.line(&format!("connected: {}", describe(id, gilrs.gamepad(id))));
                }
                EventType::Disconnected => out.line(&format!("pad {id}: disconnected")),
                EventType::ButtonChanged(button, value, code) => {
                    let raw = code.into_u32();
                    out.line(&format!(
                        "pad {id}: Button {button:?} code={code} (raw {raw}) value={value:.3} -> {}",
                        bevy_button_name(button, raw)
                    ));
                }
                EventType::AxisChanged(axis, value, code) => {
                    let raw = code.into_u32();
                    let bevy = bevy_axis_name(axis, raw)
                        .unwrap_or_else(|| "(dropped by bevy_gilrs)".into());
                    out.line(&format!(
                        "pad {id}: Axis {axis:?} code={code} (raw {raw}) value={value:.3} -> {bevy}"
                    ));
                }
                _ => {}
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
}
