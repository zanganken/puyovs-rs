//! Offline solo games: Buttons sampled once per Tick from the keyboard and
//! gamepads, pause and give up, a game played to its end, and the arena's
//! scaling.

mod common;

use bevy::input::ButtonState;
use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowFocused};
use common::*;
use puyovs_client::play::{ArenaMatch, OfflineGame, OfflineRules, OfflineSetup, OfflineView};
use puyovs_client::session::{LoginRequest, Section};
use puyovs_client::ui::arena::{ArenaFit, ArenaRoot, DeathCross, LoseArt};
use puyovs_client::ui::login::LoginButton;
use puyovs_client::ui::offline::{OfflinePlay, OfflineQuit, RulesSelect};
use puyovs_client::ui::widgets::Picked;
use puyovs_core::game::{Buttons, Match, Phase, TickInput};
use puyovs_net::transport::LoopbackNetwork;
use std::time::Duration;

/// An app on the Offline setup, advancing `frame_ms` of game time per frame.
fn offline(frame_ms: u64) -> (App, tempfile::TempDir) {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        frame_ms,
    )));
    let button = find_eq(&mut app, LoginButton(LoginRequest::PlayOffline));
    activate(&mut app, button);
    app.update();
    assert_eq!(section(&app), Some(Section::Offline));
    (app, data)
}

fn play(app: &mut App) {
    let play = find::<OfflinePlay>(app);
    activate(app, play);
    app.update();
    assert_eq!(view(app), Some(OfflineView::Game));
}

fn view(app: &App) -> Option<OfflineView> {
    app.world()
        .get_resource::<State<OfflineView>>()
        .map(|s| *s.get())
}

fn the_match(app: &App) -> &Match {
    app.world().resource::<ArenaMatch>().current()
}

fn tick(app: &App) -> u32 {
    the_match(app).view().tick()
}

/// Runs frames until the Match has played `n` more Ticks.
fn run_ticks(app: &mut App, n: u32) {
    let target = tick(app) + n;
    update_until(app, "Ticks", |app| tick(app) >= target);
}

/// Runs frames until the player steers a piece.
fn to_move(app: &mut App) {
    update_until(app, "a piece to steer", |app| {
        the_match(app).view().seat(0).phase() == Phase::Move
    });
}

fn column(app: &App) -> i32 {
    the_match(app)
        .view()
        .seat(0)
        .piece()
        .expect("steering")
        .cells[0]
        .0
}

fn key(app: &mut App, code: KeyCode, state: ButtonState) {
    let window = window(app);
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window,
    });
}

fn spawn_pad(app: &mut App) -> Entity {
    let pad = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(GamepadConnectionEvent::new(
        pad,
        GamepadConnection::Connected {
            name: "pad".into(),
            vendor_id: None,
            product_id: None,
        },
    ));
    app.update();
    pad
}

fn set_stick_x(app: &mut App, pad: Entity, x: f32) {
    app.world_mut()
        .get_mut::<Gamepad>(pad)
        .expect("a connected pad")
        .analog_mut()
        .set(GamepadAxis::LeftStickX, x);
}

#[test]
fn buttons_are_sampled_once_per_tick() {
    // Four frames per Tick: holding Left for 20 Ticks must play exactly as a
    // Match given Left on each of those Ticks.
    let (mut app, _data) = offline(4);
    play(&mut app);
    to_move(&mut app);
    let mut expected = the_match(&app).clone();
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    let start = tick(&app);
    while tick(&app) < start + 20 {
        let before = tick(&app);
        app.update();
        for _ in before..tick(&app) {
            expected.tick(TickInput::new().hold(0, Buttons::LEFT));
        }
    }
    assert_eq!(the_match(&app), &expected);
    assert_eq!(column(&app), 0, "DAS carried the piece to the wall");
}

#[test]
fn a_tap_between_ticks_still_counts() {
    let (mut app, _data) = offline(4);
    play(&mut app);
    to_move(&mut app);
    let start = column(&app);
    // Right after a Tick, press and release Left before the next one.
    let t = tick(&app);
    update_until(&mut app, "a Tick", |app| tick(app) > t);
    let t = tick(&app);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    app.update();
    assert_eq!(tick(&app), t, "both frames fell between two Ticks");
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start - 1);
}

#[test]
fn losing_focus_releases_every_button() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    to_move(&mut app);
    let start = column(&app);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start - 1);
    // The OS never sends the key's release: the focus loss alone lets go.
    let window = window(&mut app);
    app.world_mut().write_message(WindowFocused {
        window,
        focused: false,
    });
    run_ticks(&mut app, 30);
    assert_eq!(
        column(&app),
        start - 1,
        "no auto-repeat after the focus loss"
    );
    // Pressed again, it counts again.
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    run_ticks(&mut app, 1);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start - 2);
}

#[test]
fn any_gamepad_drives_the_seat_until_it_disconnects() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    let pad = spawn_pad(&mut app);
    to_move(&mut app);
    let start = column(&app);
    set_stick_x(&mut app, pad, -0.4);
    run_ticks(&mut app, 3);
    assert_eq!(column(&app), start, "inside the ±0.5 dead zone");
    set_stick_x(&mut app, pad, -0.6);
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start - 1);
    app.world_mut().write_message(GamepadConnectionEvent::new(
        pad,
        GamepadConnection::Disconnected,
    ));
    run_ticks(&mut app, 30);
    assert_eq!(column(&app), start - 1, "a pad that's gone holds nothing");
}

#[test]
fn the_pad_presses_a_and_b_on_east_and_south() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    let pad = spawn_pad(&mut app);
    to_move(&mut app);
    let rotation = |app: &App| the_match(app).view().seat(0).piece().unwrap().rotation;
    let press = |app: &mut App, button, on: bool| {
        let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
        if on {
            gamepad.digital_mut().press(button);
        } else {
            gamepad.digital_mut().release(button);
        }
    };
    press(&mut app, GamepadButton::East, true);
    run_ticks(&mut app, 1);
    assert_eq!(rotation(&app), 1, "A turns clockwise");
    press(&mut app, GamepadButton::East, false);
    run_ticks(&mut app, 1);
    press(&mut app, GamepadButton::South, true);
    run_ticks(&mut app, 1);
    assert_eq!(rotation(&app), 0, "B turns back");
}

#[test]
fn pause_stops_the_match_and_resumes_it() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    run_ticks(&mut app, 5);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();
    assert!(app.world().resource::<OfflineGame>().paused);
    let t = tick(&app);
    for _ in 0..20 {
        app.update();
    }
    assert_eq!(tick(&app), t);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    run_ticks(&mut app, 3);
}

fn choose_endless(app: &mut App) {
    let select = find::<RulesSelect>(app);
    let index = OfflineRules::ALL
        .iter()
        .position(|r| *r == OfflineRules::Endless)
        .unwrap();
    app.world_mut().trigger(Picked {
        entity: select,
        index,
    });
    app.update();
    assert_eq!(
        app.world().resource::<OfflineSetup>().rules,
        OfflineRules::Endless
    );
}

#[test]
fn start_gives_up_a_solo_endless_game_and_then_plays_again() {
    let (mut app, _data) = offline(16);
    choose_endless(&mut app);
    play(&mut app);
    assert_eq!(the_match(&app).view().seat_count(), 1);
    to_move(&mut app);
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    run_ticks(&mut app, 1);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    assert!(the_match(&app).view().seat(0).lost());
    assert!(app.world().resource::<OfflineGame>().is_over());
    run_ticks(&mut app, 80);
    let finished = tick(&app);
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    update_until(&mut app, "a new game", |app| tick(app) < finished);
    assert!(!app.world().resource::<OfflineGame>().is_over());
}

#[test]
fn a_solo_tsu_game_plays_to_its_end() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    // Hold Down: every piece lands in the spawn column until it tops out.
    key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
    update_until(&mut app, "the top-out", |app| {
        the_match(app).view().seat(0).lost()
    });
    assert!(the_match(&app).view().seat(0).turns() >= 5);
    app.update();
    let lose = find::<LoseArt>(&mut app);
    assert_eq!(
        app.world().get::<Node>(lose).unwrap().display,
        Display::Flex,
        "the lose art shows"
    );
}

/// The death crosses the arena shows.
fn crosses_shown(app: &mut App) -> usize {
    let mut q = app.world_mut().query_filtered::<&Node, With<DeathCross>>();
    q.iter(app.world())
        .filter(|n| n.display != Display::None)
        .count()
}

#[test]
fn endless_marks_a_second_death_cell() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    run_ticks(&mut app, 1);
    assert_eq!(crosses_shown(&mut app), 1, "Tsu");
    let quit = find::<OfflineQuit>(&mut app);
    activate(&mut app, quit);
    app.update();
    choose_endless(&mut app);
    play(&mut app);
    run_ticks(&mut app, 1);
    assert_eq!(crosses_shown(&mut app), 2, "Endless");
}

/// The arena's size and the area it fits in, in logical pixels.
fn arena_size(app: &mut App) -> (Vec2, Vec2) {
    let root = find::<ArenaRoot>(app);
    let fit = find::<ArenaFit>(app);
    let size = |app: &App, e| {
        let node = app.world().get::<ComputedNode>(e).unwrap();
        node.size() * node.inverse_scale_factor()
    };
    (size(app, root), size(app, fit))
}

#[test]
fn the_arena_scales_as_one_block_to_fit() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    for (w, h) in [(640, 480), (1366, 768), (1920, 1080), (800, 1000)] {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        q.single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set(w as f32, h as f32);
        for _ in 0..3 {
            app.update();
        }
        let (arena, fit) = arena_size(&mut app);
        let scale = (fit.x / 640.0).min(fit.y / 480.0);
        assert!(
            (arena.x - 640.0 * scale).abs() < 1.0 && (arena.y - 480.0 * scale).abs() < 1.0,
            "{w}x{h}: arena {arena} in {fit}"
        );
    }
}

#[test]
fn the_arena_draws_from_the_skin_when_there_is_one() {
    use puyovs_client::skin::{ArenaSkin, Background};
    let (mut app, _data) = offline(16);
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let mut image = || Some(images.add(Image::default()));
    let skin = ArenaSkin {
        puyo: image(),
        background: Background {
            back: image(),
            field1: image(),
            field2: image(),
            border1: image(),
            border2: image(),
            next_r: image(),
            next_l: image(),
            score: image(),
            win: image(),
            lose: image(),
        },
    };
    let sheet = skin.puyo.clone().unwrap();
    app.insert_resource(skin);
    play(&mut app);
    to_move(&mut app);
    app.update();
    // Every puyo on screen is a tile of the sheet.
    let mut q = app.world_mut().query::<(&ImageNode, &Node)>();
    let tiles: Vec<Rect> = q
        .iter(app.world())
        .filter(|(i, n)| i.image == sheet && n.display != Display::None)
        .filter_map(|(i, _)| i.rect)
        .collect();
    // The falling pair, the next two pairs and the death cross.
    assert_eq!(tiles.len(), 2 + 4 + 1, "{tiles:?}");
}

#[test]
fn start_after_a_top_out_plays_a_fresh_game() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
    update_until(&mut app, "the top-out", |app| {
        app.world().resource::<OfflineGame>().is_over()
    });
    key(&mut app, KeyCode::ArrowDown, ButtonState::Released);
    run_ticks(&mut app, 80);
    let finished = tick(&app);
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    for _ in 0..3 {
        app.update();
    }
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    update_until(&mut app, "a new game", |app| tick(app) < finished);
    run_ticks(&mut app, 200);
    assert!(!app.world().resource::<OfflineGame>().is_over());
    assert!(!the_match(&app).view().seat(0).lost());
}
