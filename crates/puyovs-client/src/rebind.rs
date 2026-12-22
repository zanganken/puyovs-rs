//! Press-to-bind: waits for the next key or gamepad input and gives it to a
//! Button. Esc, a pad's Select, five seconds without input or the window
//! losing focus cancel.
//!
//! The screen is [`crate::ui::controls`].

use crate::controls::{GameButton, PadBinding, ReadButtons, STICK_THRESHOLD, is_reserved_key};
use crate::settings::Settings;
use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::gamepad::GamepadInput;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::{InputFocus, InputFocusSystems};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::WindowFocused;
use std::time::Duration;

/// Waiting this long without input cancels.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// The two Binding columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Gamepad,
}

/// An input given to a Button.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Key(KeyCode),
    Pad(PadBinding),
}

/// The last rebind took `input` from `from`, which is now unbound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    pub input: Input,
    pub from: GameButton,
    pub to: GameButton,
}

#[derive(Debug)]
struct Waiting {
    button: GameButton,
    device: Device,
    /// When the last input came. `None` until the first frame of waiting,
    /// which ignores input: the press that started it must not count.
    since: Option<Duration>,
    /// Where each pad axis was when waiting started: an axis binds by
    /// moving, so one resting at an end (some triggers) doesn't count.
    rest: HashMap<(Entity, GamepadAxis), f32>,
}

/// The state of press-to-bind.
#[derive(Resource, Debug, Default)]
pub struct Rebinding {
    waiting: Option<Waiting>,
    moved: Option<Moved>,
}

impl Rebinding {
    /// Waits for `button`'s next input from `device`.
    pub fn start(&mut self, button: GameButton, device: Device) {
        self.waiting = Some(Waiting {
            button,
            device,
            since: None,
            rest: HashMap::default(),
        });
        self.moved = None;
    }

    /// The Button and column waiting for input.
    pub fn waiting(&self) -> Option<(GameButton, Device)> {
        self.waiting.as_ref().map(|w| (w.button, w.device))
    }

    /// The last rebind, if it moved a Binding.
    pub fn moved(&self) -> Option<Moved> {
        self.moved
    }

    /// Stops waiting and forgets the last move.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What a frame of waiting came to.
enum Outcome {
    Waiting,
    Cancel,
    Bind(Input),
}

/// The axis direction that has just moved past [`STICK_THRESHOLD`]. The
/// left stick is left out: it always drives the directions.
fn moved_axis(waiting: &Waiting, entity: Entity, pad: &Gamepad) -> Option<PadBinding> {
    pad.get_analog_axes().find_map(|input| {
        let GamepadInput::Axis(axis) = *input else {
            return None;
        };
        if matches!(axis, GamepadAxis::LeftStickX | GamepadAxis::LeftStickY) {
            return None;
        }
        let value = pad.get(axis)?;
        let rest = waiting.rest.get(&(entity, axis)).copied().unwrap_or(0.0);
        let positive = value > 0.0;
        let sign = if positive { 1.0 } else { -1.0 };
        let past = value * sign >= STICK_THRESHOLD
            && rest * sign < STICK_THRESHOLD
            && (value - rest) * sign >= STICK_THRESHOLD;
        past.then_some(PadBinding::Axis { axis, positive })
    })
}

fn capture(
    mut rebinding: ResMut<Rebinding>,
    mut settings: ResMut<Settings>,
    time: Res<Time<Real>>,
    mut keys: MessageReader<KeyboardInput>,
    mut focus: MessageReader<WindowFocused>,
    pads: Query<(Entity, &Gamepad)>,
) {
    let lost_focus = focus.read().filter(|f| !f.focused).count() > 0;
    let pressed: Vec<KeyCode> = keys
        .read()
        .filter(|k| k.state == ButtonState::Pressed && !k.repeat)
        .map(|k| k.key_code)
        .collect();
    if rebinding.waiting.is_none() {
        return;
    }
    let now = time.elapsed();
    let outcome = {
        let Some(waiting) = rebinding.waiting.as_mut() else {
            return;
        };
        let Some(since) = waiting.since else {
            waiting.since = Some(now);
            for (entity, pad) in &pads {
                for input in pad.get_analog_axes() {
                    if let GamepadInput::Axis(axis) = *input
                        && let Some(value) = pad.get(axis)
                    {
                        waiting.rest.insert((entity, axis), value);
                    }
                }
            }
            return;
        };
        let mut outcome = Outcome::Waiting;
        let mut active = !pressed.is_empty();
        if lost_focus
            || pressed.contains(&KeyCode::Escape)
            || pads
                .iter()
                .any(|(_, p)| p.just_pressed(GamepadButton::Select))
        {
            outcome = Outcome::Cancel;
        } else if waiting.device == Device::Keyboard {
            if let Some(key) = pressed.iter().find(|k| !is_reserved_key(**k)) {
                outcome = Outcome::Bind(Input::Key(*key));
            }
        } else {
            let button = pads
                .iter()
                .find_map(|(_, p)| p.get_just_pressed().next().copied());
            let input = button.map(PadBinding::Button).or_else(|| {
                pads.iter()
                    .find_map(|(entity, pad)| moved_axis(waiting, entity, pad))
            });
            if let Some(input) = input {
                outcome = Outcome::Bind(Input::Pad(input));
            }
        }
        active |= pads
            .iter()
            .any(|(_, p)| p.get_just_pressed().next().is_some());
        if active {
            waiting.since = Some(now);
        } else if matches!(outcome, Outcome::Waiting) && now.saturating_sub(since) >= TIMEOUT {
            outcome = Outcome::Cancel;
        }
        outcome
    };
    match outcome {
        Outcome::Waiting => {}
        Outcome::Cancel => rebinding.waiting = None,
        Outcome::Bind(input) => {
            let Some(waiting) = rebinding.waiting.take() else {
                return;
            };
            let to = waiting.button;
            let from = match input {
                Input::Key(key) => settings.controls.bind_key(to, key),
                Input::Pad(pad) => settings.controls.bind_pad(to, pad),
            };
            rebinding.moved = from.map(|from| Moved { input, from, to });
        }
    }
}

/// While waiting, no widget is focused, so the key being bound does nothing
/// else (Enter and Space would press the focused cell again).
fn drop_focus(rebinding: Res<Rebinding>, mut focus: ResMut<InputFocus>) {
    if rebinding.waiting.is_some() && focus.get().is_some() {
        focus.clear();
    }
}

pub(crate) struct RebindPlugin;

impl Plugin for RebindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rebinding>().add_systems(
            PreUpdate,
            (
                drop_focus
                    .after(InputSystems)
                    .before(InputFocusSystems::Dispatch),
                capture.after(InputSystems).before(ReadButtons),
            ),
        );
    }
}
