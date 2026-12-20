//! `pad-probe --wgi`: the raw Windows.Gaming.Input view, below gilrs.
//!
//! Lists every `RawGameController` (and the XInput-style `Gamepad` count), then
//! polls `GetCurrentReading` at about 120 Hz and prints every change of the
//! buttons or switches. Axes are silent unless they cross +-0.5. Windows only.
//!
//! When `Gamepad::FromGameController` works for a controller, gilrs reads that
//! `Gamepad` view instead of the raw one, so each line also shows the `Gamepad`
//! view's D-pad, Menu (Start) and View (Select) bits.

// The pure helpers are only called from the Windows loop; their tests run everywhere.
#![cfg_attr(not(windows), allow(dead_code))]

/// One poll of a controller, reduced to what is printed.
#[derive(Clone, PartialEq, Debug, Default)]
struct Snapshot {
    buttons: Vec<bool>,
    /// Switch positions by name ("Center", "UpRight", ...).
    switches: Vec<String>,
    /// Per axis: -1 below -0.5, 0 inside, 1 above +0.5 (axis rescaled to -1..1).
    axis_regions: Vec<i8>,
    /// D-pad, Menu and View bits of the controller's `Gamepad` view
    /// (`gamepad_view_name`), or `None` when Windows gives it no `Gamepad` view.
    gamepad_view: Option<String>,
}

/// `GamepadButtons` D-pad bits by name: "Up", "Down+Left", ... or "none".
fn dpad_name(buttons: u32) -> String {
    const BITS: [(u32, &str); 4] = [(64, "Up"), (128, "Down"), (256, "Left"), (512, "Right")];
    let held: Vec<&str> = BITS
        .iter()
        .filter(|(bit, _)| buttons & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    if held.is_empty() {
        "none".into()
    } else {
        held.join("+")
    }
}

/// `GamepadButtons` D-pad, Menu and View bits: "Down+Left, Menu 1, View 0".
/// gilrs-core turns Menu into Start and View into Select.
fn gamepad_view_name(buttons: u32) -> String {
    const MENU: u32 = 1;
    const VIEW: u32 = 2;
    format!(
        "{}, Menu {}, View {}",
        dpad_name(buttons),
        u8::from(buttons & MENU != 0),
        u8::from(buttons & VIEW != 0)
    )
}

/// Region of a raw WGI axis value (0..1, 0.5 is centred).
fn axis_region(raw: f64) -> i8 {
    let v = raw * 2.0 - 1.0;
    if v <= -0.5 {
        -1
    } else if v >= 0.5 {
        1
    } else {
        0
    }
}

/// The line to print when `new` differs from `old`; `None` when nothing printable changed.
fn change_line(old: &Snapshot, new: &Snapshot) -> Option<String> {
    if old == new {
        return None;
    }
    let pressed: Vec<usize> = new
        .buttons
        .iter()
        .enumerate()
        .filter(|(_, down)| **down)
        .map(|(i, _)| i)
        .collect();
    let mut line = format!("buttons pressed {pressed:?}, switches [");
    for (i, name) in new.switches.iter().enumerate() {
        if i > 0 {
            line.push_str(", ");
        }
        line.push_str(&format!("{i}={name}"));
    }
    line.push(']');
    let moved: Vec<String> = new
        .axis_regions
        .iter()
        .enumerate()
        .filter(|(i, r)| old.axis_regions.get(*i) != Some(r))
        .map(|(i, r)| format!("axis {i}={r:+}"))
        .collect();
    if !moved.is_empty() {
        line.push_str(&format!(", axes crossed +-0.5: {}", moved.join(" ")));
    }
    if let Some(view) = &new.gamepad_view {
        line.push_str(&format!(", Gamepad view D-pad {view}"));
    }
    Some(line)
}

#[cfg(windows)]
pub fn run() {
    imp::run()
}

#[cfg(not(windows))]
pub fn run() {
    println!("--wgi is not available on this OS (Windows only).");
}

#[cfg(windows)]
mod imp {
    use super::{Snapshot, axis_region, change_line, gamepad_view_name};
    use crate::Out;
    use std::collections::HashMap;
    use std::fs::File;
    use std::time::{Duration, Instant};
    use windows::Gaming::Input::{
        GameControllerSwitchKind, GameControllerSwitchPosition, Gamepad, RawGameController,
    };

    fn switch_name(p: GameControllerSwitchPosition) -> String {
        let name = match p {
            GameControllerSwitchPosition::Center => "Center",
            GameControllerSwitchPosition::Up => "Up",
            GameControllerSwitchPosition::UpRight => "UpRight",
            GameControllerSwitchPosition::Right => "Right",
            GameControllerSwitchPosition::DownRight => "DownRight",
            GameControllerSwitchPosition::Down => "Down",
            GameControllerSwitchPosition::DownLeft => "DownLeft",
            GameControllerSwitchPosition::Left => "Left",
            GameControllerSwitchPosition::UpLeft => "UpLeft",
            other => return format!("Unknown({})", other.0),
        };
        name.to_string()
    }

    fn kind_name(k: GameControllerSwitchKind) -> String {
        match k {
            GameControllerSwitchKind::TwoWay => "TwoWay".into(),
            GameControllerSwitchKind::FourWay => "FourWay".into(),
            GameControllerSwitchKind::EightWay => "EightWay".into(),
            other => format!("Unknown({})", other.0),
        }
    }

    struct Pad {
        controller: RawGameController,
        /// The `Gamepad` view gilrs reads, when Windows gives one.
        gamepad: Option<Gamepad>,
        name: String,
        last: Snapshot,
        buttons: Vec<bool>,
        switches: Vec<GameControllerSwitchPosition>,
        axes: Vec<f64>,
    }

    fn controllers() -> Vec<RawGameController> {
        let mut found = Vec::new();
        // Index by hand: gilrs-core notes that `into_iter()` on this vector can crash.
        if let Ok(list) = RawGameController::RawGameControllers() {
            for i in 0..list.Size().unwrap_or(0) {
                if let Ok(c) = list.GetAt(i) {
                    found.push(c);
                }
            }
        }
        found
    }

    fn id_of(c: &RawGameController) -> String {
        c.NonRoamableId().map(|s| s.to_string()).unwrap_or_default()
    }

    fn describe(out: &mut Out, c: &RawGameController) -> Pad {
        let name = c.DisplayName().map(|s| s.to_string()).unwrap_or_default();
        let buttons = c.ButtonCount().unwrap_or(0);
        let axes = c.AxisCount().unwrap_or(0);
        let switches = c.SwitchCount().unwrap_or(0);
        out.line(&format!(
            "RawGameController {name:?}: vendor={:04x} product={:04x} non_roamable_id={:?} \
             ButtonCount={buttons} AxisCount={axes} SwitchCount={switches}",
            c.HardwareVendorId().unwrap_or(0),
            c.HardwareProductId().unwrap_or(0),
            id_of(c),
        ));
        let gamepad = Gamepad::FromGameController(c).ok();
        out.line(&format!(
            "  Gamepad::FromGameController: {}",
            if gamepad.is_some() {
                "works (gilrs reads this Gamepad view, not the raw one)"
            } else {
                "fails (gilrs reads the raw view)"
            }
        ));
        for i in 0..switches {
            let kind = c
                .GetSwitchKind(i)
                .map(kind_name)
                .unwrap_or_else(|e| format!("error {e}"));
            out.line(&format!("  switch {i}: kind {kind}"));
        }
        for i in 0..buttons {
            let label = c
                .GetButtonLabel(i)
                .map(|l| format!("{l:?}"))
                .unwrap_or_else(|e| format!("error {e}"));
            out.line(&format!("  button {i}: label {label}"));
        }
        Pad {
            controller: c.clone(),
            gamepad,
            name,
            last: Snapshot::default(),
            buttons: vec![false; buttons.max(0) as usize],
            switches: vec![GameControllerSwitchPosition::default(); switches.max(0) as usize],
            axes: vec![0.0; axes.max(0) as usize],
        }
    }

    impl Pad {
        fn poll(&mut self) -> Option<Snapshot> {
            self.controller
                .GetCurrentReading(&mut self.buttons, &mut self.switches, &mut self.axes)
                .ok()?;
            Some(Snapshot {
                buttons: self.buttons.clone(),
                switches: self.switches.iter().map(|s| switch_name(*s)).collect(),
                axis_regions: self.axes.iter().map(|a| axis_region(*a)).collect(),
                gamepad_view: self
                    .gamepad
                    .as_ref()
                    .map(|g| g.GetCurrentReading().map_or(0, |r| r.Buttons.0))
                    .map(gamepad_view_name),
            })
        }
    }

    pub fn run() {
        let path = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("pad-probe-wgi.txt")))
            .unwrap_or_else(|| "pad-probe-wgi.txt".into());
        let mut out = Out {
            file: File::create(&path).ok(),
        };
        out.line("WGI raw mode: press + and \u{2212}, then hold each D-pad diagonal for a second, then Home and Capture. Close the window to stop.");
        if out.file.is_none() {
            println!("(could not write {}; printing only)", path.display());
        }
        let gamepads = Gamepad::Gamepads().and_then(|g| g.Size()).unwrap_or(0);
        out.line(&format!(
            "Gamepad::Gamepads() (XInput-style API) count at start: {gamepads} (Windows may fill this list late)"
        ));

        let mut pads: HashMap<String, Pad> = HashMap::new();
        let start = Instant::now();
        let mut last_scan: Option<Instant> = None;
        loop {
            if last_scan.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                last_scan = Some(Instant::now());
                let found = controllers();
                let ids: Vec<String> = found.iter().map(id_of).collect();
                pads.retain(|id, pad| {
                    let keep = ids.contains(id);
                    if !keep {
                        println!("(controller {:?} gone)", pad.name);
                    }
                    keep
                });
                for c in &found {
                    let id = id_of(c);
                    pads.entry(id).or_insert_with(|| describe(&mut out, c));
                }
            }
            for pad in pads.values_mut() {
                if let Some(now) = pad.poll() {
                    if let Some(line) = change_line(&pad.last, &now) {
                        let t = start.elapsed().as_secs_f64();
                        out.line(&format!("[{t:8.3}] {}: {line}", pad.name));
                    }
                    pad.last = now;
                }
            }
            std::thread::sleep(Duration::from_micros(8333));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(buttons: &[bool], switches: &[&str], axes: &[i8]) -> Snapshot {
        Snapshot {
            buttons: buttons.to_vec(),
            switches: switches.iter().map(|s| s.to_string()).collect(),
            axis_regions: axes.to_vec(),
            gamepad_view: None,
        }
    }

    #[test]
    fn the_gamepad_view_dpad_shows_by_name() {
        assert_eq!(dpad_name(0), "none");
        assert_eq!(dpad_name(4 | 128), "Down");
        assert_eq!(dpad_name(128 | 256), "Down+Left");
        let a = snap(&[], &["Center"], &[]);
        let mut b = snap(&[], &["DownLeft"], &[]);
        b.gamepad_view = Some(gamepad_view_name(0));
        let line = change_line(&a, &b).unwrap();
        assert!(
            line.contains("0=DownLeft], Gamepad view D-pad none, Menu 0, View 0"),
            "{line}"
        );
    }

    #[test]
    fn no_change_prints_nothing() {
        let a = snap(&[false, true], &["Center"], &[0]);
        assert_eq!(change_line(&a, &a.clone()), None);
    }

    #[test]
    fn a_button_press_lists_the_pressed_indices() {
        let a = snap(&[false, false, false], &["Center"], &[0]);
        let b = snap(&[false, true, true], &["Center"], &[0]);
        let line = change_line(&a, &b).unwrap();
        assert!(line.contains("buttons pressed [1, 2]"), "{line}");
        assert!(line.contains("0=Center"), "{line}");
    }

    #[test]
    fn a_diagonal_shows_by_name() {
        let a = snap(&[], &["Center"], &[]);
        let b = snap(&[], &["DownLeft"], &[]);
        assert!(change_line(&a, &b).unwrap().contains("0=DownLeft"));
    }

    #[test]
    fn axes_print_only_when_crossing_half() {
        assert_eq!(axis_region(0.5), 0);
        assert_eq!(axis_region(0.74), 0);
        assert_eq!(axis_region(0.76), 1);
        assert_eq!(axis_region(0.24), -1);
        let a = snap(&[], &[], &[0]);
        let b = snap(&[], &[], &[1]);
        assert!(change_line(&a, &b).unwrap().contains("axis 0=+1"));
    }

    #[test]
    fn the_gamepad_view_menu_and_view_bits_show_next_to_the_raw_buttons() {
        // GamepadButtons: Menu = 1, View = 2, DPadDown = 128.
        let a = snap(&[false; 14], &["Center"], &[]);
        let mut home = a.clone();
        home.buttons[12] = true;
        home.gamepad_view = Some(gamepad_view_name(1));
        let line = change_line(&a, &home).unwrap();
        assert!(
            line.contains("buttons pressed [12]") && line.ends_with("D-pad none, Menu 1, View 0"),
            "{line}"
        );
        let mut capture = a.clone();
        capture.buttons[13] = true;
        capture.gamepad_view = Some(gamepad_view_name(2 | 128));
        let line = change_line(&a, &capture).unwrap();
        assert!(line.ends_with("D-pad Down, Menu 0, View 1"), "{line}");
    }
}
