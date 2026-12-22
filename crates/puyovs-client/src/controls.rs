//! The 7 Buttons a player presses, read straight from `bevy_input` and
//! `bevy_gilrs` through a small Binding table (no input-mapping crate).
//!
//! The keyboard and every connected gamepad are read every frame into
//! [`ButtonSampler`]; the game takes one sample per Tick
//! ([`ButtonSampler::sample`]), which holds what is held now plus anything
//! pressed since the last sample, so a tap between two Ticks still counts,
//! even one that goes down and up within a single frame.
//! Losing the window's focus, or a pad disconnecting, releases every
//! Button: whatever was held then counts again only once it is let go and
//! pressed anew. So does a change of Bindings ([`crate::rebind`]).

use bevy::input::InputSystems;
use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent};
use bevy::prelude::*;
use bevy::reflect::enums::{DynamicEnum, DynamicVariant, Enum};
use bevy::window::WindowFocused;
use puyovs_core::game::Buttons;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One of the 7 Buttons of Legacy's controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameButton {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    Start,
}

impl GameButton {
    pub const ALL: [GameButton; 7] = [
        GameButton::Up,
        GameButton::Down,
        GameButton::Left,
        GameButton::Right,
        GameButton::A,
        GameButton::B,
        GameButton::Start,
    ];

    /// The core's bit for this Button.
    pub fn bit(self) -> Buttons {
        match self {
            GameButton::Up => Buttons::UP,
            GameButton::Down => Buttons::DOWN,
            GameButton::Left => Buttons::LEFT,
            GameButton::Right => Buttons::RIGHT,
            GameButton::A => Buttons::A,
            GameButton::B => Buttons::B,
            GameButton::Start => Buttons::START,
        }
    }
}

/// The left stick drives the directions past this deflection, whatever the
/// gamepad Bindings say.
pub const STICK_THRESHOLD: f32 = 0.5;

/// A gamepad Binding: a button, or one direction of an axis past
/// [`STICK_THRESHOLD`]. Stored without device identity, so any pad uses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadBinding {
    Button(GamepadButton),
    Axis { axis: GamepadAxis, positive: bool },
}

/// Each Button's keyboard and gamepad Binding (`None`: unbound).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Bindings {
    pub keyboard: PerButton<KeyName>,
    pub gamepad: PerButton<PadName>,
}

impl Default for Bindings {
    /// Legacy's keyboard defaults: arrows, X = A, Z = B, Enter = Start.
    /// Legacy has no pad defaults, so the pad uses the Xbox-style layout:
    /// the D-pad, South = A, East = B and Start = Start.
    fn default() -> Self {
        let k = |code| Some(KeyName(code));
        let p = |button| Some(PadName(PadBinding::Button(button)));
        Self {
            keyboard: PerButton {
                up: k(KeyCode::ArrowUp),
                down: k(KeyCode::ArrowDown),
                left: k(KeyCode::ArrowLeft),
                right: k(KeyCode::ArrowRight),
                a: k(KeyCode::KeyX),
                b: k(KeyCode::KeyZ),
                start: k(KeyCode::Enter),
            },
            gamepad: PerButton {
                up: p(GamepadButton::DPadUp),
                down: p(GamepadButton::DPadDown),
                left: p(GamepadButton::DPadLeft),
                right: p(GamepadButton::DPadRight),
                a: p(GamepadButton::South),
                b: p(GamepadButton::East),
                start: p(GamepadButton::Start),
            },
        }
    }
}

impl Bindings {
    /// Binds `key` to `button`. A key bound to another Button moves: that
    /// Button is left unbound and returned.
    pub fn bind_key(&mut self, button: GameButton, key: KeyCode) -> Option<GameButton> {
        self.keyboard.bind(button, KeyName(key))
    }

    /// Like [`Bindings::bind_key`], for the gamepad.
    pub fn bind_pad(&mut self, button: GameButton, input: PadBinding) -> Option<GameButton> {
        self.gamepad.bind(button, PadName(input))
    }
}

/// Keys no Button can have: Esc (pause, cancel), F1-F12, the OS key, and
/// keys the platform can't name, which could not be saved.
pub fn is_reserved_key(key: KeyCode) -> bool {
    use KeyCode::*;
    matches!(
        key,
        Escape | F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12
    ) || matches!(key, SuperLeft | SuperRight | Meta | Hyper | Unidentified(_))
}

/// A and B exchanged when "Swap confirm and cancel" is on, for the
/// in-arena menus (Legacy `swapABConfirm`): they read A as confirm and B
/// as cancel.
pub fn menu_buttons(buttons: Buttons, swap: bool) -> Buttons {
    if !swap || buttons.contains(Buttons::A) == buttons.contains(Buttons::B) {
        return buttons;
    }
    if buttons.contains(Buttons::A) {
        buttons.without(Buttons::A) | Buttons::B
    } else {
        buttons.without(Buttons::B) | Buttons::A
    }
}

/// One optional value per Button, saved by Button name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerButton<T> {
    pub up: Option<T>,
    pub down: Option<T>,
    pub left: Option<T>,
    pub right: Option<T>,
    pub a: Option<T>,
    pub b: Option<T>,
    pub start: Option<T>,
}

impl<T> PerButton<T> {
    pub fn get(&self, button: GameButton) -> Option<&T> {
        match button {
            GameButton::Up => self.up.as_ref(),
            GameButton::Down => self.down.as_ref(),
            GameButton::Left => self.left.as_ref(),
            GameButton::Right => self.right.as_ref(),
            GameButton::A => self.a.as_ref(),
            GameButton::B => self.b.as_ref(),
            GameButton::Start => self.start.as_ref(),
        }
    }

    pub fn get_mut(&mut self, button: GameButton) -> &mut Option<T> {
        match button {
            GameButton::Up => &mut self.up,
            GameButton::Down => &mut self.down,
            GameButton::Left => &mut self.left,
            GameButton::Right => &mut self.right,
            GameButton::A => &mut self.a,
            GameButton::B => &mut self.b,
            GameButton::Start => &mut self.start,
        }
    }
}

impl<T: PartialEq> PerButton<T> {
    /// Gives `button` `value`, taking it from whichever Button had it.
    fn bind(&mut self, button: GameButton, value: T) -> Option<GameButton> {
        let from = GameButton::ALL
            .into_iter()
            .find(|b| *b != button && self.get(*b) == Some(&value));
        if let Some(from) = from {
            *self.get_mut(from) = None;
        }
        *self.get_mut(button) = Some(value);
        from
    }
}

/// A key, saved by its `KeyCode` name (the physical key, so a layout
/// change keeps the Binding).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyName(pub KeyCode);

/// A gamepad Binding, saved as a `GamepadButton` name, or a `GamepadAxis`
/// name after `+` or `-`. A button or axis the driver gives no name is
/// `Other:` and its code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadName(pub PadBinding);

/// The unit variant of `T` named `name`, through reflection, so Bevy's
/// input enums need no `serialize` feature.
fn unit_variant<T: FromReflect>(name: &str) -> Option<T> {
    T::from_reflect(&DynamicEnum::new(name, DynamicVariant::Unit))
}

/// The name of a gamepad button or axis, its code included for `Other`.
fn pad_part_name<T: Enum>(part: &T, code: Option<u32>) -> String {
    match code {
        Some(code) => format!("{OTHER}{code}"),
        None => part.variant_name().to_owned(),
    }
}

const OTHER: &str = "Other:";

fn pad_button(name: &str) -> Option<GamepadButton> {
    match name.strip_prefix(OTHER) {
        Some(code) => code.parse().ok().map(GamepadButton::Other),
        None => unit_variant(name),
    }
}

fn pad_axis(name: &str) -> Option<GamepadAxis> {
    match name.strip_prefix(OTHER) {
        Some(code) => code.parse().ok().map(GamepadAxis::Other),
        None => unit_variant(name),
    }
}

impl Serialize for KeyName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0.variant_name())
    }
}

impl<'de> Deserialize<'de> for KeyName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        unit_variant(&name)
            .map(KeyName)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown key {name}")))
    }
}

impl Serialize for PadName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            PadBinding::Button(b) => {
                let code = match b {
                    GamepadButton::Other(code) => Some(code),
                    _ => None,
                };
                s.serialize_str(&pad_part_name(&b, code))
            }
            PadBinding::Axis { axis, positive } => {
                let sign = if positive { '+' } else { '-' };
                let code = match axis {
                    GamepadAxis::Other(code) => Some(code),
                    _ => None,
                };
                s.serialize_str(&format!("{sign}{}", pad_part_name(&axis, code)))
            }
        }
    }
}

impl<'de> Deserialize<'de> for PadName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        let axis =
            |rest: &str, positive| pad_axis(rest).map(|axis| PadBinding::Axis { axis, positive });
        let binding = match name.split_at_checked(1) {
            Some(("+", rest)) => axis(rest, true),
            Some(("-", rest)) => axis(rest, false),
            _ => pad_button(&name).map(PadBinding::Button),
        };
        binding
            .map(PadName)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown gamepad input {name}")))
    }
}

/// One frame of a device under the Bindings: what it holds now, and what
/// went down this frame (held now or already let go).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Frame {
    held: Buttons,
    pressed: Buttons,
}

impl std::ops::BitOr for Frame {
    type Output = Frame;
    fn bitor(self, other: Frame) -> Frame {
        Frame {
            held: self.held | other.held,
            pressed: self.pressed | other.pressed,
        }
    }
}

/// One gamepad's frame under `bindings`, the left stick included.
fn pad_buttons(pad: &Gamepad, bindings: &Bindings) -> Frame {
    let mut held = Buttons::NONE;
    let mut pressed = Buttons::NONE;
    for button in GameButton::ALL {
        let on = match bindings.gamepad.get(button).map(|p| p.0) {
            Some(PadBinding::Button(b)) => {
                if pad.just_pressed(b) {
                    pressed = pressed | button.bit();
                }
                pad.pressed(b)
            }
            Some(PadBinding::Axis { axis, positive }) => {
                let v = pad.get(axis).unwrap_or(0.0);
                if positive {
                    v >= STICK_THRESHOLD
                } else {
                    v <= -STICK_THRESHOLD
                }
            }
            None => false,
        };
        if on {
            held = held | button.bit();
        }
    }
    let stick = pad.left_stick();
    for (on, button) in [
        (stick.y >= STICK_THRESHOLD, GameButton::Up),
        (stick.y <= -STICK_THRESHOLD, GameButton::Down),
        (stick.x <= -STICK_THRESHOLD, GameButton::Left),
        (stick.x >= STICK_THRESHOLD, GameButton::Right),
    ] {
        if on {
            held = held | button.bit();
        }
    }
    Frame { held, pressed }
}

/// The keyboard's frame under `bindings`.
fn key_buttons(keys: &ButtonInput<KeyCode>, bindings: &Bindings) -> Frame {
    let mut frame = Frame::default();
    for button in GameButton::ALL {
        let Some(key) = bindings.keyboard.get(button) else {
            continue;
        };
        if keys.pressed(key.0) {
            frame.held = frame.held | button.bit();
        }
        if keys.just_pressed(key.0) {
            frame.pressed = frame.pressed | button.bit();
        }
    }
    frame
}

/// The Buttons as the game samples them, once per Tick.
#[derive(Resource, Debug, Default, Clone)]
pub struct ButtonSampler {
    /// Held on the last frame read.
    held: Buttons,
    /// Pressed since the last sample, even if already let go.
    pressed: Buttons,
    /// Released by a focus loss or a disconnect while still held: these
    /// count again only once the input reads as let go.
    released: Buttons,
}

impl ButtonSampler {
    /// The Buttons for one Tick: held now, or pressed since the last
    /// sample.
    pub fn sample(&mut self) -> Buttons {
        let out = self.held | self.pressed;
        self.pressed = Buttons::NONE;
        out
    }

    /// Lets go of everything (focus lost, pad gone, game paused).
    pub fn release_all(&mut self) {
        self.released = self.released | self.held;
        self.held = Buttons::NONE;
        self.pressed = Buttons::NONE;
    }

    /// Starts over under new Bindings: what they read as held counts again
    /// only once let go (the key just bound is still down).
    fn rebound(&mut self, raw: Frame) {
        self.held = Buttons::NONE;
        self.pressed = Buttons::NONE;
        self.released = raw.held | raw.pressed;
    }

    /// Takes in the devices' frame. A press that is already let go counts
    /// for the next sample only, never as held.
    fn read(&mut self, raw: Frame) {
        // A Button released by force stays released until the device lets go.
        self.released = self.released.without(self.released.without(raw.held));
        let held = raw.held.without(self.released);
        let newly = held.without(self.held);
        let tapped = raw.pressed.without(raw.held);
        self.pressed = self.pressed | newly | tapped;
        self.held = held;
    }
}

/// Reads the keyboard and every gamepad into the [`ButtonSampler`].
pub fn read_buttons(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    settings: Res<crate::settings::Settings>,
    mut focus: MessageReader<WindowFocused>,
    mut connections: MessageReader<GamepadConnectionEvent>,
    mut sampler: ResMut<ButtonSampler>,
    mut last: Local<Option<Bindings>>,
) {
    let lost_focus = focus.read().filter(|f| !f.focused).count() > 0;
    let disconnected = connections
        .read()
        .filter(|c| matches!(c.connection, GamepadConnection::Disconnected))
        .count()
        > 0;
    if lost_focus || disconnected {
        sampler.release_all();
    }
    let bindings = &settings.controls;
    let mut raw = key_buttons(&keys, bindings);
    for pad in &pads {
        raw = raw | pad_buttons(pad, bindings);
    }
    if last.as_ref() != Some(bindings) && last.replace(bindings.clone()).is_some() {
        sampler.rebound(raw);
    }
    sampler.read(raw);
}

/// The system set that fills [`ButtonSampler`] each frame, after Bevy's
/// input and before the fixed Ticks.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadButtons;

pub(crate) struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ButtonSampler>().add_systems(
            PreUpdate,
            read_buttons.in_set(ReadButtons).after(InputSystems),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pad_a_is_south_and_b_is_east() {
        let bindings = Bindings::default();
        assert_eq!(
            bindings.gamepad.a,
            Some(PadName(PadBinding::Button(GamepadButton::South)))
        );
        assert_eq!(
            bindings.gamepad.b,
            Some(PadName(PadBinding::Button(GamepadButton::East)))
        );
    }

    #[test]
    fn bindings_round_trip_through_json_by_name() {
        let mut bindings = Bindings::default();
        bindings.gamepad.a = Some(PadName(PadBinding::Axis {
            axis: GamepadAxis::RightZ,
            positive: true,
        }));
        bindings.keyboard.b = None;
        let json = serde_json::to_value(&bindings).unwrap();
        assert_eq!(json["keyboard"]["up"], "ArrowUp");
        assert_eq!(json["keyboard"]["b"], serde_json::Value::Null);
        assert_eq!(json["gamepad"]["start"], "Start");
        assert_eq!(json["gamepad"]["a"], "+RightZ");
        let back: Bindings = serde_json::from_value(json).unwrap();
        assert_eq!(back, bindings);
    }
}
