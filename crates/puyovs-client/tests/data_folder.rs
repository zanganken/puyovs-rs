//! `Settings.json` and `User/` in the data folder, and portable mode.

mod common;

use bevy::input::keyboard::Key;
use bevy::prelude::KeyCode;
use common::*;
use puyovs_client::data::{APP_DIR, DataFolder, PORTABLE_MARKER};
use puyovs_client::session::{LoginRequest, Screen};
use puyovs_client::settings::Settings;
use puyovs_client::ui::login::{
    AutoSignInBox, LoginButton, PasswordInput, ServerSelect, UsernameInput,
};
use puyovs_client::ui::widgets::Picked;
use puyovs_net::transport::LoopbackNetwork;
use puyovs_relay::Relay;
use std::fs;

#[test]
fn settings_persist_across_restarts() {
    let net = LoopbackNetwork::new();
    let _relay = Relay::new(net.listen("10.0.0.9:2424".parse().unwrap()).unwrap()).spawn();
    let data = tempfile::tempdir().unwrap();

    let mut first = app(&net, data.path());
    let select = find::<ServerSelect>(&mut first);
    first.world_mut().trigger(Picked {
        entity: select,
        index: 3,
    });
    first.update();
    type_into::<puyovs_client::ui::login::CustomServerInput>(&mut first, "10.0.0.9");
    type_into::<UsernameInput>(&mut first, "alice");
    type_into::<PasswordInput>(&mut first, "secret");
    let connect = find_eq(&mut first, LoginButton(LoginRequest::Connect));
    activate(&mut first, connect);
    update_until(&mut first, "the lobby", |app| screen(app) == Screen::Shell);
    first.update();
    drop(first);

    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(data.path().join("Settings.json")).unwrap())
            .unwrap();
    assert_eq!(saved["username"], "alice");
    assert_eq!(saved["customServer"], "10.0.0.9");

    // "Sign in automatically" is on by default, so the next start signs in.
    let mut second = app(&net, data.path());
    update_until(&mut second, "signing in again", |app| {
        screen(app) == Screen::Shell
    });
}

#[test]
fn without_sign_in_automatically_the_password_is_not_kept() {
    let net = LoopbackNetwork::new();
    let _relay = Relay::new(net.listen("10.0.0.9:2424".parse().unwrap()).unwrap()).spawn();
    let data = tempfile::tempdir().unwrap();
    let mut first = app(&net, data.path());
    let select = find::<ServerSelect>(&mut first);
    first.world_mut().trigger(Picked {
        entity: select,
        index: 3,
    });
    first.update();
    type_into::<puyovs_client::ui::login::CustomServerInput>(&mut first, "10.0.0.9");
    type_into::<UsernameInput>(&mut first, "alice");
    type_into::<PasswordInput>(&mut first, "secret");
    let auto = find::<AutoSignInBox>(&mut first);
    focus_and_press(&mut first, auto, KeyCode::Space, Key::Space);
    assert!(!first.world().entity(auto).contains::<bevy::ui::Checked>());
    let connect = find_eq(&mut first, LoginButton(LoginRequest::Connect));
    activate(&mut first, connect);
    update_until(&mut first, "the lobby", |app| screen(app) == Screen::Shell);
    first.update();
    drop(first);

    let saved = Settings::load(&data.path().join("Settings.json"));
    assert_eq!(saved.username, "alice");
    assert!(!saved.auto_sign_in);
    assert_eq!(saved.password, "");

    let mut second = app(&net, data.path());
    for _ in 0..5 {
        second.update();
    }
    assert_eq!(screen(&second), Screen::Login);
    assert_eq!(field_text::<UsernameInput>(&mut second), "alice");
}

#[test]
fn the_data_folder_gets_a_user_folder() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let _app = app(&net, data.path());
    assert!(data.path().join("User").is_dir());
}

#[test]
fn the_per_user_folder_is_used_without_a_portable_file() {
    let (exe, os) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = DataFolder::locate(Some(exe.path()), Some(os.path())).unwrap();
    assert!(!folder.is_portable());
    assert_eq!(folder.root(), os.path().join(APP_DIR));
}

#[test]
fn a_portable_file_keeps_settings_and_user_beside_the_program() {
    let (exe, os) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(exe.path().join(PORTABLE_MARKER), "").unwrap();
    let folder = DataFolder::locate(Some(exe.path()), Some(os.path())).unwrap();
    assert!(folder.is_portable());

    let net = LoopbackNetwork::new();
    let mut app = app_in(&net, folder);
    app.world_mut().resource_mut::<Settings>().username = "bob".into();
    app.update();

    assert!(exe.path().join("User").is_dir());
    assert_eq!(
        Settings::load(&exe.path().join("Settings.json")).username,
        "bob"
    );
    assert!(!os.path().join(APP_DIR).exists());
}

#[test]
fn a_damaged_settings_file_falls_back_to_the_defaults() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    fs::write(data.path().join("Settings.json"), "{ not json").unwrap();
    let app = app(&net, data.path());
    assert_eq!(*app.world().resource::<Settings>(), Settings::default());
}
