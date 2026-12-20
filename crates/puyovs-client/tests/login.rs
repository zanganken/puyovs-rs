//! The login card through the headless app: login → lobby against the dev
//! relay, and register and each error message against a scripted server
//! (replies as in `Client/mainwindow.cpp`, `loginResponse`).

mod common;

use common::*;
use puyovs_client::session::LoginRequest;
use puyovs_client::session::{Screen, Section, Session};
use puyovs_client::ui::login::{
    CustomServerInput, LoginButton, LoginMessage, PasswordInput, ServerSelect, UsernameInput,
};
use puyovs_client::ui::shell::{PlayerLabel, ServerStatus};
use puyovs_client::ui::widgets::{Picked, Select};
use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::transport::LoopbackNetwork;
use puyovs_relay::Relay;

/// md5("secret"), worked out independently (`printf secret | md5sum`).
const SECRET_MD5: &str = "5ebe2294ecd0e0f08eab7690d2a6ee69";
const LOGIN: u8 = 2;
const REGISTER: u8 = 3;

/// Picks "Custom server…" and types `addr`, then the account.
fn fill_card(app: &mut bevy::prelude::App, addr: &str, user: &str, password: &str) {
    let select = find::<ServerSelect>(app);
    let last = app.world().get::<Select>(select).unwrap().choices.len() - 1;
    app.world_mut().trigger(Picked {
        entity: select,
        index: last,
    });
    app.update();
    type_into::<CustomServerInput>(app, addr);
    type_into::<UsernameInput>(app, user);
    type_into::<PasswordInput>(app, password);
}

fn connect(app: &mut bevy::prelude::App) {
    let button = find_eq(app, LoginButton(LoginRequest::Connect));
    activate(app, button);
}

fn message(app: &mut bevy::prelude::App) -> String {
    let line = find::<LoginMessage>(app);
    app.update();
    text_of(app, line)
}

#[test]
fn signing_in_on_the_relay_opens_the_lobby() {
    let net = LoopbackNetwork::new();
    let _relay = Relay::new(net.listen("10.0.0.9:2424".parse().unwrap()).unwrap()).spawn();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    assert_eq!(screen(&app), Screen::Login);

    fill_card(&mut app, "10.0.0.9", "alice", "secret");
    connect(&mut app);
    assert_eq!(message(&mut app), "Connecting to 10.0.0.9…");

    update_until(&mut app, "the lobby", |app| screen(app) == Screen::Shell);
    app.update();
    assert_eq!(section(&app), Some(Section::Play));
    assert!(matches!(
        app.world().resource::<Session>(),
        Session::Online { name, server, .. } if name == "alice" && server == "10.0.0.9"
    ));
    let status = find::<ServerStatus>(&mut app);
    assert_eq!(texts_under(&mut app, status), ["10.0.0.9"]);
    let player = find::<PlayerLabel>(&mut app);
    assert_eq!(text_of(&mut app, player), "alice");
}

/// Connects to a scripted server at `10.0.0.1` and answers up to `user`'s
/// login request.
fn start(
    net: &LoopbackNetwork,
    data: &std::path::Path,
    user: &str,
) -> (bevy::prelude::App, ScriptedServer) {
    let mut server = ScriptedServer::listen(net, "10.0.0.1:2424");
    let mut app = app(net, data);
    fill_card(&mut app, "10.0.0.1", user, "secret");
    connect(&mut app);
    server.accept(&mut app, 7);
    assert!(matches!(
        server.expect(&mut app),
        ClientPacket::MesServer { subchannel: LOGIN, text, .. } if text == format!("{user}|{SECRET_MD5}")
    ));
    (app, server)
}

#[test]
fn the_password_field_shows_bullets_and_sends_what_was_typed() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut server = ScriptedServer::listen(&net, "10.0.0.1:2424");
    let mut app = app(&net, data.path());
    fill_card(&mut app, "10.0.0.1", "alice", "secrex");
    let field = find::<PasswordInput>(&mut app);
    bevy::prelude::App::update(&mut app);
    let shown = app.world().get::<bevy::text::EditableText>(field).unwrap();
    assert_eq!(shown.editor().raw_text(), "••••••");
    // Backspace over the last character, then type the right one.
    press(
        &mut app,
        bevy::prelude::KeyCode::Backspace,
        bevy::input::keyboard::Key::Backspace,
    );
    type_into::<PasswordInput>(&mut app, "t");
    connect(&mut app);
    server.accept(&mut app, 7);
    assert_eq!(
        server.expect(&mut app),
        ClientPacket::MesServer {
            sender: 7,
            subchannel: LOGIN,
            text: format!("alice|{SECRET_MD5}")
        }
    );
}

#[test]
fn a_wrong_password_says_so() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let (mut app, mut server) = start(&net, data.path(), "alice");
    server.reply(LOGIN, "passfail");
    update_until(&mut app, "the error", |app| {
        message(app) == "Wrong password for alice."
    });
    assert_eq!(screen(&app), Screen::Login);
}

#[test]
fn a_temporary_ban_says_how_long_is_left() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let (mut app, mut server) = start(&net, data.path(), "alice");
    server.reply(LOGIN, "tempBanned|600");
    update_until(&mut app, "the error", |app| {
        message(app) == "You are temporarily banned. Try again in 10 minutes."
    });
}

/// Answers `namefail`, then checks the card offers to register.
fn unknown_account(app: &mut bevy::prelude::App, server: &mut ScriptedServer) {
    server.reply(LOGIN, "namefail");
    update_until(app, "the register prompt", |app| {
        message(app)
            == "There is no account named newbie on 10.0.0.1. Register it with this password?"
    });
    let register = find_eq(app, LoginButton(LoginRequest::Register));
    activate(app, register);
    assert!(matches!(
        server.expect(app),
        ClientPacket::MesServer { subchannel: REGISTER, text, .. } if text.starts_with("newbie|")
    ));
}

#[test]
fn an_unknown_name_can_be_registered_and_signs_in() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let (mut app, mut server) = start(&net, data.path(), "newbie");
    unknown_account(&mut app, &mut server);
    assert_eq!(message(&mut app), "Registering newbie…");

    server.reply(REGISTER, "ok");
    assert!(matches!(
        server.expect(&mut app),
        ClientPacket::MesServer {
            subchannel: LOGIN,
            ..
        }
    ));
    server.reply(LOGIN, "ok");
    assert!(matches!(server.expect(&mut app), ClientPacket::Name { .. }));
    server.send(ServerPacket::NameAccepted {
        name: "newbie".into(),
        old_name: String::new(),
    });
    update_until(&mut app, "the lobby", |app| screen(app) == Screen::Shell);
}

#[test]
fn a_taken_name_says_so() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let (mut app, mut server) = start(&net, data.path(), "newbie");
    unknown_account(&mut app, &mut server);
    server.reply(REGISTER, "namefail");
    update_until(&mut app, "the error", |app| {
        message(app) == "The name newbie is taken. Choose another one."
    });
}

#[test]
fn too_many_accounts_says_so() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let (mut app, mut server) = start(&net, data.path(), "newbie");
    unknown_account(&mut app, &mut server);
    server.reply(REGISTER, "countfail");
    update_until(&mut app, "the error", |app| {
        message(app) == "Too many accounts have been registered from your address."
    });
}

#[test]
fn an_empty_field_is_refused_before_connecting() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    type_into::<UsernameInput>(&mut app, "alice");
    connect(&mut app);
    assert_eq!(
        message(&mut app),
        "Enter a server, a username and a password."
    );
}

#[test]
fn an_unreachable_server_says_so() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    fill_card(&mut app, "10.0.0.2", "alice", "secret");
    connect(&mut app);
    update_until(&mut app, "the error", |app| {
        message(app) == "Couldn't reach 10.0.0.2."
    });
}

#[test]
fn play_offline_opens_the_offline_section_without_connecting() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let offline = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    activate(&mut app, offline);
    app.update();
    assert_eq!(screen(&app), Screen::Shell);
    assert_eq!(section(&app), Some(Section::Offline));
    assert_eq!(*app.world().resource::<Session>(), Session::Offline);
    let status = find::<ServerStatus>(&mut app);
    assert_eq!(texts_under(&mut app, status), ["Offline"]);
}

#[test]
fn the_server_select_lists_the_server_list_then_custom() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    update_until(&mut app, "the server list", |app| {
        app.world()
            .resource::<puyovs_client::servers::ServerList>()
            .fetched
    });
    app.update();
    let select = find::<ServerSelect>(&mut app);
    let choices = app.world().get::<Select>(select).unwrap().choices.clone();
    let strings = app.world().resource::<puyovs_client::i18n::Strings>();
    let shown: Vec<String> = choices
        .iter()
        .map(|c| match c {
            puyovs_client::ui::widgets::Choice::Plain(s) => s.clone(),
            puyovs_client::ui::widgets::Choice::Ui(tr) => tr.resolve(strings),
        })
        .collect();
    assert_eq!(
        shown,
        ["bayoen.fr", "ds-net.jp", "sinotan.ddo.jp", "Custom server…"]
    );
}

#[test]
fn the_server_select_opens_and_picks_a_server() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    update_until(&mut app, "the server list", |app| {
        app.world()
            .resource::<puyovs_client::servers::ServerList>()
            .fetched
    });
    let select = find::<ServerSelect>(&mut app);
    activate(&mut app, select);
    app.update();
    assert_eq!(
        texts_under(&mut app, select),
        [
            "bayoen.fr",
            "bayoen.fr",
            "ds-net.jp",
            "sinotan.ddo.jp",
            "Custom server…"
        ]
    );
    let row = parent_of_text(&mut app, "ds-net.jp");
    activate(&mut app, row);
    app.update();
    assert_eq!(texts_under(&mut app, select), ["ds-net.jp"]);
    assert_eq!(
        app.world()
            .resource::<puyovs_client::session::LoginForm>()
            .server,
        "ds-net.jp"
    );
}
