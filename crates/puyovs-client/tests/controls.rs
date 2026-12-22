//! Settings › Controls: press-to-bind for the keyboard and gamepads, its
//! cancels and refusals, Bindings that move, reset, key labels, and
//! "Swap confirm and cancel".

mod common;

use bevy::input::ButtonState;
use bevy::input::gamepad::{
    GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
    RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey, NativeKeyCode};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::Checked;
use common::*;
use puyovs_client::controls::{Bindings, GameButton, PadBinding, PadName};
use puyovs_client::rebind::Device;
use puyovs_client::session::{LoginRequest, Section};
use puyovs_client::settings::Settings;
use puyovs_client::ui::controls::{BindingCell, ControlsNote, ResetBindings, SwapToggle};
use puyovs_client::ui::login::LoginButton;
use puyovs_client::ui::shell::{RailItem, SettingsTab, SettingsTabButton};
use puyovs_net::transport::LoopbackNetwork;
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(100);

fn open_controls(app: &mut App) {
    let rail = find_eq(app, RailItem(Section::Settings));
    activate(app, rail);
    app.update();
    let tab = find_eq(app, SettingsTabButton(SettingsTab::Controls));
    activate(app, tab);
    app.update();
}

/// An app playing offline, on Settings › Controls.
fn controls() -> (App, tempfile::TempDir) {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    let button = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    activate(&mut app, button);
    app.update();
    open_controls(&mut app);
    (app, data)
}

fn bindings(app: &App) -> Bindings {
    app.world().resource::<Settings>().controls.clone()
}

fn cell(app: &mut App, button: GameButton, device: Device) -> Entity {
    find_eq(app, BindingCell { button, device })
}

fn shown(app: &mut App, button: GameButton, device: Device) -> String {
    let cell = cell(app, button, device);
    texts_under(app, cell).join(" ")
}

fn note(app: &mut App) -> String {
    let note = find::<ControlsNote>(app);
    text_of(app, note)
}

/// Clicks a cell and lets the client start waiting for input.
fn wait_on(app: &mut App, button: GameButton, device: Device) {
    let cell = cell(app, button, device);
    activate(app, cell);
}

fn key_with(app: &mut App, code: KeyCode, logical: Key, state: ButtonState) {
    let window = window(app);
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: logical,
        state,
        text: None,
        repeat: false,
        window,
    });
}

/// Presses and releases a key over two frames.
fn tap_key(app: &mut App, code: KeyCode) {
    press(app, code, Key::Unidentified(NativeKey::Unidentified));
}

fn spawn_pad(app: &mut App) -> Entity {
    let pad = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(GamepadConnectionEvent::new(
        pad,
        GamepadConnection::Connected {
            name: "Test pad".into(),
            vendor_id: None,
            product_id: None,
        },
    ));
    app.update();
    pad
}

fn pad_button(app: &mut App, pad: Entity, button: GamepadButton, value: f32) {
    app.world_mut()
        .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
            pad, button, value,
        )));
    app.update();
}

fn tap_pad(app: &mut App, pad: Entity, button: GamepadButton) {
    pad_button(app, pad, button, 1.0);
    pad_button(app, pad, button, 0.0);
}

fn pad_axis(app: &mut App, pad: Entity, axis: GamepadAxis, value: f32) {
    app.world_mut()
        .write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
            pad, axis, value,
        )));
    app.update();
}

#[test]
fn the_table_shows_every_button_with_its_defaults() {
    let (mut app, _data) = controls();
    use Device::{Gamepad as P, Keyboard as K};
    for (button, key, pad) in [
        (GameButton::Up, "↑", "D-pad up / left stick"),
        (GameButton::Down, "↓", "D-pad down / left stick"),
        (GameButton::Left, "←", "D-pad left / left stick"),
        (GameButton::Right, "→", "D-pad right / left stick"),
        (GameButton::A, "X", "South face"),
        (GameButton::B, "Z", "East face"),
        (GameButton::Start, "Enter", "Start"),
    ] {
        assert_eq!(shown(&mut app, button, K), key);
        assert_eq!(shown(&mut app, button, P), pad);
    }
}

#[test]
fn a_key_binds_and_is_saved() {
    let (mut app, data) = controls();
    wait_on(&mut app, GameButton::A, Device::Keyboard);
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Keyboard),
        "Press a key…"
    );
    assert!(note(&mut app).starts_with("Esc or 5 s with no input cancels."));
    tap_key(&mut app, KeyCode::KeyK);
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "K");
    assert_eq!(note(&mut app), "");
    let saved = Settings::load(&data.path().join("Settings.json"));
    assert_eq!(saved.controls.keyboard.a.map(|k| k.0), Some(KeyCode::KeyK));
}

#[test]
fn escape_and_five_quiet_seconds_cancel() {
    let (mut app, _data) = controls();
    let before = bindings(&app);
    wait_on(&mut app, GameButton::A, Device::Keyboard);
    app.update();
    tap_key(&mut app, KeyCode::Escape);
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "X");

    wait_on(&mut app, GameButton::B, Device::Gamepad);
    app.update();
    tap_key(&mut app, KeyCode::Escape);
    assert_eq!(shown(&mut app, GameButton::B, Device::Gamepad), "East face");

    wait_on(&mut app, GameButton::A, Device::Keyboard);
    for _ in 0..48 {
        app.update();
    }
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Keyboard),
        "Press a key…"
    );
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "X");
    tap_key(&mut app, KeyCode::KeyK);
    assert_eq!(bindings(&app), before);
}

#[test]
fn reserved_keys_are_refused() {
    let (mut app, _data) = controls();
    let before = bindings(&app);
    wait_on(&mut app, GameButton::A, Device::Keyboard);
    app.update();
    for code in [
        KeyCode::F1,
        KeyCode::F11,
        KeyCode::F12,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
        KeyCode::Meta,
        KeyCode::Unidentified(NativeKeyCode::Unidentified),
    ] {
        tap_key(&mut app, code);
        assert_eq!(bindings(&app), before, "{code:?}");
        assert_eq!(
            shown(&mut app, GameButton::A, Device::Keyboard),
            "Press a key…"
        );
    }
    tap_key(&mut app, KeyCode::KeyK);
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "K");
}

#[test]
fn a_key_in_use_moves_and_reset_restores() {
    let (mut app, _data) = controls();
    wait_on(&mut app, GameButton::A, Device::Keyboard);
    app.update();
    tap_key(&mut app, KeyCode::KeyZ);
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "Z");
    assert_eq!(
        shown(&mut app, GameButton::B, Device::Keyboard),
        "— unbound —"
    );
    assert_eq!(bindings(&app).keyboard.b, None);
    assert_eq!(
        note(&mut app),
        "Z moved from B to A. B has no keyboard Binding."
    );
    let reset = find::<ResetBindings>(&mut app);
    activate(&mut app, reset);
    assert_eq!(bindings(&app), Bindings::default());
    assert_eq!(shown(&mut app, GameButton::B, Device::Keyboard), "Z");
    assert_eq!(note(&mut app), "");
}

#[test]
fn a_pad_button_binds_and_moves() {
    let (mut app, _data) = controls();
    let pad = spawn_pad(&mut app);
    wait_on(&mut app, GameButton::B, Device::Gamepad);
    assert_eq!(
        shown(&mut app, GameButton::B, Device::Gamepad),
        "Press a button…"
    );
    app.update();
    tap_pad(&mut app, pad, GamepadButton::South);
    assert_eq!(
        shown(&mut app, GameButton::B, Device::Gamepad),
        "South face"
    );
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Gamepad),
        "— unbound —"
    );
    assert_eq!(
        note(&mut app),
        "South face moved from A to B. A has no gamepad Binding."
    );
}

#[test]
fn unusual_pad_buttons_and_axes_bind_and_survive_a_restart() {
    let (mut app, data) = controls();
    let pad = spawn_pad(&mut app);
    wait_on(&mut app, GameButton::A, Device::Gamepad);
    app.update();
    tap_pad(&mut app, pad, GamepadButton::Other(65_548));
    assert_eq!(shown(&mut app, GameButton::A, Device::Gamepad), "Button 12");

    // A trigger-like axis resting at one end.
    pad_axis(&mut app, pad, GamepadAxis::Other(131_077), -1.0);
    wait_on(&mut app, GameButton::B, Device::Gamepad);
    app.update();
    app.update();
    assert_eq!(
        shown(&mut app, GameButton::B, Device::Gamepad),
        "Press a button…"
    );
    pad_axis(&mut app, pad, GamepadAxis::Other(131_077), 1.0);
    assert_eq!(shown(&mut app, GameButton::B, Device::Gamepad), "Axis 5 +");

    wait_on(&mut app, GameButton::Start, Device::Gamepad);
    app.update();
    pad_axis(&mut app, pad, GamepadAxis::RightStickY, -0.9);
    assert_eq!(
        shown(&mut app, GameButton::Start, Device::Gamepad),
        "Right stick down"
    );

    let saved = Settings::load(&data.path().join("Settings.json"));
    assert_eq!(saved.controls, bindings(&app));
    assert_eq!(
        saved.controls.gamepad.a,
        Some(PadName(PadBinding::Button(GamepadButton::Other(65_548))))
    );
}

#[test]
fn select_is_refused_and_the_left_stick_is_fixed() {
    let (mut app, _data) = controls();
    let pad = spawn_pad(&mut app);
    let before = bindings(&app);
    wait_on(&mut app, GameButton::A, Device::Gamepad);
    app.update();
    pad_axis(&mut app, pad, GamepadAxis::LeftStickX, 1.0);
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Gamepad),
        "Press a button…"
    );
    tap_pad(&mut app, pad, GamepadButton::Select);
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Gamepad),
        "South face"
    );
    assert_eq!(bindings(&app), before);
}

#[test]
fn enter_binds_without_reopening_its_cell() {
    let (mut app, _data) = controls();
    let start = cell(&mut app, GameButton::A, Device::Keyboard);
    focus_and_press(&mut app, start, KeyCode::Enter, Key::Enter);
    app.update();
    assert_eq!(
        shown(&mut app, GameButton::A, Device::Keyboard),
        "Press a key…"
    );
    press_enter(&mut app);
    app.update();
    assert_eq!(shown(&mut app, GameButton::A, Device::Keyboard), "Enter");
    assert_eq!(
        shown(&mut app, GameButton::Start, Device::Keyboard),
        "— unbound —"
    );
}

#[test]
fn keys_show_the_layouts_labels() {
    let (mut app, _data) = controls();
    // AZERTY: the key at Z's place types "w".
    let w = || Key::Character("w".into());
    key_with(&mut app, KeyCode::KeyZ, w(), ButtonState::Pressed);
    app.update();
    key_with(&mut app, KeyCode::KeyZ, w(), ButtonState::Released);
    app.update();
    assert_eq!(shown(&mut app, GameButton::B, Device::Keyboard), "W");
    assert_eq!(
        bindings(&app).keyboard.b.map(|k| k.0),
        Some(KeyCode::KeyZ),
        "stored by place"
    );
}

#[test]
fn swap_confirm_and_cancel_is_saved() {
    let (mut app, data) = controls();
    let toggle = find::<SwapToggle>(&mut app);
    app.world_mut().entity_mut(toggle).insert(Checked);
    app.update();
    app.update();
    assert!(Settings::load(&data.path().join("Settings.json")).swap_confirm_cancel);
}
