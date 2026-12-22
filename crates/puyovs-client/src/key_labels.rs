//! What each key is called on the player's keyboard layout.
//!
//! Bindings are stored by `KeyCode`, a place on the keyboard. Letters, digits
//! and punctuation are shown as the current layout prints them: Windows is
//! asked directly; elsewhere the label is learnt from the key's presses, and
//! shows the US one until then. Other keys have fixed names.

use crate::i18n::Strings;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::reflect::enums::Enum;
use fluent_bundle::FluentArgs;

/// The keys whose label depends on the layout, with their US labels and
/// Windows scan codes.
const WRITING_KEYS: [(KeyCode, &str, u32); 50] = [
    (KeyCode::Backquote, "`", 0x29),
    (KeyCode::Digit1, "1", 0x02),
    (KeyCode::Digit2, "2", 0x03),
    (KeyCode::Digit3, "3", 0x04),
    (KeyCode::Digit4, "4", 0x05),
    (KeyCode::Digit5, "5", 0x06),
    (KeyCode::Digit6, "6", 0x07),
    (KeyCode::Digit7, "7", 0x08),
    (KeyCode::Digit8, "8", 0x09),
    (KeyCode::Digit9, "9", 0x0a),
    (KeyCode::Digit0, "0", 0x0b),
    (KeyCode::Minus, "-", 0x0c),
    (KeyCode::Equal, "=", 0x0d),
    (KeyCode::KeyQ, "Q", 0x10),
    (KeyCode::KeyW, "W", 0x11),
    (KeyCode::KeyE, "E", 0x12),
    (KeyCode::KeyR, "R", 0x13),
    (KeyCode::KeyT, "T", 0x14),
    (KeyCode::KeyY, "Y", 0x15),
    (KeyCode::KeyU, "U", 0x16),
    (KeyCode::KeyI, "I", 0x17),
    (KeyCode::KeyO, "O", 0x18),
    (KeyCode::KeyP, "P", 0x19),
    (KeyCode::BracketLeft, "[", 0x1a),
    (KeyCode::BracketRight, "]", 0x1b),
    (KeyCode::KeyA, "A", 0x1e),
    (KeyCode::KeyS, "S", 0x1f),
    (KeyCode::KeyD, "D", 0x20),
    (KeyCode::KeyF, "F", 0x21),
    (KeyCode::KeyG, "G", 0x22),
    (KeyCode::KeyH, "H", 0x23),
    (KeyCode::KeyJ, "J", 0x24),
    (KeyCode::KeyK, "K", 0x25),
    (KeyCode::KeyL, "L", 0x26),
    (KeyCode::Semicolon, ";", 0x27),
    (KeyCode::Quote, "'", 0x28),
    (KeyCode::Backslash, "\\", 0x2b),
    (KeyCode::KeyZ, "Z", 0x2c),
    (KeyCode::KeyX, "X", 0x2d),
    (KeyCode::KeyC, "C", 0x2e),
    (KeyCode::KeyV, "V", 0x2f),
    (KeyCode::KeyB, "B", 0x30),
    (KeyCode::KeyN, "N", 0x31),
    (KeyCode::KeyM, "M", 0x32),
    (KeyCode::Comma, ",", 0x33),
    (KeyCode::Period, ".", 0x34),
    (KeyCode::Slash, "/", 0x35),
    (KeyCode::IntlBackslash, "\\", 0x56),
    (KeyCode::IntlRo, "\\", 0x73),
    (KeyCode::IntlYen, "¥", 0x7d),
];

/// The layout's labels for the writing keys, as far as they are known.
#[derive(Resource, Debug, Default)]
pub struct KeyLabels {
    /// As the operating system reports the current layout.
    system: HashMap<KeyCode, String>,
    /// As the keys pressed so far typed.
    typed: HashMap<KeyCode, String>,
}

/// A layout's character as a key cap shows it.
fn cap(c: char) -> String {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => u.to_string(),
        _ => c.to_string(),
    }
}

impl KeyLabels {
    /// What `key` is called.
    pub fn label(&self, key: KeyCode, strings: &Strings) -> String {
        if let Some((_, us, _)) = WRITING_KEYS.iter().find(|(k, ..)| *k == key) {
            return self
                .system
                .get(&key)
                .or_else(|| self.typed.get(&key))
                .map_or_else(|| (*us).to_owned(), Clone::clone);
        }
        named(key, strings)
    }
}

/// The name of a key that is the same on every layout.
fn named(key: KeyCode, strings: &Strings) -> String {
    use KeyCode::*;
    let numpad = |cap: &str| {
        let mut args = FluentArgs::new();
        args.set("key", cap.to_owned());
        strings.format("key-numpad", Some(&args))
    };
    let id = match key {
        ArrowUp => return "↑".into(),
        ArrowDown => return "↓".into(),
        ArrowLeft => return "←".into(),
        ArrowRight => return "→".into(),
        Enter => "key-enter",
        Space => "key-space",
        Tab => "key-tab",
        Backspace => "key-backspace",
        CapsLock => "key-caps-lock",
        ShiftLeft => "key-shift-left",
        ShiftRight => "key-shift-right",
        ControlLeft => "key-control-left",
        ControlRight => "key-control-right",
        AltLeft => "key-alt-left",
        AltRight => "key-alt-right",
        Insert => "key-insert",
        Delete => "key-delete",
        Home => "key-home",
        End => "key-end",
        PageUp => "key-page-up",
        PageDown => "key-page-down",
        ContextMenu => "key-menu",
        NumpadEnter => return numpad(&strings.get("key-enter")),
        NumpadAdd => return numpad("+"),
        NumpadSubtract => return numpad("-"),
        NumpadMultiply => return numpad("*"),
        NumpadDivide => return numpad("/"),
        NumpadDecimal => return numpad("."),
        _ => {
            let name = key.variant_name();
            return match name.strip_prefix("Numpad") {
                Some(rest) => numpad(rest),
                None => name.to_owned(),
            };
        }
    };
    strings.get(id)
}

/// Learns a writing key's label from a press with no modifier, which would
/// change what it types.
fn learn(
    mut presses: MessageReader<KeyboardInput>,
    held: Res<ButtonInput<KeyCode>>,
    mut labels: ResMut<KeyLabels>,
) {
    use KeyCode::*;
    for press in presses.read() {
        let modified = held.any_pressed([
            ShiftLeft,
            ShiftRight,
            ControlLeft,
            ControlRight,
            AltLeft,
            AltRight,
        ]);
        if press.state != ButtonState::Pressed
            || modified
            || !WRITING_KEYS.iter().any(|(k, ..)| *k == press.key_code)
        {
            continue;
        }
        let Key::Character(typed) = &press.logical_key else {
            continue;
        };
        let mut chars = typed.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && !c.is_control()
            && !c.is_whitespace()
            && labels.typed.get(&press.key_code) != Some(&cap(c))
        {
            labels.typed.insert(press.key_code, cap(c));
        }
    }
}

/// Asks Windows what the current layout prints on each writing key.
#[cfg(windows)]
mod system {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
        fn GetKeyboardLayout(thread: u32) -> *mut c_void;
        fn MapVirtualKeyExW(code: u32, map: u32, layout: *mut c_void) -> u32;
    }

    const VSC_TO_VK_EX: u32 = 3;
    const VK_TO_CHAR: u32 = 2;

    pub fn label(scan_code: u32) -> Option<char> {
        // SAFETY: these take plain values and handles the system gave; a
        // null window gives this thread's layout.
        let code = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            let layout = GetKeyboardLayout(thread);
            let key = MapVirtualKeyExW(scan_code, VSC_TO_VK_EX, layout);
            if key == 0 {
                return None;
            }
            // The top bit marks a dead key.
            MapVirtualKeyExW(key, VK_TO_CHAR, layout) & 0x7fff_ffff
        };
        char::from_u32(code).filter(|c| !c.is_control() && !c.is_whitespace())
    }
}

#[cfg(not(windows))]
mod system {
    pub fn label(_scan_code: u32) -> Option<char> {
        None
    }
}

/// Rereads the layout when the keyboard is used or the window comes back,
/// which is when the player may have switched it.
fn read_layout(
    mut presses: MessageReader<KeyboardInput>,
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut labels: ResMut<KeyLabels>,
    mut read: Local<bool>,
) {
    let used = presses.read().count() + focus.read().count() > 0;
    if *read && !used {
        return;
    }
    *read = true;
    let now: HashMap<KeyCode, String> = WRITING_KEYS
        .iter()
        .filter_map(|(key, _, scan)| Some((*key, cap(system::label(*scan)?))))
        .collect();
    if labels.system != now {
        labels.system = now;
    }
}

pub(crate) struct KeyLabelsPlugin;

impl Plugin for KeyLabelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<KeyLabels>().add_systems(Update, learn);
    }
}

/// Reads the layout from the operating system: part of the platform, which
/// [`crate::build_app`] adds and headless tests leave out.
pub(crate) struct SystemLayoutPlugin;

impl Plugin for SystemLayoutPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, read_layout);
    }
}
