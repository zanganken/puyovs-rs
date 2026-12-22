//! Scrolling: a shell screen taller than its panel is reached with the wheel
//! or a touchpad, the same way in the chat dock. Driven with the window's own
//! cursor and wheel events, so picking decides what is under the pointer.

mod common;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::Scrollbar;
use bevy::window::{CursorMoved, WindowEvent};
use common::*;
use puyovs_client::controls::GameButton;
use puyovs_client::rebind::{Device, Rebinding};
use puyovs_client::session::{LoginRequest, Section};
use puyovs_client::settings::Settings;
use puyovs_client::ui::controls::{BindingCell, ResetBindings};
use puyovs_client::ui::dock::ChatMessages;
use puyovs_client::ui::login::LoginButton;
use puyovs_client::ui::offline::OfflineChoose;
use puyovs_client::ui::rooms::{CreateChatroomButton, CreateChatroomDialog};
use puyovs_client::ui::shell::{MainPanel, RailItem, SettingsTab, SettingsTabButton};
use puyovs_net::Command;
use puyovs_net::subchannel::channel;
use puyovs_net::transport::LoopbackNetwork;
use puyovs_relay::Relay;

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

/// Sizes the window, and the screen the UI is laid out on.
fn resize(app: &mut App, width: u32, height: u32) {
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set(width as f32, height as f32);
    set_screen(app, width, height, 1.0);
}

fn click(app: &mut App, entity: Entity) {
    activate(app, entity);
    settle(app);
}

fn open_tab(app: &mut App, tab: SettingsTab) {
    let button = find_eq(app, SettingsTabButton(tab));
    click(app, button);
}

fn open_section(app: &mut App, section: Section) {
    let rail = find_eq(app, RailItem(section));
    click(app, rail);
}

/// How much taller than the screen's own content the panel's content is.
const EXTRA: f32 = 600.0;

/// An offline app in the smallest window, on Settings › Controls. Headless
/// text has no size, so a block above the screen's content stands in for the
/// height a player sees; it stays in the panel on every screen.
fn controls() -> (App, tempfile::TempDir) {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let button = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    click(&mut app, button);
    resize(&mut app, 640, 480);
    open_section(&mut app, Section::Settings);
    open_tab(&mut app, SettingsTab::Controls);
    let panel = find::<MainPanel>(&mut app);
    let tall = app
        .world_mut()
        .spawn(Node {
            height: px(EXTRA),
            flex_shrink: 0.0,
            ..default()
        })
        .id();
    app.world_mut()
        .entity_mut(panel)
        .insert_children(0, &[tall]);
    settle(&mut app);
    (app, data)
}

/// (top, bottom) of `entity` as laid out.
fn span(app: &App, entity: Entity) -> (f32, f32) {
    let node = app.world().get::<ComputedNode>(entity).unwrap();
    let centre = app
        .world()
        .get::<UiGlobalTransform>(entity)
        .unwrap()
        .translation;
    (
        centre.y - node.size().y / 2.0,
        centre.y + node.size().y / 2.0,
    )
}

fn centre(app: &App, entity: Entity) -> Vec2 {
    app.world()
        .get::<UiGlobalTransform>(entity)
        .unwrap()
        .translation
}

fn scrolled(app: &App, entity: Entity) -> f32 {
    app.world().get::<ScrollPosition>(entity).unwrap().y
}

/// Turns the wheel `y` with the pointer over `position`: positive is up.
fn wheel(app: &mut App, position: Vec2, unit: MouseScrollUnit, y: f32) {
    let window = window(app);
    app.world_mut()
        .write_message(WindowEvent::CursorMoved(CursorMoved {
            window,
            position,
            delta: None,
        }));
    settle(app);
    app.world_mut()
        .write_message(WindowEvent::MouseWheel(MouseWheel {
            unit,
            x: 0.0,
            y,
            window,
            phase: TouchPhase::Moved,
        }));
    settle(app);
}

fn wheel_down(app: &mut App, entity: Entity, lines: f32) {
    let at = centre(app, entity);
    wheel(app, at, MouseScrollUnit::Line, -lines);
}

#[test]
fn the_wheel_reaches_the_bottom_of_a_screen_and_stops_at_both_ends() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);
    let reset = find::<ResetBindings>(&mut app);
    let (_, panel_bottom) = span(&app, panel);
    assert!(span(&app, reset).1 > panel_bottom, "cut off to begin with");

    wheel_down(&mut app, panel, 100.0);
    let end = scrolled(&app, panel);
    assert!(end > 0.0);
    assert!(span(&app, reset).1 <= panel_bottom, "reset is in reach");
    wheel_down(&mut app, panel, 1.0);
    assert_eq!(scrolled(&app, panel), end, "stops at the end");

    // One notch back up moves at once: nothing piled up past the end.
    wheel_down(&mut app, panel, -1.0);
    assert!(scrolled(&app, panel) < end);
    wheel_down(&mut app, panel, -100.0);
    assert_eq!(scrolled(&app, panel), 0.0);
}

#[test]
fn a_touchpad_scrolls_by_its_pixels() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);
    let at = centre(&app, panel);
    wheel(&mut app, at, MouseScrollUnit::Pixel, -30.0);
    assert_eq!(scrolled(&app, panel), 30.0);
}

#[test]
fn a_screen_opens_at_the_top() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);

    wheel_down(&mut app, panel, 100.0);
    open_tab(&mut app, SettingsTab::General);
    assert_eq!(scrolled(&app, panel), 0.0, "another tab");
    open_tab(&mut app, SettingsTab::Controls);
    assert_eq!(scrolled(&app, panel), 0.0, "back again");

    wheel_down(&mut app, panel, 100.0);
    open_section(&mut app, Section::Offline);
    assert_eq!(scrolled(&app, panel), 0.0, "another section");
}

#[test]
fn a_taller_window_leaves_no_scroll_past_the_end() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);
    wheel_down(&mut app, panel, 100.0);
    resize(&mut app, 640, 2000);
    assert_eq!(scrolled(&app, panel), 0.0);
}

/// The scrollbar of `area`, and whether it shows.
fn scrollbar(app: &mut App, area: Entity) -> bool {
    let mut q = app
        .world_mut()
        .query::<(&Scrollbar, &InheritedVisibility)>();
    let found: Vec<bool> = q
        .iter(app.world())
        .filter(|(bar, _)| bar.target == area)
        .map(|(_, seen)| seen.get())
        .collect();
    assert_eq!(found.len(), 1, "one scrollbar");
    found[0]
}

#[test]
fn a_scrollbar_shows_only_while_there_is_more_to_see() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);
    assert!(scrollbar(&mut app, panel));
    resize(&mut app, 1366, 2000);
    assert!(!scrollbar(&mut app, panel));
}

#[test]
fn the_wheel_leaves_press_to_bind_waiting() {
    let (mut app, _data) = controls();
    let panel = find::<MainPanel>(&mut app);
    let before = app.world().resource::<Settings>().controls.clone();
    let cell = find_eq(
        &mut app,
        BindingCell {
            button: GameButton::Up,
            device: Device::Keyboard,
        },
    );
    click(&mut app, cell);
    wheel_down(&mut app, panel, 100.0);
    assert!(scrolled(&app, panel) > 0.0);
    assert_eq!(
        app.world().resource::<Rebinding>().waiting(),
        Some((GameButton::Up, Device::Keyboard))
    );
    assert_eq!(app.world().resource::<Settings>().controls, before);
}

/// Headless text has no size: gives each chat line a height.
fn stand_in_for_text(app: &mut App, chat: Entity) {
    let lines: Vec<Entity> = app
        .world()
        .get::<Children>(chat)
        .unwrap()
        .iter()
        .filter(|l| app.world().get::<Scrollbar>(*l).is_none())
        .collect();
    for line in lines {
        app.world_mut().get_mut::<Node>(line).unwrap().min_height = px(20);
    }
}

#[test]
fn the_wheel_scrolls_what_is_under_it_and_the_chat_follows_until_scrolled_up() {
    let net = LoopbackNetwork::new();
    let _relay = Relay::new(net.listen("10.0.0.1:2424".parse().unwrap()).unwrap()).spawn();
    let data = tempfile::tempdir().unwrap();
    let mut app = online_app(&net, data.path(), "10.0.0.1", "alice");
    let bob = Peer::log_in(&net, "10.0.0.1", "bob", &mut app);
    bob.join_lobby(&mut app);
    resize(&mut app, 1366, 480);
    let chat = find::<ChatMessages>(&mut app);
    let panel = find::<MainPanel>(&mut app);
    let lines = |app: &App| app.world().get::<Children>(chat).map_or(0, |c| c.len());
    let say = |app: &mut App, text: String| {
        let before = lines(app);
        bob.send(Command::SendChannel {
            channel: "PVSL0031Main".into(),
            subchannel: channel::CHAT,
            text,
        });
        update_until(app, "the line", |app| lines(app) > before);
        stand_in_for_text(app, chat);
        settle(app);
    };
    let at_end = |app: &App| {
        let node = app.world().get::<ComputedNode>(chat).unwrap();
        (node.content_size().y - node.size().y - scrolled(app, chat)).abs() < 1.0
    };
    for i in 0..60 {
        say(&mut app, format!("line {i}"));
    }
    assert!(
        scrolled(&app, chat) > 0.0 && at_end(&app),
        "opens at the newest"
    );

    wheel_down(&mut app, chat, -1.0);
    let back = scrolled(&app, chat);
    assert!(!at_end(&app), "the wheel moves off the end at once");
    assert_eq!(scrolled(&app, panel), 0.0);
    say(&mut app, "while reading".into());
    assert_eq!(scrolled(&app, chat), back, "a new line doesn't pull away");

    wheel_down(&mut app, chat, 100.0);
    say(&mut app, "back at the end".into());
    assert!(at_end(&app), "follows again");
}

#[test]
fn the_arena_never_scrolls() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let button = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    click(&mut app, button);
    resize(&mut app, 640, 480);
    open_section(&mut app, Section::Offline);
    let choose = find::<OfflineChoose>(&mut app);
    click(&mut app, choose);
    let panel = find::<MainPanel>(&mut app);
    wheel_down(&mut app, panel, 100.0);
    assert_eq!(scrolled(&app, panel), 0.0);
    assert!(!scrollbar(&mut app, panel));
}

#[test]
fn a_dialog_over_a_scrolled_screen_stays_in_view() {
    let net = LoopbackNetwork::new();
    let _relay = Relay::new(net.listen("10.0.0.1:2424".parse().unwrap()).unwrap()).spawn();
    let data = tempfile::tempdir().unwrap();
    let mut app = online_app(&net, data.path(), "10.0.0.1", "alice");
    resize(&mut app, 640, 480);
    open_section(&mut app, Section::Rooms);
    let panel = find::<MainPanel>(&mut app);
    let tall = app
        .world_mut()
        .spawn(Node {
            height: px(EXTRA),
            flex_shrink: 0.0,
            ..default()
        })
        .id();
    app.world_mut().entity_mut(panel).add_child(tall);
    settle(&mut app);
    wheel_down(&mut app, panel, 100.0);
    assert!(scrolled(&app, panel) > 0.0);

    let create = find::<CreateChatroomButton>(&mut app);
    click(&mut app, create);
    let dialog = find::<CreateChatroomDialog>(&mut app);
    assert_eq!(span(&app, dialog), span(&app, panel));
}
