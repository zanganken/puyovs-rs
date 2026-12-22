//! Linked puyos join without a line between them, checked on the sprites as
//! finally drawn: the screen rectangle after layout and every transform, and
//! the texels its pixels read.

mod common;

use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use common::*;
use puyovs_client::play::ArenaMatch;
use puyovs_client::skin::ArenaSkin;
use puyovs_client::ui::arena::{ArenaRect, ArenaRoot, FieldNode, spawn_arena};
use puyovs_core::game::{
    Match, MatchSetup, PreGame, RoomOptions, RuleSetKind, SeatSetup, pregame_snapshot,
};
use puyovs_core::message::SpectateState;
use puyovs_net::transport::LoopbackNetwork;

/// `seats` Seats at rest with `board` (a digit a cell from the bottom row
/// up, 1-5 the colours).
fn at_rest(seats: usize, board: &str) -> ArenaMatch {
    let options = RoomOptions::default();
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options,
        seed: 1,
        seats: (0..seats).map(|i| SeatSetup::remote(i as u32)).collect(),
    });
    let snapshot = SpectateState {
        // Waiting for a garbage message that never comes.
        phase: 45,
        field: board.to_owned(),
        ..pregame_snapshot(RuleSetKind::Tsu, &options, PreGame::Waiting { seed: 1 })
    };
    for seat in 0..seats {
        m.rebuild_seat(seat, &snapshot).expect("a Remote Seat");
    }
    ArenaMatch::new(m)
}

/// A field puyo on screen, in screen pixels, and the part of the sheet it
/// shows.
struct Drawn {
    rect: Rect,
    read: Rect,
}

/// The 6 × 12 puyos of a Seat, `[x][y]` from the bottom left.
fn drawn_field(app: &mut App, seat: usize) -> Vec<Vec<Drawn>> {
    let sheet = app.world().resource::<ArenaSkin>().puyo.clone().unwrap();
    let mut fields = app.world_mut().query::<(&FieldNode, &Children)>();
    let children: Vec<Entity> = fields
        .iter(app.world())
        .find(|(f, _)| f.0 == seat)
        .unwrap()
        .1
        .iter()
        .collect();
    let mut q = app
        .world_mut()
        .query_filtered::<(&Node, &ComputedNode, &UiGlobalTransform, &ImageNode), With<ArenaRect>>(
        );
    let mut puyos: Vec<Drawn> = children
        .into_iter()
        .filter_map(|e| q.get(app.world(), e).ok())
        .filter(|(n, _, _, i)| n.display != Display::None && i.image == sheet)
        // The colour puyos' tiles; the death cross is lower on the sheet.
        .filter(|(_, _, _, i)| i.rect.is_some_and(|r| r.max.y <= 160.5))
        .map(|(_, computed, transform, image)| {
            let transform: Affine2 = **transform;
            let half = computed.size() / 2.0;
            Drawn {
                rect: Rect::from_corners(
                    transform.transform_point2(-half),
                    transform.transform_point2(half),
                ),
                read: image.rect.unwrap(),
            }
        })
        .collect();
    assert_eq!(puyos.len(), 72);
    puyos.sort_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x));
    let mut columns = Vec::new();
    while !puyos.is_empty() {
        let mut column: Vec<Drawn> = puyos.drain(..12).collect();
        column.sort_by(|a, b| b.rect.max.y.total_cmp(&a.rect.max.y));
        columns.push(column);
    }
    columns
}

#[test]
fn linked_puyos_join_without_a_line_as_drawn() {
    let net = LoopbackNetwork::new();
    let data = tempfile::tempdir().unwrap();
    let mut app = app(&net, data.path());
    let sheet = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::default());
    let skin = ArenaSkin {
        puyo: Some(sheet),
        ..default()
    };
    app.insert_resource(skin.clone());
    // Sizes 1, 1/2 and 1/3 of the arena's scale.
    for seats in [2, 4, 8] {
        let parent = app
            .world_mut()
            .spawn(Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            })
            .id();
        spawn_arena(&mut app.world_mut().commands(), parent, seats, &skin);
        app.world_mut().flush();
        // One colour all over: every puyo is linked every way it can be.
        app.insert_resource(at_rest(seats, &"1".repeat(72)));
        for (w, h) in [
            (640, 480),
            (1000, 700),
            (1366, 768),
            (1111, 801),
            (1920, 1080),
        ] {
            for dpi in [1.0, 1.25, 1.5, 1.75] {
                set_screen(&mut app, w, h, dpi);
                // The size and the display scale took effect.
                let mut roots = app.world_mut().query::<&ArenaRoot>();
                let root = roots.single(app.world()).unwrap();
                let scale = (w as f32 / 640.0).min(h as f32 / 480.0);
                assert!((root.dpi - dpi).abs() < 1e-3);
                assert!((root.scale * dpi - scale).abs() < 0.01, "{}", root.scale);
                for seat in [0, seats - 1] {
                    let at = format!("{seats} Seats, Seat {seat}, {w}x{h} at {dpi}");
                    check_field(&drawn_field(&mut app, seat), &at);
                }
            }
        }
        app.world_mut().entity_mut(parent).despawn();
    }
}

fn check_field(field: &[Vec<Drawn>], at: &str) {
    for x in 0..6 {
        for y in 0..12 {
            let p = &field[x][y];
            for edge in [p.rect.min.x, p.rect.min.y, p.rect.max.x, p.rect.max.y] {
                assert!(
                    (edge - edge.round()).abs() < 0.01,
                    "{at}: ({x}, {y}) has an edge at {edge}"
                );
            }
            if x < 5 {
                let across = p.rect.max.x - field[x + 1][y].rect.min.x;
                assert!(across > -0.01, "{at}: ({x}, {y}) across {across}");
            }
            if y < 11 {
                // The upper puyo is full down to its bottom edge. The first
                // screen row below it shows this one, whose art is empty in
                // its two top rows: it must read below them.
                let covered = field[x][y + 1].rect.max.y - p.rect.min.y;
                assert!(covered > -0.01, "{at}: ({x}, {y}) covers {covered}");
                let row = (covered + 0.5) / p.rect.height();
                let texel = p.read.min.y.rem_euclid(32.0) + row * p.read.height();
                assert!(texel > 2.49, "{at}: ({x}, {y}) reads texel row {texel}");
            }
        }
    }
}
