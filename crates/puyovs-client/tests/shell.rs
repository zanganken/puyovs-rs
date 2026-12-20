//! The shell: top bar, nav rail, Settings tabs, Fluent strings, the window
//! (F11, narrow padding) and IME composition in text fields.

mod common;

use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::window::{Ime, PrimaryWindow, WindowMode};
use common::*;
use puyovs_client::i18n::{Strings, Tr};
use puyovs_client::session::{LoginRequest, Screen, Section};
use puyovs_client::ui::login::{LoginButton, LoginCard, UsernameInput};
use puyovs_client::ui::shell::{
    MainPanel, NavRail, RailItem, SettingsShortcut, SettingsTab, SettingsTabButton, TopBar,
    VersionText,
};
use puyovs_net::transport::LoopbackNetwork;

/// An app past the login card, offline.
fn offline_shell(net: &LoopbackNetwork, data: &std::path::Path) -> App {
    let mut app = app(net, data);
    let offline = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    activate(&mut app, offline);
    app.update();
    assert_eq!(screen(&app), Screen::Shell);
    app
}

#[test]
fn the_rail_opens_each_section_in_order() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = offline_shell(&net, data.path());
    let rail = find::<NavRail>(&mut app);
    assert_eq!(
        texts_under(&mut app, rail),
        ["Play", "Rooms", "Replays", "Offline", "Settings"]
    );
    for target in Section::ALL {
        let item = find_eq(&mut app, RailItem(target));
        activate(&mut app, item);
        app.update();
        assert_eq!(section(&app), Some(target));
    }
}

#[test]
fn the_gear_opens_settings_on_the_general_tab() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = offline_shell(&net, data.path());
    let gear = find::<SettingsShortcut>(&mut app);
    activate(&mut app, gear);
    app.update();
    assert_eq!(section(&app), Some(Section::Settings));
    assert_eq!(
        *app.world().resource::<State<SettingsTab>>().get(),
        SettingsTab::General
    );
    let panel = find::<MainPanel>(&mut app);
    assert_eq!(
        texts_under(&mut app, panel),
        [
            "General",
            "Rules",
            "Controls",
            "Skins",
            "Characters",
            "Music"
        ]
    );

    let music = find_eq(&mut app, SettingsTabButton(SettingsTab::Music));
    activate(&mut app, music);
    app.update();
    assert_eq!(
        *app.world().resource::<State<SettingsTab>>().get(),
        SettingsTab::Music
    );
}

#[test]
fn the_top_bar_shows_brand_server_and_version() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = offline_shell(&net, data.path());
    let bar = find::<TopBar>(&mut app);
    assert_eq!(texts_under(&mut app, bar), ["PuyoVS", "Offline", "v0.1.0"]);
    let version = find::<VersionText>(&mut app);
    assert_eq!(text_of(&mut app, version), "v0.1.0");
}

#[test]
fn every_shell_string_comes_from_the_english_fluent_file() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let mut keys = tr_keys(&mut app);
    let offline = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    activate(&mut app, offline);
    app.update();
    let gear = find::<SettingsShortcut>(&mut app);
    activate(&mut app, gear);
    app.update();
    keys.extend(tr_keys(&mut app));

    let strings = app.world().resource::<Strings>();
    for key in &keys {
        assert!(strings.has(key), "{key} is not in shell.ftl");
    }
    for key in [
        "login-connect",
        "login-offline",
        "login-plays-with",
        "nav-play",
        "settings-music",
    ] {
        assert!(keys.contains(&key), "{key} is not shown");
    }
}

fn tr_keys(app: &mut App) -> Vec<&'static str> {
    let mut q = app.world_mut().query::<&Tr>();
    q.iter(app.world()).map(|t| t.key).collect()
}

#[test]
fn the_login_card_holds_the_prototypes_contents_in_order() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let card = find::<LoginCard>(&mut app);
    assert_eq!(
        texts_under(&mut app, card),
        [
            "PuyoVS",
            "bayoen.fr",
            "Server address",
            "Username",
            "Password",
            "Sign in automatically",
            "Connect",
            "Cancel",
            "Register",
            "Play offline instead",
            "Plays with PuyoVS Build 31",
        ]
    );
}

#[test]
fn f11_toggles_fullscreen() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let mode = |app: &mut App| {
        let mut q = app
            .world_mut()
            .query_filtered::<&Window, With<PrimaryWindow>>();
        q.single(app.world()).unwrap().mode
    };
    assert_eq!(mode(&mut app), WindowMode::Windowed);
    press(&mut app, KeyCode::F11, Key::F11);
    assert!(matches!(
        mode(&mut app),
        WindowMode::BorderlessFullscreen(_)
    ));
    press(&mut app, KeyCode::F11, Key::F11);
    assert_eq!(mode(&mut app), WindowMode::Windowed);
}

#[test]
fn the_window_cannot_shrink_below_640_by_480() {
    let window = puyovs_client::window::primary_window("PuyoVS".into());
    assert_eq!(window.resize_constraints.min_width, 640.0);
    assert_eq!(window.resize_constraints.min_height, 480.0);
}

#[test]
fn narrow_windows_shrink_the_panel_padding() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = offline_shell(&net, data.path());
    let padding = |app: &mut App| {
        let panel = find::<MainPanel>(app);
        app.world().get::<Node>(panel).unwrap().padding
    };
    let resize = |app: &mut App, width: u32| {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        q.single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set(width as f32, 600.0);
        app.update();
    };
    resize(&mut app, 1366);
    assert_eq!(padding(&mut app), UiRect::axes(px(20), px(16)));
    resize(&mut app, 640);
    assert_eq!(padding(&mut app), UiRect::all(px(12)));
}

#[test]
fn ime_composition_shows_inline_in_a_text_field() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    type_into::<UsernameInput>(&mut app, "ab");
    let field = find::<UsernameInput>(&mut app);
    let window = window(&mut app);

    app.world_mut().write_message(Ime::Preedit {
        window,
        value: "にほんご".into(),
        cursor: Some((12, 12)),
    });
    app.update();
    let text = app.world().get::<bevy::text::EditableText>(field).unwrap();
    assert!(text.is_composing());
    assert_eq!(text.editor().raw_text(), "abにほんご");

    app.world_mut().write_message(Ime::Commit {
        window,
        value: "日本語".into(),
    });
    app.update();
    assert_eq!(field_text::<UsernameInput>(&mut app), "ab日本語");
}

#[test]
fn tab_moves_through_the_login_card_and_a_click_can_focus_each_field() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let username = find::<UsernameInput>(&mut app);
    let password = find::<puyovs_client::ui::login::PasswordInput>(&mut app);
    // Clicks and Tab both focus only what has a tab index.
    for field in [username, password] {
        assert!(
            app.world()
                .get::<bevy::input_focus::tab_navigation::TabIndex>(field)
                .is_some()
        );
    }
    focus_and_press(&mut app, username, KeyCode::Tab, Key::Tab);
    let focus = app
        .world()
        .resource::<bevy::input_focus::InputFocus>()
        .get();
    assert_eq!(focus, Some(password));
}
