//! Offline games: the setup, character select in the arena, CPU opponents,
//! Buttons sampled once per Tick from the keyboard and gamepads, pause and
//! give up, a game played to its end, and the arena's scaling.

mod common;

use bevy::input::ButtonState;
use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowFocused};
use common::*;
use puyovs_client::charselect::CharacterSelect;
use puyovs_client::play::{ArenaMatch, OfflineGame, OfflineRules, OfflineSetup, OfflineView};
use puyovs_client::ready_go;
use puyovs_client::session::{LoginRequest, Section};
use puyovs_client::ui::arena::{ArenaFit, ArenaRect, ArenaRoot, DeathCross, LoseArt, NextHolder};
use puyovs_client::ui::charselect::{CellLabel, NameBanner, Portrait};
use puyovs_client::ui::end_menu::{EndMenuEntry, EndMenuPanel};
use puyovs_client::ui::login::LoginButton;
use puyovs_client::ui::offline::{
    OfflineChoose, OfflineQuit, PlayersSelect, RulesSelect, SelectPlay, SelectUndo,
};
use puyovs_client::ui::ready_go::ReadyGoSprite;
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

/// Picks `index` in the select marked `M`.
fn pick<M: Component>(app: &mut App, index: usize) {
    let select = find::<M>(app);
    app.world_mut().trigger(Picked {
        entity: select,
        index,
    });
    app.update();
}

fn set_players(app: &mut App, players: u8) {
    pick::<PlayersSelect>(app, usize::from(players) - 1);
    assert_eq!(app.world().resource::<OfflineSetup>().players, players);
}

/// "Choose characters": on to character select in the arena.
fn choose_characters(app: &mut App) {
    let choose = find::<OfflineChoose>(app);
    activate(app, choose);
    app.update();
    assert_eq!(view(app), Some(OfflineView::Select));
}

fn select(app: &App) -> &CharacterSelect {
    app.world().resource::<CharacterSelect>()
}

/// Runs frames until character select has played `n` more Ticks.
fn select_ticks(app: &mut App, n: u32) {
    let target = select(app).timer() + n;
    update_until(app, "select Ticks", |app| select(app).timer() >= target);
}

/// Presses and lets go of `code` over two select Ticks.
fn tap(app: &mut App, code: KeyCode) {
    key(app, code, ButtonState::Pressed);
    select_ticks(app, 1);
    key(app, code, ButtonState::Released);
    select_ticks(app, 1);
}

/// Waits for choosing to open, then picks for everyone with A (X), then
/// plays with A again.
fn pick_all_and_play(app: &mut App) {
    select_ticks(app, 81);
    while select(app).choosing().is_some() {
        tap(app, KeyCode::KeyX);
    }
    key(app, KeyCode::KeyX, ButtonState::Pressed);
    update_until(app, "the game", |app| view(app) == Some(OfflineView::Game));
    key(app, KeyCode::KeyX, ButtonState::Released);
}

/// A solo game: 1 player, the character picked, then the Match.
fn play(app: &mut App) {
    set_players(app, 1);
    choose_characters(app);
    pick_all_and_play(app);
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

/// Presses or lets go of a pad's `button`, then runs two frames.
fn set_pad_button(app: &mut App, pad: Entity, button: GamepadButton, on: bool) {
    let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
    if on {
        gamepad.digital_mut().press(button);
    } else {
        gamepad.digital_mut().release(button);
    }
    app.update();
    app.update();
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
fn a_tap_within_one_frame_still_counts() {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let (mut app, _data) = offline(16);
    play(&mut app);
    let pad = spawn_pad(&mut app);
    to_move(&mut app);
    let start = column(&app);
    // The key goes down and up before the frame that reads it.
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start - 1, "the key's tap");
    run_ticks(&mut app, 1);
    // So does a pad button.
    for value in [1.0, 0.0] {
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::DPadRight,
                value,
            )));
    }
    run_ticks(&mut app, 1);
    assert_eq!(column(&app), start, "the pad's tap");
    // Each tap counted once: nothing more moves.
    run_ticks(&mut app, 30);
    assert_eq!(column(&app), start);
}

#[test]
fn held_keys_keep_their_tick_counts_at_30_hz() {
    // About two Ticks a frame: every Tick run in a frame sees what is held
    // at that frame, as in Legacy's catch-up; a tap inside one frame counts
    // on that frame's first Tick only.
    let (mut app, _data) = offline(33);
    play(&mut app);
    to_move(&mut app);
    let mut expected = the_match(&app).clone();
    let mut frame = |app: &mut App, first: Buttons, rest: Buttons| {
        let before = tick(app);
        app.update();
        for t in before..tick(app) {
            let held = if t == before { first } else { rest };
            expected.tick(TickInput::new().hold(0, held));
        }
    };
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    for _ in 0..6 {
        frame(&mut app, Buttons::LEFT, Buttons::LEFT);
    }
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    frame(&mut app, Buttons::NONE, Buttons::NONE);
    key(&mut app, KeyCode::ArrowRight, ButtonState::Pressed);
    key(&mut app, KeyCode::ArrowRight, ButtonState::Released);
    frame(&mut app, Buttons::RIGHT, Buttons::NONE);
    for _ in 0..3 {
        frame(&mut app, Buttons::NONE, Buttons::NONE);
    }
    assert_eq!(the_match(&app), &expected);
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
fn the_pad_presses_a_and_b_on_south_and_east() {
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
    press(&mut app, GamepadButton::South, true);
    run_ticks(&mut app, 1);
    assert_eq!(rotation(&app), 1, "A turns clockwise");
    press(&mut app, GamepadButton::South, false);
    run_ticks(&mut app, 1);
    press(&mut app, GamepadButton::East, true);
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
    let index = OfflineRules::ALL
        .iter()
        .position(|r| *r == OfflineRules::Endless)
        .unwrap();
    pick::<RulesSelect>(app, index);
    assert_eq!(
        app.world().resource::<OfflineSetup>().rules,
        OfflineRules::Endless
    );
}

#[test]
fn start_gives_up_a_solo_endless_game_and_rematch_plays_again() {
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
    wait_for_end_menu(&mut app);
    let finished = tick(&app);
    key(&mut app, KeyCode::KeyX, ButtonState::Pressed);
    update_until(&mut app, "a new game", |app| tick(app) < finished);
    key(&mut app, KeyCode::KeyX, ButtonState::Released);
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
    let display = |app: &App| app.world().get::<Node>(lose).unwrap().display;
    assert_eq!(
        display(&app),
        Display::None,
        "not yet: the field falls first"
    );
    // The lose art shows 60 Ticks into the loss (`Player::drawLose`).
    update_until(&mut app, "60 Ticks of losing", |app| {
        the_match(app).view().seat(0).lose_timer() > 60
    });
    app.update();
    assert_eq!(display(&app), Display::Flex, "the lose art shows");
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
            ..default()
        },
        ..default()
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
    // The falling pair, the death cross, and in the holder the pair just
    // dealt, about to rise out, and the next pair, small (the one after is
    // still below the holder).
    assert_eq!(tiles.len(), 2 + 1 + 2 + 2, "{tiles:?}");
}

#[test]
fn offline_setup_then_character_select_then_a_match_against_a_cpu_to_its_result() {
    let (mut app, _data) = offline(16);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    // The grid slides in: nobody moves before Tick 40 or picks before 80.
    tap(&mut app, KeyCode::ArrowRight);
    assert_eq!(select(&app).pickers()[0].cell, 0);
    select_ticks(&mut app, 81);
    // You pick Schezo (one right of Arle), then pick Rulue for CPU 1.
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::KeyX);
    assert_eq!(select(&app).choosing(), Some(1));
    // CPU 1's cursor starts on cell 1 (Schezo); one more to the right.
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::KeyX);
    assert_eq!(select(&app).picks(), Some(vec![19, 17]));
    let play = find::<SelectPlay>(&mut app);
    activate(&mut app, play);
    update_until(&mut app, "the game", |app| {
        view(app) == Some(OfflineView::Game)
    });
    assert_eq!(the_match(&app).view().seat_count(), 2);
    assert_eq!(app.world().resource::<OfflineGame>().characters(), [19, 17]);
    // The CPU steers Seat 1 on its own; the player holds Down, so the
    // pieces stack in the spawn column until the player tops out and the
    // CPU wins.
    key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
    update_until(&mut app, "the result", |app| {
        the_match(app).view().seat(1).won()
    });
    assert!(the_match(&app).view().seat(1).turns() >= 3);
    assert!(the_match(&app).view().seat(0).lost());
    assert!(app.world().resource::<OfflineGame>().is_over());
    let strings = ui_strings(&mut app);
    assert!(
        strings.iter().any(|s| s.ends_with("game over")),
        "{strings:?}"
    );
}

#[test]
fn b_undoes_the_last_pick_and_backs_out_when_nothing_is_picked() {
    let (mut app, _data) = offline(16);
    set_players(&mut app, 3);
    choose_characters(&mut app);
    select_ticks(&mut app, 81);
    tap(&mut app, KeyCode::KeyX);
    tap(&mut app, KeyCode::KeyX);
    assert_eq!(select(&app).choosing(), Some(2));
    tap(&mut app, KeyCode::KeyZ);
    assert_eq!(select(&app).choosing(), Some(1), "CPU 1's pick undone");
    let undo = find::<SelectUndo>(&mut app);
    activate(&mut app, undo);
    assert_eq!(select(&app).choosing(), Some(0), "your pick undone");
    key(&mut app, KeyCode::KeyZ, ButtonState::Pressed);
    update_until(&mut app, "the setup", |app| {
        view(app) == Some(OfflineView::Setup)
    });
}

/// Where each name banner sits, in arena units (left, bottom).
fn banners(app: &mut App) -> Vec<(f32, f32)> {
    use puyovs_client::ui::arena::ArenaRect;
    let mut q = app.world_mut().query::<(&NameBanner, &ArenaRect, &Node)>();
    let mut out: Vec<_> = q
        .iter(app.world())
        .filter(|(_, _, n)| n.display != Display::None)
        .map(|(b, r, _)| (b.0, r.0.center().x, r.0.max.y))
        .collect();
    out.sort_by_key(|(i, _, _)| *i);
    out.into_iter().map(|(_, x, y)| (x, y)).collect()
}

fn portraits_shown(app: &mut App) -> usize {
    let mut q = app.world_mut().query_filtered::<&Node, With<Portrait>>();
    q.iter(app.world())
        .filter(|n| n.display != Display::None)
        .count()
}

#[test]
fn up_to_four_players_get_portraits_and_more_get_a_grid_of_name_banners() {
    let (mut app, _data) = offline(16);
    set_players(&mut app, 4);
    choose_characters(&mut app);
    select_ticks(&mut app, 170);
    assert_eq!(portraits_shown(&mut app), 4);
    // One row along the bottom edge, at half size: centres 80, 240, ...
    let b = banners(&mut app);
    assert_eq!(b.len(), 4);
    for (i, (x, bottom)) in b.iter().enumerate() {
        assert!((x - (80.0 + 160.0 * i as f32)).abs() < 0.5, "{b:?}");
        assert!((bottom - 480.0).abs() < 1.0, "{b:?}");
    }
    let back = find::<SelectUndo>(&mut app);
    activate(&mut app, back);
    update_until(&mut app, "the setup", |app| {
        view(app) == Some(OfflineView::Setup)
    });

    set_players(&mut app, 6);
    choose_characters(&mut app);
    select_ticks(&mut app, 170);
    assert_eq!(portraits_shown(&mut app), 0);
    // 3 columns at scale 2/3, rows 128 × 2/3 apart from the bottom edge.
    let b = banners(&mut app);
    assert_eq!(b.len(), 6);
    for (i, (x, bottom)) in b.iter().enumerate() {
        let (col, row) = ((i % 3) as f32, (i / 3) as f32);
        let expected = (
            640.0 / 6.0 * (2.0 * col + 1.0),
            480.0 - row * 128.0 * 2.0 / 3.0,
        );
        assert!((x - expected.0).abs() < 0.5, "{i}: {b:?}");
        assert!((bottom - expected.1).abs() < 1.0, "{i}: {b:?}");
    }
}

#[test]
fn slots_without_a_skin_show_a_silhouette_and_the_slot_name() {
    let (mut app, _data) = offline(16);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    select_ticks(&mut app, 170);
    // No character skins ship: each portrait is the placeholder silhouette,
    // and the banners name the slots under the cursors (Arle, Schezo).
    assert_eq!(portraits_shown(&mut app), 2);
    let banner_texts: Vec<String> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<NameBanner>>();
        let banners: Vec<Entity> = q.iter(app.world()).collect();
        banners
            .into_iter()
            .flat_map(|e| texts_under(&mut app, e))
            .collect()
    };
    assert!(
        banner_texts.contains(&"Arle".to_string()),
        "{banner_texts:?}"
    );
    assert!(
        banner_texts.contains(&"Schezo".to_string()),
        "{banner_texts:?}"
    );
    let mut q = app.world_mut().query::<(&CellLabel, &Text)>();
    let labels: Vec<String> = q.iter(app.world()).map(|(_, t)| t.0.clone()).collect();
    assert_eq!(labels.len(), 24);
    assert!(
        labels.contains(&"Sch".to_string()),
        "grid cells name their slots: {labels:?}"
    );
}

/// Presses and lets go of `code` over two frames.
fn press_key(app: &mut App, code: KeyCode) {
    key(app, code, ButtonState::Pressed);
    app.update();
    key(app, code, ButtonState::Released);
    app.update();
}

#[test]
fn the_setup_form_is_played_with_the_game_buttons() {
    // Up and Down move between Rules, Players, Colours and "Choose
    // characters"; Left and Right change a choice; A on "Choose
    // characters", or Start anywhere, goes on to character select. The
    // keyboard's bindings and any gamepad drive it alike.
    let (mut app, _data) = offline(16);
    press_key(&mut app, KeyCode::ArrowRight);
    press_key(&mut app, KeyCode::ArrowRight);
    assert_eq!(
        app.world().resource::<OfflineSetup>().rules,
        OfflineRules::ALL[2]
    );
    press_key(&mut app, KeyCode::ArrowDown);
    press_key(&mut app, KeyCode::ArrowLeft);
    assert_eq!(app.world().resource::<OfflineSetup>().players, 1);
    let pad = spawn_pad(&mut app);
    for button in [GamepadButton::DPadDown, GamepadButton::DPadDown] {
        set_pad_button(&mut app, pad, button, true);
        set_pad_button(&mut app, pad, button, false);
    }
    set_pad_button(&mut app, pad, GamepadButton::South, true);
    app.update();
    assert_eq!(view(&app), Some(OfflineView::Select));
}

#[test]
fn a_pads_select_pauses_through_the_raw_gamepad_events() {
    // What bevy_gilrs writes for a Switch Pro's minus (gilrs Select).
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let (mut app, _data) = offline(16);
    play(&mut app);
    let pad = spawn_pad(&mut app);
    run_ticks(&mut app, 5);
    for value in [1.0, 0.0] {
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::Select,
                value,
            )));
        app.update();
    }
    assert!(app.world().resource::<OfflineGame>().paused);
}

#[test]
fn b_quits_a_paused_game() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    press_key(&mut app, KeyCode::Escape);
    assert!(app.world().resource::<OfflineGame>().paused);
    press_key(&mut app, KeyCode::KeyZ);
    app.update();
    assert_eq!(view(&app), Some(OfflineView::Setup));
}

/// Picks `rules` on the form and plays it alone.
fn play_rules(app: &mut App, rules: OfflineRules) {
    let index = OfflineRules::ALL.iter().position(|r| *r == rules).unwrap();
    pick::<RulesSelect>(app, index);
    play(app);
}

#[test]
fn each_fever_mode_starts_from_the_setup_and_shows_its_fever() {
    use puyovs_client::ui::arena::{FeverBack, GaugeLight};
    use puyovs_core::game::RuleSetKind;
    for (rules, kind, starts_in_fever) in [
        (OfflineRules::Fever, RuleSetKind::OfflineFever, false),
        (OfflineRules::EndlessFever, RuleSetKind::EndlessFever, true),
        (OfflineRules::NonStopFever, RuleSetKind::NonStopFever, true),
    ] {
        let (mut app, _data) = offline(16);
        play_rules(&mut app, rules);
        assert_eq!(the_match(&app).view().rule_set(), kind);
        to_move(&mut app);
        app.update();
        // The gauge shows in every Fever mode.
        let mut q = app.world_mut().query::<(&GaugeLight, &Node)>();
        let lit = q
            .iter(app.world())
            .filter(|(l, n)| l.seat == 0 && n.display != Display::None)
            .count();
        assert_eq!(lit, 14, "{rules:?}: 7 lights and their glows");
        // The Endless modes start in fever: the field has turned over to
        // the fever background.
        let mut q = app.world_mut().query::<(&FeverBack, &Node)>();
        let back = q.iter(app.world()).any(|(_, n)| n.display != Display::None);
        assert_eq!(back, starts_in_fever, "{rules:?}");
        assert_eq!(
            the_match(&app).view().seat(0).fever().active,
            starts_in_fever
        );
    }
}

/// The falling piece's sprites as drawn on Seat 0's field (the visible
/// children of the field other than the death crosses and fever back).
fn drawn_piece(app: &mut App) -> Vec<Rect> {
    use puyovs_client::ui::arena::{ArenaRect, FeverBack, FieldNode};
    let mut fields = app.world_mut().query::<(&FieldNode, &Children)>();
    let children: Vec<Entity> = fields
        .iter(app.world())
        .filter(|(f, _)| f.0 == 0)
        .flat_map(|(_, c)| c.iter())
        .collect();
    let mut q = app
        .world_mut()
        .query_filtered::<(&ArenaRect, &Node), (Without<DeathCross>, Without<FeverBack>)>();
    children
        .into_iter()
        .filter_map(|e| q.get(app.world(), e).ok())
        .filter(|(_, n)| n.display != Display::None)
        .map(|(r, _)| r.0)
        .collect()
}

#[test]
fn the_falling_piece_is_drawn_where_the_current_tick_puts_it() {
    // Legacy draws right after each Tick (`renderGame` after `playGame`):
    // the picture is the Tick just played, the same on every frame until
    // the next one.
    let (mut app, _data) = offline(16);
    play(&mut app);
    to_move(&mut app);
    // Four frames a Tick from here on.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(4)));
    let start = column(&app);
    assert_eq!(start, 2);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    update_until(&mut app, "the move", |app| column(app) == start - 1);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    // The sprite follows the column half a column a Tick, starting the Tick
    // after the move (`moveSpriteX` runs before the controls): column 2's
    // centre is 81 px into the field, column 1's 51.
    for centre in [66.0, 51.0] {
        let t = tick(&app);
        update_until(&mut app, "a Tick", |app| tick(app) > t);
        let first = drawn_piece(&mut app);
        assert_eq!(first.len(), 2, "{first:?}");
        for r in &first {
            assert_eq!(r.center().x, centre, "{first:?}");
        }
        let t = tick(&app);
        while {
            app.update();
            tick(&app) == t
        } {
            assert_eq!(drawn_piece(&mut app), first, "the same until the next Tick");
        }
    }
}

/// The READY or GO sprite's place, if it is shown.
fn ready_go_shown(app: &mut App, which: ReadyGoSprite) -> Option<Rect> {
    let mut q = app
        .world_mut()
        .query::<(&ReadyGoSprite, &Node, &ArenaRect)>();
    q.iter(app.world())
        .find(|(s, n, _)| **s == which && n.display != Display::None)
        .map(|(_, _, r)| r.0)
}

/// Legacy draws READY / GO at the arena's centre over everything
/// (`Game.cpp:723-725`), so it hides the bottom of the next holders. Ours
/// plays the same animation in the same place, over the fields, but every
/// next holder (with its pairs) is drawn above it, in every layout.
#[test]
fn ready_go_plays_at_the_round_start_but_never_over_a_next_holder() {
    for players in [1u8, 2, 4] {
        let (mut app, _data) = offline(16);
        set_players(&mut app, players);
        choose_characters(&mut app);
        pick_all_and_play(&mut app);
        let n = 60 - tick(&app).min(60);
        run_ticks(&mut app, n);
        app.update();
        let t = tick(&app);
        let expected = ready_go::ready_rect(&ready_go::at_tick(t).unwrap().ready);
        let ready = ready_go_shown(&mut app, ReadyGoSprite::Ready).expect("READY shows");
        assert!(
            (ready.min - expected.min).length() < 1e-3
                && (ready.max - expected.max).length() < 1e-3,
            "{players}P: READY at {ready:?}, Legacy {expected:?}"
        );
        // The holders: READY overlaps the local one as in Legacy...
        let mut q = app.world_mut().query::<(Entity, &NextHolder, &ArenaRect)>();
        let holders: Vec<(Entity, Rect)> = q.iter(app.world()).map(|(e, _, r)| (e, r.0)).collect();
        assert_eq!(holders.len(), usize::from(players));
        assert!(
            holders.iter().any(|(_, r)| !r.intersect(ready).is_empty()),
            "{players}P: READY reaches a holder"
        );
        // ...but every holder is drawn after (above) both sprites.
        let stack = app.world().resource::<bevy::ui::UiStack>().uinodes.clone();
        let at = |e: Entity| stack.iter().position(|x| *x == e).expect("in the stack");
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<ReadyGoSprite>>();
        let sprites: Vec<Entity> = q.iter(app.world()).collect();
        assert_eq!(sprites.len(), 2);
        for (holder, _) in &holders {
            for sprite in &sprites {
                assert!(
                    at(*holder) > at(*sprite),
                    "{players}P: a holder under READY/GO"
                );
            }
        }
        // GO from Tick 101; all gone after Tick 180.
        let n = 115 - tick(&app);
        run_ticks(&mut app, n);
        app.update();
        assert!(ready_go_shown(&mut app, ReadyGoSprite::Ready).is_none());
        assert!(
            ready_go_shown(&mut app, ReadyGoSprite::Go).is_some(),
            "GO shows"
        );
        let n = 181 - tick(&app);
        run_ticks(&mut app, n);
        app.update();
        assert!(
            ready_go_shown(&mut app, ReadyGoSprite::Go).is_none(),
            "over"
        );
    }
}

/// Whether the in-field end menu shows.
fn end_menu_shown(app: &mut App) -> bool {
    let mut q = app
        .world_mut()
        .query_filtered::<&Node, With<EndMenuPanel>>();
    q.iter(app.world()).any(|n| n.display != Display::None)
}

/// Runs Ticks until the end menu opens.
fn wait_for_end_menu(app: &mut App) {
    update_until(app, "the end menu", |app| {
        app.world().resource::<OfflineGame>().end_menu.is_some()
    });
    app.update();
    assert!(end_menu_shown(app));
}

/// Presses and lets go of `code` over two Match Ticks.
fn press_in_game(app: &mut App, code: KeyCode) {
    key(app, code, ButtonState::Pressed);
    run_ticks(app, 1);
    key(app, code, ButtonState::Released);
    run_ticks(app, 1);
}

/// Tops out a solo Tsu game by holding Down, and returns the Tick on
/// which every Seat was done.
fn top_out(app: &mut App) -> u32 {
    key(app, KeyCode::ArrowDown, ButtonState::Pressed);
    update_until(app, "the top-out", |app| {
        app.world().resource::<OfflineGame>().settled_at.is_some()
    });
    key(app, KeyCode::ArrowDown, ButtonState::Released);
    app.world().resource::<OfflineGame>().settled_at.unwrap()
}

/// Legacy's end menu (`Menu.cpp`, opened by `Game::checkEnd`,
/// `Game.cpp:912-915`): 120 Ticks after the round is over, the local
/// field dims (black at half opacity, `Menu.cpp:12-16`) and Rematch,
/// Select Character and Quit show in it, centred at x 96 of the field,
/// y 108, 148, 188 (`Menu.cpp:56-57`: `offsetY + centerY / 2 - 60 +
/// 40 i`). Start does nothing there; A on Rematch plays the same game
/// again at once (`Menu.cpp:94-100`).
#[test]
fn the_end_menu_opens_in_the_field_120_ticks_after_the_round_and_rematch_plays_again() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    let characters = app.world().resource::<OfflineGame>().characters().to_vec();
    let settled = top_out(&mut app);
    let n = settled + 118 - tick(&app);
    run_ticks(&mut app, n);
    assert!(!end_menu_shown(&mut app), "not on the 119th Tick");
    run_ticks(&mut app, 1);
    assert!(end_menu_shown(&mut app), "on the 120th Tick");
    let mut q = app.world_mut().query::<(&EndMenuPanel, &ArenaRect)>();
    let (_, panel) = q.single(app.world()).unwrap();
    assert_eq!(
        panel.0,
        Rect::new(48.0, 84.0, 240.0, 420.0),
        "the local field"
    );
    let mut q = app.world_mut().query::<(&EndMenuEntry, &ArenaRect)>();
    let mut entries: Vec<(usize, Vec2, f32)> = q
        .iter(app.world())
        .map(|(e, r)| (e.0, r.0.center(), r.0.width()))
        .collect();
    entries.sort_by_key(|e| e.0);
    let centres: Vec<Vec2> = entries.iter().map(|e| e.1).collect();
    assert_eq!(
        centres,
        [vec2(96.0, 108.0), vec2(96.0, 148.0), vec2(96.0, 188.0)]
    );
    let widths: Vec<f32> = entries.iter().map(|e| e.2).collect();
    assert_eq!(widths, [200.0, 160.0, 160.0], "Rematch selected");
    // Start: nothing.
    let finished = tick(&app);
    press_in_game(&mut app, KeyCode::Enter);
    run_ticks(&mut app, 5);
    assert!(tick(&app) > finished && end_menu_shown(&mut app));
    // A on Rematch: the same game again.
    let finished = tick(&app);
    key(&mut app, KeyCode::KeyX, ButtonState::Pressed);
    update_until(&mut app, "a new game", |app| tick(app) < finished);
    key(&mut app, KeyCode::KeyX, ButtonState::Released);
    app.update();
    assert!(!end_menu_shown(&mut app));
    let game = app.world().resource::<OfflineGame>();
    assert!(!game.is_over());
    assert_eq!(game.characters(), characters);
    run_ticks(&mut app, 200);
    assert!(!the_match(&app).view().seat(0).lost());
}

/// Select Character (`Menu.cpp:142-145`) goes back to character select;
/// played here with a pad: D-pad Down, then A on South.
#[test]
fn select_character_on_the_end_menu_goes_to_character_select() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    top_out(&mut app);
    wait_for_end_menu(&mut app);
    let pad = spawn_pad(&mut app);
    set_pad_button(&mut app, pad, GamepadButton::DPadDown, true);
    run_ticks(&mut app, 1);
    set_pad_button(&mut app, pad, GamepadButton::DPadDown, false);
    run_ticks(&mut app, 1);
    set_pad_button(&mut app, pad, GamepadButton::South, true);
    update_until(&mut app, "character select", |app| {
        view(app) == Some(OfflineView::Select)
    });
    assert!(app.world().get_resource::<OfflineGame>().is_none());
}

/// Quit (`Menu.cpp:146-152` closes Legacy's game window) returns to the
/// setup form the game came from.
#[test]
fn quit_on_the_end_menu_returns_to_the_setup() {
    let (mut app, _data) = offline(16);
    play(&mut app);
    top_out(&mut app);
    wait_for_end_menu(&mut app);
    press_in_game(&mut app, KeyCode::ArrowDown);
    press_in_game(&mut app, KeyCode::ArrowDown);
    key(&mut app, KeyCode::KeyX, ButtonState::Pressed);
    update_until(&mut app, "the setup", |app| {
        view(app) == Some(OfflineView::Setup)
    });
}

/// Centres of the shown light sprites of `part`'s kind.
fn light_sprites(
    app: &mut App,
    part: fn(&puyovs_client::ui::arena::LightPart) -> bool,
) -> Vec<(Vec2, f32)> {
    use puyovs_client::ui::arena::{ArenaRect, LightSprite};
    let mut q = app
        .world_mut()
        .query::<(&LightSprite, &ArenaRect, &Node, &UiTransform)>();
    q.iter(app.world())
        .filter(|(s, _, n, _)| part(&s.1) && n.display != Display::None)
        .map(|(_, r, _, t)| (r.0.center(), t.rotation.as_degrees()))
        .collect()
}

/// Two CPUs playing Tsu seed 11 (the attack of `tests/light.rs`), stepped
/// Tick by Tick outside the app, so that nothing hangs on host speed.
struct CpuGame {
    arena: ArenaMatch,
    cpus: Vec<puyovs_client::cpu::Cpu>,
}

impl CpuGame {
    fn new() -> Self {
        use puyovs_core::game::{RoomOptions, RuleSetKind};
        Self::with(RuleSetKind::Tsu, 11, RoomOptions::default())
    }

    fn with(
        rule_set: puyovs_core::game::RuleSetKind,
        seed: u32,
        options: puyovs_core::game::RoomOptions,
    ) -> Self {
        use puyovs_core::game::{MatchSetup, SeatSetup};
        Self {
            arena: ArenaMatch::new(Match::new(MatchSetup {
                rule_set,
                options,
                seed,
                seats: vec![SeatSetup::local(), SeatSetup::local()],
            })),
            cpus: vec![
                puyovs_client::cpu::Cpu::new(1, &options),
                puyovs_client::cpu::Cpu::new(2, &options),
            ],
        }
    }

    /// Ticks until `done` holds for the lights, at most `limit` Ticks.
    fn until(&mut self, limit: u32, done: impl Fn(&[puyovs_client::show::Light]) -> bool) {
        for _ in 0..limit {
            if done(self.arena.lights()) {
                return;
            }
            self.step();
        }
        panic!("never happened in {limit} Ticks");
    }

    /// One Tick, the CPUs steering.
    fn step(&mut self) -> puyovs_core::game::TickOutput {
        let mut input = TickInput::new();
        for (seat, cpu) in self.cpus.iter_mut().enumerate() {
            input = input.hold(seat, cpu.buttons(self.arena.current().view().seat(seat)));
        }
        self.arena.tick(input)
    }

    /// Ticks until `done` holds for the Match, at most `limit` Ticks.
    fn until_match(&mut self, limit: u32, done: impl Fn(&Match) -> bool) {
        for _ in 0..limit {
            if done(self.arena.current()) {
                return;
            }
            self.step();
        }
        panic!("never happened in {limit} Ticks");
    }

    /// Shows the Match as it is now in the app's arena, and draws it (a
    /// second frame for light sprites spawned on the first).
    fn show_in(&self, app: &mut App) {
        app.insert_resource(self.arena.clone());
        app.update();
        app.update();
    }
}

#[test]
fn the_arena_draws_the_cpus_attack_light_and_its_hit_star() {
    use puyovs_client::ui::arena::{LightPart, SeatLayout};
    let (mut app, _data) = offline(16);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    pick_all_and_play(&mut app);
    // From here the app plays no Tick: the test steps the Match itself.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    let mut game = CpuGame::new();
    let flying = |l: &puyovs_client::show::Light| l.timer > 40.0 && l.timer < 60.0;
    game.until(20_000, |lights| lights.iter().any(flying));
    game.show_in(&mut app);
    let lights = game.arena.lights().to_vec();
    let path = |i: usize| {
        let l = lights[i];
        let (from, to) = (SeatLayout::of(l.from, 2), SeatLayout::of(l.to, 2));
        l.path((from.field, from.scale, from.local), (to.field, to.scale))
    };
    let i = lights.iter().position(flying).unwrap();
    let head = lights[i].head(&path(i)).unwrap();
    let heads = light_sprites(&mut app, |p| *p == LightPart::Head);
    assert!(
        heads.iter().any(|(c, _)| c.distance(head) < 0.01),
        "{heads:?} vs {head}"
    );
    let tails: usize = (0..lights.len())
        .map(|i| lights[i].tail(&path(i)).len())
        .sum();
    assert_eq!(
        light_sprites(&mut app, |p| matches!(p, LightPart::Tail(_))).len(),
        tails
    );
    // Once it lands: the star, twice, turned both ways at the tray.
    let end = path(i).end;
    let same = |l: &puyovs_client::show::Light| {
        (l.from, l.to, l.cell) == (lights[i].from, lights[i].to, lights[i].cell)
    };
    game.until(100, |lights| {
        lights.iter().any(|l| same(l) && l.timer > 120.0)
    });
    game.show_in(&mut app);
    let angle = game
        .arena
        .lights()
        .iter()
        .find(|l| same(l))
        .unwrap()
        .hit()
        .unwrap()
        .angle;
    let stars = light_sprites(&mut app, |p| matches!(p, LightPart::Hit(_)));
    let at_end: Vec<_> = stars
        .iter()
        .filter(|(c, a)| c.distance(end) < 0.01 && (a.abs() - angle).abs() < 1e-3)
        .collect();
    assert_eq!(at_end.len(), 2, "{stars:?} vs {end}, {angle}");
    assert!((at_end[0].1 + at_end[1].1).abs() < 1e-3 && angle > 1.0);
}

/// The winner's pair stays drawn where it stopped (`MovePuyo::m_visible`
/// is cleared only by placing the pair, `Field.cpp:676`, or a reset,
/// `Player.cpp:219`; it only moves in MOVE, `MovePuyo.cpp:395, 431, 489`).
/// The Match is stepped Tick by Tick outside the app.
#[test]
fn the_winners_pair_stays_drawn_frozen_after_the_win() {
    use puyovs_core::game::{MatchSetup, RoomOptions, RuleSetKind, SeatSetup};
    let (mut app, _data) = offline(16);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    pick_all_and_play(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    let mut arena = ArenaMatch::new(Match::new(MatchSetup {
        rule_set: RuleSetKind::OfflineTsu,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup::local(), SeatSetup::local()],
    }));
    let show = |app: &mut App, arena: &ArenaMatch| {
        app.insert_resource(arena.clone());
        app.update();
        drawn_piece(app)
    };
    while arena.current().view().seat(0).phase() != Phase::Move {
        arena.tick(TickInput::new());
    }
    arena.tick(TickInput::new().hold(0, Buttons::RIGHT));
    for _ in 0..10 {
        arena.tick(TickInput::new());
    }
    arena.tick(TickInput::new().give_up(1));
    let mut steered = show(&mut app, &arena);
    while arena.current().view().seat(0).piece().is_some() {
        steered = show(&mut app, &arena);
        arena.tick(TickInput::new());
    }
    assert!(arena.current().view().seat(0).won());
    // The win's Tick still steered it: at most a Tick's fall further down.
    let frozen = show(&mut app, &arena);
    assert_eq!(steered.len(), 2, "{steered:?}");
    assert_eq!(frozen.len(), 2, "{frozen:?}");
    for (f, s) in frozen.iter().zip(&steered) {
        assert_eq!(f.min.x, s.min.x);
        assert!(f.min.y >= s.min.y && f.min.y - s.min.y < 2.0, "{f:?} {s:?}");
    }
    for _ in 0..60 {
        arena.tick(TickInput::new());
        assert_eq!(show(&mut app, &arena), frozen);
    }
}

/// A tray as drawn: the garbage each shown sprite stands for (read back
/// from its tile, or from the placeholder circle's size without a skin,
/// net of its bounce), each one's scale and centre (Seat units, from the
/// field's corner), and whether it is darkened.
#[derive(Debug, Clone, PartialEq)]
struct DrawnTray {
    values: Vec<i32>,
    scales: Vec<f32>,
    centres: Vec<Vec2>,
    dark: bool,
}

impl DrawnTray {
    /// Where the first sprite's 32 px cell is.
    fn at(&self) -> Option<Vec2> {
        self.centres.first().map(|c| *c - Vec2::splat(16.0))
    }

    /// Its sprites are what a tray of `amount` shows, as far as drawn yet.
    fn shows_part_of(&self, amount: i32) -> bool {
        let all: Vec<i32> = puyovs_client::ui::arena::tray_tiles(amount.max(0))
            .iter()
            .map(|t| t.0)
            .collect();
        all.starts_with(&self.values)
    }
}

fn drawn_tray(app: &mut App, seat: usize, tray: puyovs_client::ui::arena::TrayKind) -> DrawnTray {
    use puyovs_client::ui::arena::{SeatLayout, TrayKind, TraySprite, tray_tiles};
    let l = SeatLayout::of(seat, 2);
    let bounce = app.world().resource::<ArenaMatch>().trays(seat);
    let bounce = match tray {
        TrayKind::Normal => bounce.normal,
        TrayKind::Fever => bounce.fever,
    };
    let mut q = app
        .world_mut()
        .query::<(&TraySprite, &ArenaRect, &Node, &ImageNode, &BackgroundColor)>();
    let mut shown: Vec<_> = q
        .iter(app.world())
        .filter(|(t, _, n, _, _)| t.seat == seat && t.tray == tray && n.display != Display::None)
        .map(|(t, r, _, i, f)| (t.index, *r, i.rect, i.color, f.0))
        .collect();
    shown.sort_by_key(|s| s.0);
    let scales: Vec<f32> = shown
        .iter()
        .map(|&(i, ..)| bounce.sprite(i).expect("drawn while hidden"))
        .collect();
    let values: Vec<i32> = shown
        .iter()
        .zip(&scales)
        .map(|(&(_, r, tile, _, _), scale)| {
            // An enlarged sheet sprite samples just inside its tile.
            let tile = tile.map(|t: Rect| Rect::from_corners(t.min.round(), t.max.round()));
            let by_tile = [720, 360, 180, 30, 6, 1]
                .into_iter()
                .find(|&v| tile.is_some() && Some(tray_tiles(v)[0].1) == tile);
            by_tile.unwrap_or_else(|| match (r.0.width() / l.scale / scale).round() as i32 {
                30 => 720,
                28 => 360,
                26 => 180,
                22 => 30,
                16 => 6,
                _ => 1,
            })
        })
        .collect();
    let centres = shown
        .iter()
        .map(|&(_, r, _, _, _)| (r.0.center() - l.field) / l.scale)
        .collect();
    let dark = shown.first().is_some_and(|&(_, _, _, image, fill)| {
        image.to_srgba().red < 0.9 && (fill == Color::NONE || fill.to_srgba().red < 0.8)
    });
    DrawnTray {
        values,
        scales,
        centres,
        dark,
    }
}

/// Draws `arena` in the app's arena (a second frame for sprites spawned on
/// the first).
fn show_arena(app: &mut App, arena: &ArenaMatch) {
    app.insert_resource(arena.clone());
    app.update();
    app.update();
}

/// An app in an offline game that plays no Tick itself: the test steps
/// the Match.
fn stepped_arena() -> (App, tempfile::TempDir) {
    let (mut app, data) = offline(16);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    pick_all_and_play(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    (app, data)
}

/// Legacy's offline Tsu: a link's garbage reaches the other Seat's tray
/// when its GARBAGE Phase ends (`Player::endGarbage`,
/// `Player.cpp:1614-1615`: its 21st Tick, the light a Tick short of
/// landing), not when it pops. The change starts the tray's bounce over
/// (`NuisanceTray::update`): nothing is drawn, then sprite `i` springs in
/// 5 + 2i Ticks later when the attacker plays before the tray's Seat in
/// Legacy's Tick (Seat 0 on Seat 1), 6 + 2i when after
/// (`Player.cpp:645-647`). The tray empties in the Tick the garbage falls
/// (`Field.cpp:1499-1502`), starting over again. No fever tray shows.
#[test]
fn a_tsu_tray_fills_as_the_attack_lands_and_springs_in() {
    use puyovs_client::ui::arena::TrayKind::{Fever, Normal};
    use puyovs_core::game::{Event, RoomOptions, RuleSetKind};
    let (mut app, _data) = stepped_arena();
    let mut game = CpuGame::with(RuleSetKind::OfflineTsu, 11, RoomOptions::default());
    let queued = |m: &Match, seat: usize| {
        let g = m.view().seat(seat).garbage();
        g.incoming + g.ready
    };
    let mut checked = [false; 2];
    while !(checked[0] && checked[1]) {
        let (attacker, amount, before) = loop {
            let before = game.arena.clone();
            let out = game.step();
            let sent = out.events.iter().find_map(|e| match e {
                Event::AttackSent { seat, amount, .. } if *amount > 0 => Some((*seat, *amount)),
                _ => None,
            });
            if let Some((seat, amount)) = sent {
                break (seat, amount, before);
            }
            assert!(game.arena.current().view().tick() < 40_000, "no attack");
        };
        let target = 1 - attacker;
        show_arena(&mut app, &before);
        let was = drawn_tray(&mut app, target, Normal);
        // The link pops: the tray does not change.
        game.show_in(&mut app);
        assert_eq!(drawn_tray(&mut app, target, Normal).values, was.values);
        assert!(drawn_tray(&mut app, target, Fever).values.is_empty());
        for _ in 0..19 {
            game.step();
        }
        assert_eq!(
            queued(game.arena.current(), target),
            queued(before.current(), target)
        );
        // The 21st Tick: the attack is on the tray, which starts over.
        game.step();
        let total = queued(game.arena.current(), target);
        if total != queued(before.current(), target) + amount {
            continue; // Something else changed the tray meanwhile.
        }
        game.show_in(&mut app);
        assert!(drawn_tray(&mut app, target, Normal).values.is_empty());
        let first = if attacker < target { 5 } else { 6 };
        let mut drawn = Vec::new();
        for _ in 1..=first + 2 {
            game.step();
            game.show_in(&mut app);
            drawn.push(drawn_tray(&mut app, target, Normal));
        }
        if queued(game.arena.current(), target) != total {
            continue;
        }
        let k = first as usize;
        assert!(drawn[k - 2].values.is_empty(), "{drawn:?}");
        assert_eq!(drawn[k - 1].values.len(), 1, "{drawn:?}");
        let t = drawn[k - 1].clone();
        assert!(t.shows_part_of(total) && !t.dark, "{t:?}");
        assert_eq!(t.centres[0], vec2(16.0, -32.0));
        // Sprite 0's timer is 7.5: the spring's first drawn size.
        let spring = (-(-7.5f32 / 30.0).exp() * (7.5f32 * 7.0 - 45.0).to_radians().cos() + 1.0)
            + (-7.5f32 * 0.5).exp();
        assert!((t.scales[0] - spring).abs() < 1e-4, "{t:?}");
        // Two Ticks on, sprite 1 joins it, one cell along.
        if tray_tiles_len(total) > 1 {
            assert_eq!(drawn[k + 1].values.len(), 2, "{drawn:?}");
            assert_eq!(drawn[k + 1].centres[1], vec2(48.0, -32.0));
        }
        checked[attacker] = true;
    }
}

fn tray_tiles_len(amount: i32) -> usize {
    puyovs_client::ui::arena::tray_tiles(amount.max(0)).len()
}

/// Legacy's offline Endless Fever VS (`EndlessFeverVsRuleSet`, Non-stop
/// Fever here): the normal tray starts with 270 (`RuleSet.cpp:961-962`).
/// Once the field has turned into fever it moves 16 px left and up,
/// darkened (`Player.cpp:2002-2003`), without bouncing, and the fever tray,
/// in the normal tray's place and on top of it, shows the garbage sent
/// during the fever.
#[test]
fn endless_fever_vs_shows_the_fever_tray_over_the_darkened_normal_tray() {
    use puyovs_client::ui::arena::TrayKind::{Fever, Normal};
    use puyovs_core::game::{RoomOptions, RuleSetKind};
    let (mut app, _data) = stepped_arena();
    let mut game = CpuGame::with(RuleSetKind::NonStopFever, 11, RoomOptions::default());
    let phase = |m: &Match| m.view().seat(0).phase();
    game.until_match(2_000, |m| phase(m) == Phase::PrepareFever);
    game.step();
    game.show_in(&mut app);
    let turning = drawn_tray(&mut app, 0, Normal);
    assert_eq!(turning.values, vec![180, 30, 30, 30]);
    assert_eq!(
        (turning.at(), turning.dark),
        (Some(vec2(0.0, -48.0)), false)
    );
    assert!(drawn_tray(&mut app, 0, Fever).values.is_empty());
    // The last Tick of the turn into fever: still in place...
    let mut last = game.arena.clone();
    while phase(game.arena.current()) == Phase::PrepareFever {
        last = game.arena.clone();
        game.step();
    }
    show_arena(&mut app, &last);
    assert_eq!(drawn_tray(&mut app, 0, Normal).at(), Some(vec2(0.0, -48.0)));
    // ...and aside, darkened, settled, from the Tick it ends.
    game.show_in(&mut app);
    let aside = drawn_tray(&mut app, 0, Normal);
    assert_eq!(aside.values, vec![180, 30, 30, 30]);
    assert_eq!((aside.at(), aside.dark), (Some(vec2(-16.0, -64.0)), true));
    assert_eq!(aside.scales, vec![1.0; 4]);
    // Garbage sent during the fever: on the fever tray, in the normal place.
    let fever_sum = |m: &Match, s: usize| {
        let g = m.view().seat(s).fever_garbage();
        g.incoming + g.ready
    };
    game.until_match(20_000, |m| (0..2).any(|s| fever_sum(m, s) > 0));
    let seat = (0..2)
        .find(|&s| fever_sum(game.arena.current(), s) > 0)
        .unwrap();
    for _ in 0..8 {
        game.step();
    }
    game.show_in(&mut app);
    let fever = drawn_tray(&mut app, seat, Fever);
    assert!(!fever.values.is_empty(), "{fever:?}");
    assert!(
        fever.shows_part_of(fever_sum(game.arena.current(), seat)),
        "{fever:?}"
    );
    assert_eq!((fever.at(), fever.dark), (Some(vec2(0.0, -48.0)), false));
}

/// Legacy's offline Fever, a match of Legacy's own played from its buttons
/// (`tests/trays.rs` compares its trays with Legacy's on every Tick): in
/// fever the normal tray waits aside, darkened, under the fever tray; when
/// the field turns back (`Player.cpp:2170-2198`) both trays start over
/// (`updateTray` on each) and the fever tray's garbage joins the normal
/// tray, back in place, undarkened.
#[test]
fn a_fever_ends_with_the_normal_tray_back_in_place() {
    use puyovs_client::ui::arena::TrayKind::{Fever, Normal};
    use puyovs_core::game::Event;
    let trace = puyolib_oracle::Trace::parse(include_str!(
        "../../puyolib-oracle/traces/fever-offline.jsonl"
    ))
    .expect("valid trace");
    let (mut app, _data) = stepped_arena();
    let mut arena = ArenaMatch::new(Match::new(trace.setup()));
    let garbage = |arena: &ArenaMatch, seat: usize| {
        let g = arena.current().view().seat(seat).garbage();
        g.incoming + g.ready
    };
    let (mut aside_seen, mut back_seen) = (false, false);
    // The Seat whose fever ended with garbage waiting, and when.
    let mut ended = None;
    for (t, r) in trace.every_tick() {
        let out = arena.tick(r.input());
        for e in &out.events {
            if let Event::FeverEnded { seat } = *e {
                show_arena(&mut app, &arena);
                for tray in [Normal, Fever] {
                    let drawn = drawn_tray(&mut app, seat, tray);
                    assert!(drawn.values.is_empty(), "{tray:?}: {drawn:?}");
                }
                if garbage(&arena, seat) > 0 {
                    ended = Some((seat, t));
                }
            }
        }
        let in_fever = |s: &usize| {
            let s = arena.current().view().seat(*s);
            s.fever().active && s.phase() == Phase::Move
        };
        for seat in (0..2).filter(in_fever).filter(|_| t % 30 == 0) {
            show_arena(&mut app, &arena);
            let normal = drawn_tray(&mut app, seat, Normal);
            if !normal.values.is_empty() {
                assert_eq!((normal.at(), normal.dark), (Some(vec2(-16.0, -64.0)), true));
                aside_seen = true;
            }
        }
        if let Some((seat, at)) = ended
            && t == at + 7
        {
            show_arena(&mut app, &arena);
            assert!(drawn_tray(&mut app, seat, Fever).values.is_empty());
            let normal = drawn_tray(&mut app, seat, Normal);
            assert!(normal.shows_part_of(garbage(&arena, seat)), "{normal:?}");
            assert_eq!((normal.at(), normal.dark), (Some(vec2(0.0, -48.0)), false));
            back_seen = true;
        }
    }
    assert!(aside_seen && back_seen, "{aside_seen} {back_seen}");
}

/// A Seat's effect sprites as drawn, back to front: middle and size in
/// field pixels.
fn drawn_effects(app: &mut App, seat: usize) -> Vec<(Vec2, Vec2)> {
    use puyovs_client::ui::arena::{EffectSprite, SeatLayout};
    let mut roots = app.world_mut().query::<&ArenaRoot>();
    let root = roots.single(app.world()).unwrap().scale;
    let seats = the_match(app).view().seat_count();
    let unit = root * SeatLayout::of(seat, seats).scale;
    let mut q = app
        .world_mut()
        .query::<(&EffectSprite, &Visibility, &UiTransform)>();
    let mut shown: Vec<_> = q
        .iter(app.world())
        .filter(|(e, v, _)| e.seat == seat && **v != Visibility::Hidden)
        .map(|(e, _, t)| {
            let (Val::Px(x), Val::Px(y)) = (t.translation.x, t.translation.y) else {
                panic!("{t:?}");
            };
            (e.slot, vec2(x, y) / unit + 16.0, t.scale * 32.0)
        })
        .collect();
    shown.sort_by_key(|s| s.0);
    shown.into_iter().map(|(_, at, size)| (at, size)).collect()
}

fn effect_slots(app: &mut App) -> usize {
    use puyovs_client::ui::arena::EffectSprite;
    let mut q = app.world_mut().query::<&EffectSprite>();
    q.iter(app.world()).count()
}

/// Puts a sheet and the chain word's art in the app's skin.
fn with_effect_art(app: &mut App) {
    use puyovs_client::skin::{ArenaSkin, Background};
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let mut image = || Some(images.add(Image::default()));
    let skin = ArenaSkin {
        puyo: image(),
        background: Background {
            score: image(),
            chain: image(),
            ..default()
        },
        ..default()
    };
    app.insert_resource(skin);
}

fn effects_arena() -> (App, tempfile::TempDir) {
    let (mut app, data) = offline(16);
    with_effect_art(&mut app);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    pick_all_and_play(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    (app, data)
}

/// Plays to the Tick a link pops; returns its Seat.
fn to_link(game: &mut CpuGame) -> usize {
    use puyovs_core::game::Event;
    for _ in 0..40_000 {
        let out = game.step();
        if let Some(seat) = out.events.iter().find_map(|e| match e {
            Event::Popped { seat, .. } => Some(*seat),
            _ => None,
        }) {
            return seat;
        }
    }
    panic!("no link");
}

/// Popping puyos stand on their cell's bottom edge, squeezed like the
/// field's (28 / 29.85 of the height, `m_scaleYcor`), and are drawn from the
/// first frame of the pop on.
#[test]
fn popping_puyos_and_particles_are_drawn_where_the_puyos_were() {
    let (mut app, _data) = effects_arena();
    let mut game = CpuGame::new();
    let seat = to_link(&mut game);
    // One frame only: nothing may be missing on it.
    app.insert_resource(game.arena.clone());
    app.update();
    let popping = game.arena.effects(seat).field().popping.clone();
    let drawn = drawn_effects(&mut app, seat);
    assert_eq!(drawn.len(), popping.len());
    for ((at, size), p) in drawn.iter().zip(&popping) {
        let (x, y) = (p.cell.0 as f32, p.cell.1 as f32);
        assert!(size.distance(vec2(41.6, 39.0196)) < 0.01, "{size}");
        assert!((at.x - (21.0 + 30.0 * x)).abs() < 0.01, "{at}");
        assert!(
            (at.y + size.y / 2.0 - (336.0 - 28.0 * y)).abs() < 0.01,
            "{at}"
        );
    }
    for _ in 0..30 {
        game.step();
    }
    app.insert_resource(game.arena.clone());
    app.update();
    let particles = game.arena.effects(seat).field().particles.clone();
    let drawn = drawn_effects(&mut app, seat);
    assert_eq!(drawn.len(), particles.len());
    assert!(drawn.len() >= 12);
    for ((at, size), p) in drawn.iter().zip(&particles) {
        // The ball's middle is pixel (11, 10) of its 32 px tile.
        assert!(size.distance(Vec2::splat(32.0 * p.scale)) < 0.01);
        assert!((*at - vec2(5.0, 6.0) * p.scale).distance(p.at) < 0.01);
    }
}

/// The chain word, in arena units: "Chain!" 6 px right of the popped
/// puyo's cell, the digit 20 px left of it, two rows above the puyo, 3 px
/// higher each Tick.
#[test]
fn the_chain_word_is_drawn_over_the_popped_puyos() {
    use puyovs_client::ui::arena::{ChainWordNode, ChainWordPart, SeatLayout};
    let (mut app, _data) = effects_arena();
    let mut game = CpuGame::new();
    let seat = to_link(&mut game);
    let shown = |app: &mut App| {
        let mut q = app
            .world_mut()
            .query::<(&ChainWordNode, &ArenaRect, &Visibility)>();
        q.iter(app.world())
            .find(|(n, _, v)| n.0 == seat && **v != Visibility::Hidden)
            .map(|(_, r, _)| r.0.min)
    };
    for _ in 0..22 {
        game.step();
    }
    game.show_in(&mut app);
    assert_eq!(shown(&mut app), None);
    game.step();
    game.show_in(&mut app);
    let (x, y) = game.arena.effects(seat).word().unwrap().cell;
    let at = SeatLayout::of(seat, 2).field + vec2((5 + 30 * x) as f32, (28 * (9 - y)) as f32);
    assert_eq!(shown(&mut app), Some(at));
    let mut q = app.world_mut().query::<(
        &ChainWordPart,
        &ArenaRect,
        &ImageNode,
        &Visibility,
        &ChildOf,
    )>();
    let parts: Vec<_> = q
        .iter(app.world())
        .filter(|(.., c)| {
            app.world()
                .get::<ChainWordNode>(c.parent())
                .is_some_and(|n| n.0 == seat)
        })
        .map(|(p, r, i, v, _)| {
            let tile = i.rect.unwrap();
            (*p, r.0.min.x, tile.min.x.round(), *v != Visibility::Hidden)
        })
        .collect();
    assert!(parts.contains(&(ChainWordPart::Word, 6.0, 200.0, true)));
    assert!(parts.contains(&(ChainWordPart::Ones, -20.0, 20.0, true)));
    assert!(
        parts
            .iter()
            .any(|p| p.0 == ChainWordPart::Tens && p.1 == -40.0 && !p.3)
    );
    for _ in 0..20 {
        game.step();
    }
    game.show_in(&mut app);
    assert_eq!(shown(&mut app), Some(at - vec2(0.0, 42.0)));
}

/// Eight digits, 20 px apart, at the inner side of each field.
#[test]
fn the_score_has_eight_digits_at_the_fields_inner_side() {
    use puyovs_client::ui::arena::ScoreDigit;
    let (mut app, _data) = effects_arena();
    app.update();
    let mut q = app
        .world_mut()
        .query::<(&ScoreDigit, &ArenaRect, &Node, &ImageNode)>();
    let mut digits: Vec<_> = q
        .iter(app.world())
        .filter(|(_, _, n, _)| n.display != Display::None)
        .map(|(d, r, _, _)| (d.0, d.1, r.0))
        .collect();
    digits.sort_by_key(|d| (d.0, d.1));
    assert_eq!(digits.len(), 16);
    for (seat, i, rect) in digits {
        let left = [48.0 + 26.0, 400.0 + 6.0][seat] + 20.0 * i as f32;
        assert_eq!(rect, Rect::new(left, 428.0, left + 20.0, 462.0));
    }
}

/// Effect sprites are kept and used again: a whole game makes no more of
/// them than its busiest link needs. Nothing moves while no Tick is played,
/// and a new game starts without any.
#[test]
fn effect_sprites_are_reused_freeze_on_pause_and_clear_on_a_new_round() {
    let (mut app, _data) = effects_arena();
    use puyovs_core::game::{RoomOptions, RuleSetKind};
    // Fever chains, so that links are many and of every size.
    let mut game = CpuGame::with(RuleSetKind::NonStopFever, 11, RoomOptions::default());
    let mut needed = [16; 2];
    for _ in 0..8 {
        to_link(&mut game);
        for _ in 0..60 {
            app.insert_resource(game.arena.clone());
            app.update();
            for (seat, n) in needed.iter_mut().enumerate() {
                *n = game.arena.effects(seat).sprites_ahead().max(*n);
            }
            game.step();
        }
        assert_eq!(effect_slots(&mut app), needed.iter().sum::<usize>());
    }
    let slots = effect_slots(&mut app);
    // Mid-burst, with no Tick played, every frame is the same.
    let seat = to_link(&mut game);
    for _ in 0..30 {
        game.step();
    }
    app.insert_resource(game.arena.clone());
    app.update();
    let frozen = drawn_effects(&mut app, seat);
    assert!(!frozen.is_empty());
    for _ in 0..5 {
        app.update();
        assert_eq!(drawn_effects(&mut app, seat), frozen);
    }
    // A new Match in the same arena: nothing left over.
    app.insert_resource(CpuGame::new().arena);
    app.update();
    assert!(drawn_effects(&mut app, 0).is_empty() && drawn_effects(&mut app, 1).is_empty());
    assert_eq!(effect_slots(&mut app), slots);
}

#[test]
fn a_rebind_applies_to_the_match_in_progress() {
    use puyovs_client::controls::GameButton;
    use puyovs_client::rebind::Device;
    use puyovs_client::ui::controls::BindingCell;
    use puyovs_client::ui::shell::{RailItem, SettingsTab, SettingsTabButton};
    let (mut app, _data) = offline(16);
    play(&mut app);
    to_move(&mut app);
    let rail = find_eq(&mut app, RailItem(Section::Settings));
    activate(&mut app, rail);
    app.update();
    let tab = find_eq(&mut app, SettingsTabButton(SettingsTab::Controls));
    activate(&mut app, tab);
    app.update();
    let cell = find_eq(
        &mut app,
        BindingCell {
            button: GameButton::Left,
            device: Device::Keyboard,
        },
    );
    activate(&mut app, cell);
    app.update();
    key(&mut app, KeyCode::KeyJ, ButtonState::Pressed);
    app.update();
    let rail = find_eq(&mut app, RailItem(Section::Offline));
    activate(&mut app, rail);
    app.update();
    assert!(app.world().resource::<OfflineGame>().paused);
    tap_escape(&mut app);
    let start = column(&app);
    // Still held from binding it: it moves nothing until pressed anew.
    run_ticks(&mut app, 30);
    assert_eq!(column(&app), start);
    key(&mut app, KeyCode::KeyJ, ButtonState::Released);
    run_ticks(&mut app, 1);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Pressed);
    run_ticks(&mut app, 2);
    key(&mut app, KeyCode::ArrowLeft, ButtonState::Released);
    assert_eq!(column(&app), start, "the old key is unbound");
    key(&mut app, KeyCode::KeyJ, ButtonState::Pressed);
    run_ticks(&mut app, 2);
    assert_eq!(column(&app), start - 1, "the new key");
}

fn tap_escape(app: &mut App) {
    key(app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    key(app, KeyCode::Escape, ButtonState::Released);
    app.update();
}

fn swap_confirm_and_cancel(app: &mut App) {
    app.world_mut()
        .resource_mut::<puyovs_client::settings::Settings>()
        .swap_confirm_cancel = true;
}

#[test]
fn swapped_b_confirms_and_a_undoes_in_character_select() {
    let (mut app, _data) = offline(16);
    swap_confirm_and_cancel(&mut app);
    set_players(&mut app, 2);
    choose_characters(&mut app);
    select_ticks(&mut app, 81);
    tap(&mut app, KeyCode::KeyZ);
    assert!(select(&app).any_chosen(), "B confirms");
    tap(&mut app, KeyCode::KeyX);
    assert!(!select(&app).any_chosen(), "A undoes");
    assert!(ui_strings(&mut app).contains(&"Arrows move · B confirm · A undo".to_owned()));
    // With nothing chosen, cancel backs out, so A doesn't confirm.
    key(&mut app, KeyCode::KeyX, ButtonState::Pressed);
    update_until(&mut app, "the setup", |app| {
        view(app) == Some(OfflineView::Setup)
    });
}

#[test]
fn swapped_b_confirms_the_end_menu_and_a_quits_the_pause() {
    let (mut app, _data) = offline(16);
    swap_confirm_and_cancel(&mut app);
    set_players(&mut app, 1);
    choose_characters(&mut app);
    select_ticks(&mut app, 81);
    tap(&mut app, KeyCode::KeyZ);
    key(&mut app, KeyCode::KeyZ, ButtonState::Pressed);
    update_until(&mut app, "the game", |app| {
        view(app) == Some(OfflineView::Game)
    });
    key(&mut app, KeyCode::KeyZ, ButtonState::Released);

    tap_escape(&mut app);
    assert!(
        ui_strings(&mut app)
            .iter()
            .any(|s| s.ends_with("or A to quit."))
    );
    // Give up, so the end menu opens.
    tap_escape(&mut app);
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    run_ticks(&mut app, 2);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    update_until(&mut app, "the end menu", |app| {
        app.world().resource::<OfflineGame>().end_menu.is_some()
    });
    key(&mut app, KeyCode::KeyX, ButtonState::Pressed);
    run_ticks(&mut app, 5);
    key(&mut app, KeyCode::KeyX, ButtonState::Released);
    run_ticks(&mut app, 2);
    assert!(
        app.world().resource::<OfflineGame>().end_menu.is_some(),
        "A does nothing"
    );
    let before = tick(&app);
    key(&mut app, KeyCode::KeyZ, ButtonState::Pressed);
    update_until(&mut app, "the rematch", |app| tick(app) < before);
}
