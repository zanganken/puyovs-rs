//! One test per Legacy Rule, named after it (see `docs/legacy-rules.md`).
//! Each drives a `Match` through `tick` and asserts only on `view()` and
//! `TickOutput`.

mod common;

use std::time::Duration;

use common::*;
use puyovs_core::game::{Buttons, Color, Phase, PuyoKind, RoomOptions, TICK, TickInput};
use puyovs_core::message::GameMessage;

/// Ticks until the first piece is steered: 120 of GETREADY, then the empty
/// turn-end Phases (see `phase_tick_order`).
const FIRST_MOVE_TICK: u32 = 124;

fn piece_x(m: &puyovs_core::game::Match) -> i32 {
    axis(m).0
}

#[test]
fn phase_tick_order() {
    // Worked by hand from `Player::play`'s handler order and
    // `TsuOnlineRuleSet::endPhase`, for a Seat that holds no Buttons.
    let expected = [
        (0, Phase::GetReady),
        // Tick 121: GETREADY ends, and DROPGARBAGE, later in the order,
        // runs in the same Tick.
        (121, Phase::FallGarbage),
        // The empty fall ends, and WAITCONFIRMGARBAGE runs the same Tick.
        (122, Phase::CheckLoser),
        // CHECKLOSER ends; PREPARE comes earlier in the order, so it waits.
        (123, Phase::Prepare),
        (124, Phase::Move),
        // The piece falls 11 rows at 2/100 of a row per Tick, then locks
        // 91 Ticks after it is more than 90% into its last row. Locking,
        // CREATEPUYO, DROPPUYO and FALLPUYO all run in that one Tick.
        (809, Phase::FallPuyo),
        // 25 bounce steps later the fall ends, and SEARCHCHAIN,
        // CHECKALLCLEAR and DROPGARBAGE run in the same Tick.
        (833, Phase::FallGarbage),
        (834, Phase::CheckLoser),
        (835, Phase::Prepare),
        (836, Phase::Move),
    ];

    let mut m = tsu(6);
    let mut seen = vec![(0, phase(&m))];
    while m.view().tick() < 836 {
        m.tick(TickInput::new());
        let p = phase(&m);
        if seen.last().unwrap().1 != p {
            seen.push((m.view().tick(), p));
        }
    }
    assert_eq!(seen, expected);
}

#[test]
fn tick_16ms() {
    assert_eq!(TICK, Duration::from_millis(16));
    let mut m = tsu(6);
    for _ in 0..625 {
        m.tick(TickInput::new());
    }
    // 62.5 Ticks per second, not 60.
    assert_eq!(m.view().tick(), 625);
    assert_eq!(m.view().elapsed(), Duration::from_secs(10));
}

/// Plays to the first MOVE Tick, then one more Tick with nothing held.
fn steering() -> puyovs_core::game::Match {
    let mut m = tsu(6);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    assert_eq!(m.view().tick(), FIRST_MOVE_TICK);
    m.tick(TickInput::new());
    m
}

#[test]
fn das() {
    // Right held: a move on the press, the next on the 10th held Tick,
    // then every 2 Ticks until the wall.
    let mut m = steering();
    let xs: Vec<i32> = (0..14)
        .map(|_| {
            m.tick(hold(Buttons::RIGHT));
            piece_x(&m)
        })
        .collect();
    assert_eq!(xs, [3, 3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 5, 5, 5]);

    // Left held, then Right pressed too: Right moves on its press, and
    // while both are held neither repeats.
    let mut m = steering();
    let mut xs = Vec::new();
    for t in 1..=40 {
        let held = match t {
            1..=5 => Buttons::LEFT,
            6..=26 => Buttons::LEFT | Buttons::RIGHT,
            _ => Buttons::LEFT,
        };
        m.tick(hold(held));
        xs.push(piece_x(&m));
    }
    // Left pressed at t=1 (x 1); Right pressed at t=6 (x 2); both held
    // until t=26; Left alone again from t=27, held for 27 Ticks (odd),
    // repeats on t=28 and t=30.
    let mut want = vec![1; 5];
    want.extend([2; 21]);
    want.extend([2, 1, 1, 0]);
    want.extend([0; 10]);
    assert_eq!(xs, want);
}

#[test]
fn soft_drop() {
    // Down adds 48 to the fall counter on top of gravity's 2: a row every
    // 2 Ticks, one point per row.
    let mut m = steering();
    let fc = |m: &puyovs_core::game::Match| m.view().seat(0).piece().unwrap().fall_counter;
    assert_eq!(fc(&m), 4);
    m.tick(hold(Buttons::DOWN));
    assert_eq!((axis(&m).1, fc(&m)), (11, 54));
    m.tick(hold(Buttons::DOWN));
    assert_eq!((axis(&m).1, fc(&m)), (11, 104));
    m.tick(hold(Buttons::DOWN));
    assert_eq!((axis(&m).1, fc(&m)), (10, 52));
    assert_eq!(m.view().seat(0).score(), 1);
    for _ in 0..4 {
        m.tick(hold(Buttons::DOWN));
    }
    assert_eq!(axis(&m).1, 8);
    assert_eq!(m.view().seat(0).score(), 3);

    // Down with Left held: gravity only, until the piece is against the
    // wall, then fast again.
    let mut m = steering();
    for _ in 0..9 {
        m.tick(hold(Buttons::DOWN | Buttons::LEFT));
    }
    assert_eq!(piece_x(&m), 1);
    assert_eq!(fc(&m), 4 + 9 * 2);
    m.tick(hold(Buttons::DOWN | Buttons::LEFT));
    assert_eq!(piece_x(&m), 0);
    assert_eq!(fc(&m), 4 + 10 * 2 + 48);
}

fn placements(log: &[puyovs_core::game::TickOutput]) -> Vec<puyovs_core::message::Place> {
    messages(log)
        .into_iter()
        .filter_map(|m| match m {
            GameMessage::Place(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[test]
fn own_piece_legal_p() {
    let mut m = tsu(6);
    // Pushed into the right wall and turned: the wall kick keeps both
    // puyos on the board.
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    for _ in 0..20 {
        log.push(m.tick(hold(Buttons::RIGHT)));
    }
    assert_eq!(piece_x(&m), 5);
    log.push(m.tick(hold(Buttons::A)));
    log.extend(place(&mut m, 4, 0));
    // Turned upside down beside the left wall.
    log.extend(place(&mut m, 0, 2));

    let p = placements(&log);
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].positions, [(4, 0), (5, 0), (-10, -10), (-10, -10)]);
    assert_eq!(p[1].positions, [(0, 1), (0, 0), (-10, -10), (-10, -10)]);
    for p in &p {
        assert_eq!(p.divider, 2);
        for &(x, y) in &p.positions[..2] {
            assert!((0..6).contains(&x) && (0..13).contains(&y));
        }
    }
}

#[test]
fn own_piece_orientation() {
    let mut m = tsu(6);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    let piece = m.view().seat(0).piece().unwrap();
    let (c1, c2) = (piece.cells[0].2, piece.cells[1].2);
    // Rotation 0: the second puyo sits above the axis.
    assert_eq!(piece.rotation, 0);
    assert_eq!((piece.cells[0].0, piece.cells[0].1), (2, 11));
    assert_eq!((piece.cells[1].0, piece.cells[1].1), (2, 12));
    // A turns clockwise: 1 is to the right.
    log.push(m.tick(hold(Buttons::A)));
    let piece = m.view().seat(0).piece().unwrap();
    assert_eq!(piece.rotation, 1);
    assert_eq!((piece.cells[1].0, piece.cells[1].1), (3, 11));
    // B turns back counter-clockwise, and again to 3, on the left.
    log.push(m.tick(TickInput::new()));
    log.push(m.tick(hold(Buttons::B)));
    log.push(m.tick(TickInput::new()));
    log.push(m.tick(hold(Buttons::B)));
    let piece = m.view().seat(0).piece().unwrap();
    assert_eq!(piece.rotation, 3);
    assert_eq!((piece.cells[1].0, piece.cells[1].1), (1, 11));
    // Locked as rotation 3: the axis keeps colour 1, the left cell colour 2,
    // on the field and in `p`.
    log.extend(place(&mut m, 2, 0));
    let seat = m.view().seat(0);
    assert_eq!(seat.cell(2, 0).unwrap().kind, PuyoKind::Color(c1));
    assert_eq!(seat.cell(1, 0).unwrap().kind, PuyoKind::Color(c2));
    let p = &placements(&log)[0];
    assert_eq!((p.color1, p.color2), (c1 as i32, c2 as i32));
    assert_eq!(p.positions[..2], [(2, 0), (1, 0)]);
}

#[test]
fn own_piece_turns() {
    let mut m = tsu(6);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    assert_eq!(m.view().seat(0).turns(), 0);
    for (i, col) in [0, 1, 3, 4, 5].into_iter().enumerate() {
        log.extend(place(&mut m, col, 0));
        assert_eq!(m.view().seat(0).turns(), i as u32 + 1);
    }
    assert_eq!(placements(&log).len(), 5);
}

#[test]
fn drop_bonus() {
    // A target point of 1 makes the attack the raw score.
    let mut m = tsu_with(
        6,
        RoomOptions {
            target_point: 1,
            ..RoomOptions::default()
        },
    );
    let mut log = Vec::new();
    for (column, rotation) in TWO_CHAIN {
        log = place_with(&mut m, column, rotation, Drop::Tap);
    }
    // The bonus travels in `p`; it is over 300 here, so the cap matters.
    let bonus = placements(&log)[0].drop_bonus;
    assert!(bonus > 300, "only {bonus} soft drop points");
    // Link 1: 4 reds, 40 x 1, plus the bonus capped at 300. Link 2: 4
    // greens, 40 x 8, and no bonus again.
    assert_eq!(attack(&log), [340, 320]);
}

#[test]
fn colors_are_from_the_seed() {
    // Same seed, same pieces; the first two are drawn from 3 colours.
    let next = |seed| tsu(seed).view().seat(0).next_pairs();
    assert_eq!(next(6), next(6));
    assert_ne!(next(6), next(7));
    for (a, b) in &next(6)[..2] {
        assert!([Color::Red, Color::Yellow, Color::Green].contains(a));
        assert!([Color::Red, Color::Yellow, Color::Green].contains(b));
    }
}
