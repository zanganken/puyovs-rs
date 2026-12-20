//! `Settings.json` and `User/` in the data folder, and portable mode.

mod common;

use bevy::input::keyboard::Key;
use bevy::prelude::KeyCode;
use common::*;
use puyovs_client::data::{APP_DIR, DataFolder, PORTABLE_MARKER};
use puyovs_client::session::{LoginRequest, Screen};
use puyovs_client::settings::Settings;
use puyovs_client::ui::login::{
    LoginButton, PasswordInput, RememberMeBox, ServerSelect, UsernameInput,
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

    // Remember me is on by default: only the hash is stored.
    assert_eq!(saved["password"], SECRET_MD5);
    assert_eq!(saved["rememberMe"], true);
    assert!(
        !fs::read_to_string(data.path().join("Settings.json"))
            .unwrap()
            .contains("secret")
    );
}

const SECRET_MD5: &str = "5ebe2294ecd0e0f08eab7690d2a6ee69";

fn settings_path(data: &std::path::Path) -> std::path::PathBuf {
    data.join("Settings.json")
}

/// Logs in as alice/secret on a relay at 10.0.0.9, with Remember me toggled
/// off first when `remember` is false; returns the closed-down app's data.
fn sign_in(
    net: &LoopbackNetwork,
    data: &std::path::Path,
    typed: Option<&str>,
    toggle_remember: bool,
) -> bevy::prelude::App {
    let mut app = app(net, data);
    let select = find::<ServerSelect>(&mut app);
    app.world_mut().trigger(Picked {
        entity: select,
        index: 3,
    });
    app.update();
    type_into::<puyovs_client::ui::login::CustomServerInput>(&mut app, "10.0.0.9");
    type_into::<UsernameInput>(&mut app, "alice");
    if let Some(typed) = typed {
        type_into::<PasswordInput>(&mut app, typed);
    }
    if toggle_remember {
        let remember = find::<RememberMeBox>(&mut app);
        focus_and_press(&mut app, remember, KeyCode::Space, Key::Space);
    }
    app
}

fn log_in(app: &mut bevy::prelude::App) {
    let connect = find_eq(app, LoginButton(LoginRequest::Connect));
    activate(app, connect);
    update_until(app, "the lobby", |app| screen(app) == Screen::Shell);
    app.update();
}

fn relay(net: &LoopbackNetwork) -> puyovs_relay::RunningRelay {
    Relay::new(net.listen("10.0.0.9:2424".parse().unwrap()).unwrap()).spawn()
}

fn saved_password(data: &std::path::Path) -> String {
    Settings::load(&settings_path(data)).password
}

#[test]
fn with_remember_me_off_nothing_is_saved() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let mut first = sign_in(&net, data.path(), Some("secret"), true);
    let remember = find::<RememberMeBox>(&mut first);
    assert!(
        !first
            .world()
            .entity(remember)
            .contains::<bevy::ui::Checked>()
    );
    log_in(&mut first);
    drop(first);

    let saved = Settings::load(&settings_path(data.path()));
    assert_eq!(saved.username, "alice");
    assert!(!saved.remember_me);
    assert_eq!(saved.password, "");
    assert!(
        !fs::read_to_string(settings_path(data.path()))
            .unwrap()
            .contains(SECRET_MD5)
    );
}

#[test]
fn the_next_start_is_prefilled_and_does_not_connect() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let mut first = sign_in(&net, data.path(), Some("secret"), false);
    log_in(&mut first);
    drop(first);

    let mut second = app(&net, data.path());
    for _ in 0..10 {
        second.update();
    }
    assert_eq!(screen(&second), Screen::Login);
    assert_eq!(field_text::<UsernameInput>(&mut second), "alice");
    let field = find::<PasswordInput>(&mut second);
    let shown = second
        .world()
        .get::<bevy::text::EditableText>(field)
        .unwrap();
    assert!(!shown.editor().raw_text().is_empty());
    assert!(!shown.editor().raw_text().contains("secret"));

    // Connect sends the saved hash, which the relay accepts.
    log_in(&mut second);
    drop(second);
    assert_eq!(saved_password(data.path()), SECRET_MD5);
}

#[test]
fn editing_the_password_drops_the_saved_hash() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    fs::write(
        settings_path(data.path()),
        format!(r#"{{"username":"alice","password":"{SECRET_MD5}"}}"#),
    )
    .unwrap();
    let mut app = app(&net, data.path());
    app.update();
    assert_eq!(app.world().resource::<Settings>().password, SECRET_MD5);
    let field = find::<PasswordInput>(&mut app);
    focus_and_press(&mut app, field, KeyCode::Backspace, Key::Backspace);
    app.update();
    assert_eq!(app.world().resource::<Settings>().password, "");
    assert_eq!(saved_password(data.path()), "");
}

#[test]
fn an_old_plain_text_password_is_ignored_and_dropped() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    fs::write(
        settings_path(data.path()),
        r#"{"username":"alice","password":"secret","autoSignIn":true}"#,
    )
    .unwrap();
    let mut app = app(&net, data.path());
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(screen(&app), Screen::Login);
    assert_eq!(app.world().resource::<Settings>().password, "");
    let field = find::<PasswordInput>(&mut app);
    let shown = app.world().get::<bevy::text::EditableText>(field).unwrap();
    assert_eq!(shown.editor().raw_text(), "");
    // Any save drops it from the file.
    app.world_mut().resource_mut::<Settings>().username = "bob".into();
    app.update();
    assert!(
        !fs::read_to_string(settings_path(data.path()))
            .unwrap()
            .contains("secret")
    );
    // Only a lowercase 32-hex hash counts.
    let upper = SECRET_MD5.to_uppercase();
    for bad in [
        upper.as_str(),
        &SECRET_MD5[1..],
        "zzbe2294ecd0e0f08eab7690d2a6ee69",
    ] {
        fs::write(
            settings_path(data.path()),
            format!(r#"{{"password":"{bad}"}}"#),
        )
        .unwrap();
        assert_eq!(saved_password(data.path()), "");
    }
}

/// A saved hash from an earlier run with Remember me turned off in a new one.
fn saved_hash_then_off(net: &LoopbackNetwork, data: &std::path::Path) -> bevy::prelude::App {
    fs::write(
        settings_path(data),
        format!(
            r#"{{"server":"bayoen.fr","customServer":"10.0.0.9","useCustomServer":true,"username":"alice","password":"{SECRET_MD5}"}}"#
        ),
    )
    .unwrap();
    let mut app = app(net, data);
    app.update();
    let remember = find::<RememberMeBox>(&mut app);
    focus_and_press(&mut app, remember, KeyCode::Space, Key::Space);
    app.update();
    assert!(!app.world().entity(remember).contains::<bevy::ui::Checked>());
    app
}

#[test]
fn switching_remember_me_off_keeps_the_hash_until_the_next_login() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let mut app = saved_hash_then_off(&net, data.path());
    assert_eq!(saved_password(data.path()), SECRET_MD5);
    log_in(&mut app);
    drop(app);
    assert_eq!(saved_password(data.path()), "");
}

#[test]
fn switching_remember_me_off_keeps_the_hash_until_the_client_exits() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = saved_hash_then_off(&net, data.path());
    assert_eq!(saved_password(data.path()), SECRET_MD5);
    app.world_mut().write_message(bevy::app::AppExit::Success);
    app.update();
    assert_eq!(saved_password(data.path()), "");
}

#[test]
fn switching_remember_me_back_on_keeps_the_hash() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = saved_hash_then_off(&net, data.path());
    let remember = find::<RememberMeBox>(&mut app);
    focus_and_press(&mut app, remember, KeyCode::Space, Key::Space);
    app.update();
    assert!(app.world().entity(remember).contains::<bevy::ui::Checked>());
    app.world_mut().write_message(bevy::app::AppExit::Success);
    app.update();
    assert_eq!(saved_password(data.path()), SECRET_MD5);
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
