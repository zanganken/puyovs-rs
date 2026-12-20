//! The lobby through the headless app on the dev relay: the chat dock
//! (chatrooms, private messages, collapsing, the unread badge, the Users
//! filter), chat logs, the Rooms screen and player search. Other players are
//! bare net handles on the same relay.

mod common;

use bevy::prelude::*;
use common::*;
use puyovs_client::chat::ChatTab;
use puyovs_client::session::Section;
use puyovs_client::ui::dock::{
    ChatInput, ChatMessages, ChatTabButton, ChatTabs, CollapseButton, CollapsedDock, Dock,
    DockView, DockViewButton, FindPlayerButton, NoUserMatches, PmButton, UnreadBadge, UserRow,
    UsersFilter,
};
use puyovs_client::ui::play::{MessagePlayerButton, PlayerSearchInput, SearchResultRow};
use puyovs_client::ui::rooms::{
    ChatroomDescriptionInput, ChatroomNameInput, ChatroomRow, CreateChatroomButton,
    CreateDialogButton, JoinChatroomButton,
};
use puyovs_client::ui::shell::{DockSlot, RailItem};
use puyovs_net::subchannel::channel;
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::{Command, Event};
use puyovs_relay::{Relay, RunningRelay};

const RELAY: &str = "10.0.0.9";
const LOBBY: &str = "PVSL0031Main";

fn relay(net: &LoopbackNetwork) -> RunningRelay {
    Relay::new(
        net.listen(format!("{RELAY}:2424").parse().unwrap())
            .unwrap(),
    )
    .spawn()
}

/// What the dock's message list shows, one string per line.
fn messages(app: &mut App) -> Vec<String> {
    app.update();
    let list = find::<ChatMessages>(app);
    let lines: Vec<Entity> = app
        .world()
        .get::<Children>(list)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    lines
        .into_iter()
        .map(|line| texts_under(app, line).concat())
        .collect()
}

fn says(app: &mut App, line: &str) -> bool {
    messages(app).iter().any(|l| l == line)
}

#[test]
fn chat_in_the_lobby_goes_both_ways() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let mut app = online_app(&net, data.path(), RELAY, "alice");
    let bob = Peer::log_in(&net, RELAY, "bob", &mut app);
    bob.join_lobby(&mut app);

    bob.send(Command::SendChannel {
        channel: LOBBY.into(),
        subchannel: channel::CHAT,
        text: "gg ありがとう · 감사합니다 · 謝謝 · شكرا".into(),
    });
    update_until(&mut app, "bob's line", |app| {
        says(app, "bob gg ありがとう · 감사합니다 · 謝謝 · شكرا")
    });

    type_into::<ChatInput>(&mut app, "hello bob");
    press_enter(&mut app);
    let heard = bob.wait_for(&mut app, |e| matches!(e, Event::ChannelMessage { .. }));
    assert!(matches!(
        heard,
        Event::ChannelMessage { channel: c, subchannel: channel::CHAT, text, .. }
            if c == LOBBY && text == "hello bob"
    ));
    assert!(says(&mut app, "alice hello bob"));
    assert_eq!(field_text::<ChatInput>(&mut app), "");
}

/// Whether `entity` is laid out: neither it nor an ancestor is
/// `display: none`.
fn shown(app: &App, entity: Entity) -> bool {
    let mut e = entity;
    loop {
        if app
            .world()
            .get::<Node>(e)
            .is_some_and(|n| n.display == Display::None)
        {
            return false;
        }
        match app.world().get::<ChildOf>(e) {
            Some(parent) => e = parent.parent(),
            None => return true,
        }
    }
}

/// The names of the Users rows that are shown.
fn shown_users(app: &mut App) -> Vec<String> {
    let mut q = app.world_mut().query::<(Entity, &UserRow)>();
    let rows: Vec<(Entity, String)> = q.iter(app.world()).map(|(e, r)| (e, r.0.clone())).collect();
    rows.into_iter()
        .filter(|(e, _)| shown(app, *e))
        .map(|(_, n)| n)
        .collect()
}

/// The dock's tab labels.
fn tabs(app: &mut App) -> Vec<String> {
    app.update();
    let row = find::<ChatTabs>(app);
    let tabs: Vec<Entity> = app
        .world()
        .get::<Children>(row)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    tabs.into_iter()
        .map(|t| texts_under(app, t).concat())
        .collect()
}

fn badge(app: &mut App) -> Option<String> {
    app.update();
    let badge = find::<UnreadBadge>(app);
    shown(app, badge).then(|| text_of(app, badge))
}

fn bob_says(bob: &Peer, text: &str) {
    bob.send(Command::SendChannel {
        channel: LOBBY.into(),
        subchannel: channel::CHAT,
        text: text.into(),
    });
}

/// alice in the app and bob on a handle, both in the lobby, and alice's id.
fn alice_and_bob(net: &LoopbackNetwork, data: &std::path::Path) -> (App, Peer, u32) {
    let mut app = online_app(net, data, RELAY, "alice");
    let bob = Peer::log_in(net, RELAY, "bob", &mut app);
    let peers = bob.join_lobby(&mut app);
    let alice = peers.iter().find(|p| p.name == "alice").expect("alice").id;
    update_until(&mut app, "bob in the lobby", |app| {
        says(app, "bob joined chatroom.")
    });
    (app, bob, alice)
}

#[test]
fn private_messages_open_a_tab_from_the_users_list_and_go_both_ways() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, alice) = alice_and_bob(&net, data.path());

    let users = find_eq(&mut app, DockViewButton(DockView::Users));
    activate(&mut app, users);
    let pm = find_eq(&mut app, PmButton("bob".into()));
    activate(&mut app, pm);
    assert_eq!(tabs(&mut app), ["#Lobby", "PM: bob×", "+"]);

    type_into::<ChatInput>(&mut app, "psst");
    press_enter(&mut app);
    let heard = bob.wait_for(&mut app, |e| matches!(e, Event::PeerMessage { .. }));
    assert!(matches!(
        heard,
        Event::PeerMessage { channel: c, subchannel: channel::CHAT_PRIVATE, text, .. }
            if c == LOBBY && text == "psst"
    ));
    assert!(says(&mut app, "alice psst"));

    bob.send(Command::SendPeer {
        channel: LOBBY.into(),
        peer: alice,
        subchannel: channel::CHAT_PRIVATE,
        text: "what's up".into(),
    });
    update_until(&mut app, "bob's reply", |app| says(app, "bob what's up"));
    // The lobby didn't get the private lines.
    let lobby = find_eq(&mut app, ChatTabButton(ChatTab::Room(LOBBY.into())));
    activate(&mut app, lobby);
    assert!(!says(&mut app, "alice psst"));
    assert!(!says(&mut app, "bob what's up"));
}

#[test]
fn a_private_message_from_someone_opens_an_unread_tab() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, alice) = alice_and_bob(&net, data.path());
    bob.send(Command::SendPeer {
        channel: LOBBY.into(),
        peer: alice,
        subchannel: channel::CHAT_PRIVATE,
        text: "hi alice".into(),
    });
    update_until(&mut app, "bob's tab", |app| tabs(app).len() == 3);
    // Not shown yet: the tab counts it.
    assert_eq!(tabs(&mut app), ["#Lobby", "PM: bob1×", "+"]);
    let tab = find_eq(&mut app, ChatTabButton(ChatTab::Pm("bob".into())));
    activate(&mut app, tab);
    assert!(says(&mut app, "bob hi alice"));
    assert_eq!(tabs(&mut app), ["#Lobby", "PM: bob×", "+"]);
}

#[test]
fn the_dock_collapses_to_a_strip_that_counts_unread_messages() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    let slot = find::<DockSlot>(&mut app);
    let strip = find::<CollapsedDock>(&mut app);
    assert!(!shown(&app, strip));
    assert_eq!(badge(&mut app), None);

    let collapse = find::<CollapseButton>(&mut app);
    activate(&mut app, collapse);
    app.update();
    assert!(shown(&app, strip));
    assert_eq!(app.world().get::<Node>(slot).unwrap().width, Val::Px(40.0));
    assert_eq!(badge(&mut app), None);

    bob_says(&bob, "one");
    bob_says(&bob, "two");
    update_until(&mut app, "two unread", |app| {
        badge(app).as_deref() == Some("2")
    });

    activate(&mut app, strip);
    app.update();
    assert!(!shown(&app, strip));
    assert_ne!(app.world().get::<Node>(slot).unwrap().width, Val::Px(40.0));
    assert!(says(&mut app, "bob two"));
    // Read once shown: collapsing again shows no badge.
    let collapse = find::<CollapseButton>(&mut app);
    activate(&mut app, collapse);
    assert_eq!(badge(&mut app), None);
}

#[test]
fn a_pending_challenge_shows_an_exclamation_mark_on_the_collapsed_dock() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    let collapse = find::<CollapseButton>(&mut app);
    activate(&mut app, collapse);
    bob_says(&bob, "unread");
    update_until(&mut app, "one unread", |app| {
        badge(app).as_deref() == Some("1")
    });
    app.world_mut().resource_mut::<Dock>().challenge_pending = true;
    assert_eq!(badge(&mut app).as_deref(), Some("!"));
    app.world_mut().resource_mut::<Dock>().challenge_pending = false;
    assert_eq!(badge(&mut app).as_deref(), Some("1"));
}

#[test]
fn the_users_filter_narrows_the_list_by_name() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, _bob, _) = alice_and_bob(&net, data.path());
    let carol = Peer::log_in(&net, RELAY, "Carol", &mut app);
    carol.join_lobby(&mut app);
    update_until(&mut app, "carol in the lobby", |app| {
        says(app, "Carol joined chatroom.")
    });
    let users = find_eq(&mut app, DockViewButton(DockView::Users));
    activate(&mut app, users);
    app.update();
    // Oneself first, then by name.
    assert_eq!(shown_users(&mut app), ["alice", "bob", "Carol"]);
    let none = find::<NoUserMatches>(&mut app);
    assert!(!shown(&app, none));

    type_into::<UsersFilter>(&mut app, "c");
    app.update();
    assert_eq!(shown_users(&mut app), ["alice", "Carol"]);
    type_into::<UsersFilter>(&mut app, "a");
    app.update();
    assert_eq!(shown_users(&mut app), ["Carol"]);
    type_into::<UsersFilter>(&mut app, "x");
    app.update();
    assert!(shown_users(&mut app).is_empty());
    assert!(shown(&app, none));
}

#[test]
fn chat_is_logged_in_user_logs_as_legacy_does() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, alice) = alice_and_bob(&net, data.path());
    bob_says(&bob, "hello");
    update_until(&mut app, "bob's line", |app| says(app, "bob hello"));
    type_into::<ChatInput>(&mut app, "hi bob");
    press_enter(&mut app);
    bob.send(Command::SendPeer {
        channel: LOBBY.into(),
        peer: alice,
        subchannel: channel::CHAT_PRIVATE,
        text: "secret".into(),
    });
    update_until(&mut app, "bob's tab", |app| tabs(app).len() == 3);
    let tab = find_eq(&mut app, ChatTabButton(ChatTab::Pm("bob".into())));
    activate(&mut app, tab);
    type_into::<ChatInput>(&mut app, "ok");
    press_enter(&mut app);
    app.update();

    let dir = data.path().join("User/Logs/Main");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .expect("a log folder for the lobby")
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files.len(), 1);
    // `yyyy-M-d.html`, no zero padding.
    let name = &files[0];
    let date = name.strip_suffix(".html").expect("an .html file");
    let parts: Vec<&str> = date.split('-').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].len(), 4);
    assert!(!parts[1].starts_with('0') && !parts[2].starts_with('0'));

    let log = std::fs::read_to_string(dir.join(name)).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    // Each line is `[hh:mm] ` and the text.
    for line in &lines {
        let b = line.as_bytes();
        assert!(
            b.len() > 8 && b[0] == b'[' && b[3] == b':' && &line[6..8] == "] ",
            "{line}"
        );
    }
    let texts: Vec<&str> = lines.iter().map(|l| &l[8..]).collect();
    assert_eq!(
        texts,
        [
            "Chatroom Main joined.",
            "bob joined chatroom.",
            "bob: hello",
            "alice: hi bob",
            "<bob>: secret",
            "alice >> bob: ok",
        ]
    );
}

#[test]
fn the_rooms_screen_lists_chatrooms_and_joins_one() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    bob.send(Command::CreateChannel {
        channel: "PVSL0031Fever".into(),
        description: "Fever discussion".into(),
        status: 0,
        lock: false,
        autodestroy: true,
    });
    let rooms = find_eq(&mut app, RailItem(Section::Rooms));
    activate(&mut app, rooms);
    update_until(&mut app, "two chatrooms", |app| {
        let mut q = app.world_mut().query::<&ChatroomRow>();
        q.iter(app.world()).count() == 2
    });
    let fever = find_eq(&mut app, ChatroomRow("PVSL0031Fever".into()));
    assert_eq!(
        texts_under(&mut app, fever),
        ["#Fever", "Fever discussion", "Join"]
    );
    let lobby = find_eq(&mut app, ChatroomRow(LOBBY.into()));
    assert_eq!(
        texts_under(&mut app, lobby),
        ["#Lobby", "PuyoVS main lobby.", "2", "Joined"]
    );

    let join = find_eq(&mut app, JoinChatroomButton("PVSL0031Fever".into()));
    activate(&mut app, join);
    update_until(&mut app, "the Fever tab", |app| tabs(app).len() == 3);
    assert_eq!(tabs(&mut app), ["#Lobby", "#Fever×", "+"]);
    assert!(says(&mut app, "Chatroom Fever joined."));
    let fever = find_eq(&mut app, ChatroomRow("PVSL0031Fever".into()));
    assert_eq!(
        texts_under(&mut app, fever),
        ["#Fever", "Fever discussion", "2", "Joined"]
    );
}

#[test]
fn a_chatroom_can_be_created_from_the_rooms_screen() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    let rooms = find_eq(&mut app, RailItem(Section::Rooms));
    activate(&mut app, rooms);
    let create = find::<CreateChatroomButton>(&mut app);
    activate(&mut app, create);
    type_into::<ChatroomNameInput>(&mut app, "日本語");
    type_into::<ChatroomDescriptionInput>(&mut app, "日本語チャット");
    let ok = find_eq(&mut app, CreateDialogButton::Create);
    activate(&mut app, ok);
    update_until(&mut app, "the new tab", |app| tabs(app).len() == 3);
    assert_eq!(tabs(&mut app), ["#Lobby", "#日本語×", "+"]);
    let created = bob.wait_for(&mut app, |e| matches!(e, Event::ChannelCreated { .. }));
    assert_eq!(
        created,
        Event::ChannelCreated {
            channel: "PVSL0031日本語".into(),
            description: "日本語チャット".into(),
        }
    );
}

#[test]
fn find_player_searches_the_server_and_leads_to_messaging() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    let users = find_eq(&mut app, DockViewButton(DockView::Users));
    activate(&mut app, users);
    let find_player = find::<FindPlayerButton>(&mut app);
    activate(&mut app, find_player);
    app.update();
    type_into::<PlayerSearchInput>(&mut app, "bo");
    press_enter(&mut app);
    update_until(&mut app, "a result", |app| {
        let mut q = app.world_mut().query::<&SearchResultRow>();
        q.iter(app.world()).count() == 1
    });
    let row = find_eq(&mut app, SearchResultRow("bob".into()));
    assert_eq!(
        texts_under(&mut app, row),
        ["bob", "In lobby", "Message", "Challenge"]
    );
    let message = find_eq(&mut app, MessagePlayerButton("bob".into()));
    activate(&mut app, message);
    assert_eq!(tabs(&mut app), ["#Lobby", "PM: bob×", "+"]);
    type_into::<ChatInput>(&mut app, "found you");
    press_enter(&mut app);
    let heard = bob.wait_for(&mut app, |e| matches!(e, Event::PeerMessage { .. }));
    assert!(matches!(heard, Event::PeerMessage { text, .. } if text == "found you"));
}

#[test]
fn an_offline_session_has_no_chat_dock() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let offline = find_eq(
        &mut app,
        puyovs_client::ui::login::LoginButton(puyovs_client::session::LoginRequest::PlayOffline),
    );
    activate(&mut app, offline);
    app.update();
    let slot = find::<DockSlot>(&mut app);
    assert!(!shown(&app, slot));
}

/// Sets the window's logical width.
fn resize(app: &mut App, width: f32) {
    let mut q = app
        .world_mut()
        .query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>();
    q.single_mut(app.world_mut())
        .unwrap()
        .resolution
        .set(width, 600.0);
    app.update();
    app.update();
}

/// The laid-out rectangle of `entity`: (left, top, right, bottom).
fn rect(app: &App, entity: Entity) -> (f32, f32, f32, f32) {
    let node = app.world().get::<bevy::ui::ComputedNode>(entity).unwrap();
    let transform = app
        .world()
        .get::<bevy::ui::UiGlobalTransform>(entity)
        .unwrap();
    let centre = transform.translation;
    let half = node.size() / 2.0;
    (
        centre.x - half.x,
        centre.y - half.y,
        centre.x + half.x,
        centre.y + half.y,
    )
}

#[test]
fn narrow_windows_stack_the_chatroom_list_without_overflow() {
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, _bob, _) = alice_and_bob(&net, data.path());
    app.world_mut().spawn(Camera2d);
    let rooms = find_eq(&mut app, RailItem(Section::Rooms));
    activate(&mut app, rooms);
    for width in [1366.0, 900.0, 760.0, 640.0] {
        resize(&mut app, width);
        let row = find_eq(&mut app, ChatroomRow(LOBBY.into()));
        let (left, _, right, _) = rect(&app, row);
        assert!(right - left > 0.0, "row laid out at {width}");
        let cells: Vec<Entity> = app.world().get::<Children>(row).unwrap().iter().collect();
        for cell in &cells {
            let (l, _, r, _) = rect(&app, *cell);
            assert!(
                l >= left - 0.5 && r <= right + 0.5,
                "a cell overflows its row at {width}: {l}..{r} in {left}..{right}"
            );
        }
        // Wide panels keep one line; the narrowest stack two.
        let (_, name_top, _, _) = rect(&app, cells[0]);
        let (_, description_top, _, _) = rect(&app, cells[1]);
        if width >= 1366.0 {
            assert!(
                (description_top - name_top).abs() < 1.0,
                "one line at {width}"
            );
        }
        if width <= 640.0 {
            assert!(description_top > name_top, "stacked at {width}");
        }
    }
}

#[test]
fn a_long_chat_scrolls_inside_the_dock() {
    use puyovs_client::ui::dock::UsersFooter;
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    app.world_mut().spawn(Camera2d);
    resize(&mut app, 1366.0);
    let input = find::<ChatInput>(&mut app);
    let (_, _, _, bottom_before) = rect(&app, input);
    // Tall lines, so the test doesn't depend on fonts being measured.
    for i in 0..40 {
        bob_says(&bob, &format!("line {i}\n\n\n\n"));
    }
    update_until(&mut app, "the lines", |app| messages(app).len() > 40);
    resize(&mut app, 1366.0);
    let footer = find::<UsersFooter>(&mut app);
    let (_, _, _, bottom) = rect(&app, input);
    assert_eq!(bottom, bottom_before, "the input stays at the bottom");
    let (_, footer_top, _, _) = rect(&app, footer);
    assert!(footer_top < 600.0);
}

#[test]
fn enter_sent_with_a_newline_character_still_sends_one_line() {
    // Some input paths (BRP's send_keys, some keyboard layouts) report Enter
    // as the character "\n" rather than the Enter key.
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    let net = LoopbackNetwork::new();
    let _relay = relay(&net);
    let data = tempfile::tempdir().unwrap();
    let (mut app, bob, _) = alice_and_bob(&net, data.path());
    type_into::<ChatInput>(&mut app, "first");
    let window = window(&mut app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Enter,
            logical_key: Key::Character("\n".into()),
            state,
            text: (state == ButtonState::Pressed).then(|| "\n".into()),
            repeat: false,
            window,
        });
        app.update();
    }
    let heard = bob.wait_for(&mut app, |e| matches!(e, Event::ChannelMessage { .. }));
    assert!(matches!(heard, Event::ChannelMessage { text, .. } if text == "first"));
    app.update();
    assert_eq!(field_text::<ChatInput>(&mut app), "");
}
