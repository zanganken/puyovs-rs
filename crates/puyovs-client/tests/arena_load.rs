//! How long the arena takes with 10 players chaining at once. A
//! measurement, not a check: run it with
//! `cargo test -p puyovs-client --test arena_load -- --ignored --nocapture`.

mod common;

use bevy::prelude::*;
use common::*;
use puyovs_client::cpu::Cpu;
use puyovs_client::play::ArenaMatch;
use puyovs_client::skin::{ArenaSkin, Background};
use puyovs_client::ui::arena::{EffectSprite, spawn_arena};
use puyovs_core::game::{Match, MatchSetup, RoomOptions, RuleSetKind, SeatSetup, TickInput};
use puyovs_net::transport::LoopbackNetwork;
use std::time::Instant;

const SEATS: usize = 10;

#[test]
#[ignore = "a measurement"]
fn ten_players_chaining() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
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
    app.insert_resource(skin.clone());
    set_screen(&mut app, 1920, 1080, 1.0);
    let parent = app
        .world_mut()
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            ..default()
        })
        .id();
    spawn_arena(&mut app.world_mut().commands(), parent, SEATS, &skin);
    app.world_mut().flush();

    let options = RoomOptions::default();
    let new_match = |seed| {
        ArenaMatch::new(Match::new(MatchSetup {
            rule_set: RuleSetKind::NonStopFever,
            options,
            seed,
            seats: (0..SEATS).map(|_| SeatSetup::local()).collect(),
        }))
    };
    let mut arena = new_match(11);
    let mut cpus: Vec<Cpu> = (0..SEATS as u64).map(|i| Cpu::new(i, &options)).collect();
    // (sprites on screen, milliseconds of the frame, sprites made)
    let mut frames = Vec::new();
    let mut step_ms = 0.0;
    let mut slots = 0;
    for tick in 0..6_000 {
        // Another round as soon as someone is out, so all ten keep playing.
        if (0..SEATS).any(|i| arena.current().view().seat(i).lost()) {
            arena = new_match(tick);
        }
        let mut input = TickInput::new();
        for (seat, cpu) in cpus.iter_mut().enumerate() {
            input = input.hold(seat, cpu.buttons(arena.current().view().seat(seat)));
        }
        let start = Instant::now();
        arena.tick(input);
        step_ms += start.elapsed().as_secs_f64() * 1e3;
        app.insert_resource(arena.clone());
        let start = Instant::now();
        app.update();
        let ms = start.elapsed().as_secs_f64() * 1e3;
        let shown: usize = (0..SEATS).map(|s| arena.effects(s).sprites().count()).sum();
        let mut q = app.world_mut().query::<&EffectSprite>();
        let now = q.iter(app.world()).count();
        if tick > 60 {
            frames.push((shown, ms, now - slots));
        }
        slots = now;
    }
    println!("Match and show, a Tick: {:.3} ms", step_ms / 6_000.0);
    println!(
        "effect sprites: {slots} at the end, made on {} frames",
        frames.iter().filter(|f| f.2 > 0).count()
    );
    for (low, high) in [(0, 1), (1, 50), (50, 150), (150, 100_000)] {
        let mut ms: Vec<f64> = frames
            .iter()
            .filter(|f| (low..high).contains(&f.0))
            .map(|f| f.1)
            .collect();
        ms.sort_by(f64::total_cmp);
        let Some(max) = ms.last() else { continue };
        println!(
            "{low}..{high} sprites shown: {} frames, median {:.3} ms, 99% {:.3} ms, max {max:.3} ms",
            ms.len(),
            ms[ms.len() / 2],
            ms[ms.len() * 99 / 100],
        );
    }
    println!(
        "most sprites shown: {}",
        frames.iter().map(|f| f.0).max().unwrap()
    );
}
