//! One test per Legacy Rule, named after it (see `docs/legacy-rules.md`).
//! Each drives a `Match` through `tick` and asserts only on `view()` and
//! `TickOutput`.

mod common;

use std::time::Duration;

use common::*;
use puyovs_core::game::{
    Buttons, Color, Event, Phase, PuyoKind, RoomOptions, TICK, TickInput, TickOutput,
};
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

#[test]
fn peer_message_queue() {
    let mut m = two_seat(6, RoomOptions::default());
    // The Remote Seat's first message must be `g` or `n`, but a `p` came
    // first: it blocks the head, and the `n` behind it waits too.
    send_remote(
        &mut m,
        [remote_place((0, 1), (0, 0), (0, 1)), GameMessage::NoGarbage],
    );
    run_until(&mut m, 300, |_| false);
    let remote = m.view().seat(1);
    assert_eq!(remote.phase(), Phase::WaitGarbage);
    assert_eq!((remote.queued_messages(), remote.turns()), (2, 0));

    // The Local Seat drops (or not) four times, unconfirmed, and stalls.
    for column in [0, 1] {
        place(&mut m, column, 0);
    }
    place_until_stalled(&mut m, 3);
    assert_eq!(phase(&m), Phase::WaitConfirmGarbage);
    // `d` skips the blocked queue: it counts the moment it arrives.
    send_remote(&mut m, [GameMessage::Ack]);
    run_until(&mut m, 10, |m| phase(m) == Phase::Move);
    assert_eq!(phase(&m), Phase::Move);
    assert_eq!(m.view().seat(1).queued_messages(), 2);

    // In order, the same two messages are used one after the other.
    let mut m = two_seat(6, RoomOptions::default());
    send_remote(
        &mut m,
        [GameMessage::NoGarbage, remote_place((0, 1), (0, 0), (0, 1))],
    );
    run_until(&mut m, 300, |_| false);
    let remote = m.view().seat(1);
    assert_eq!((remote.queued_messages(), remote.turns()), (0, 1));
    assert_eq!(remote.phase(), Phase::WaitGarbage);
    assert_eq!(remote.received_messages(), 2);
}

#[test]
fn three_turn_confirm_stall() {
    let mut m = two_seat(6, RoomOptions::default());
    // Drops at the start and after two turns: three unconfirmed, no stall.
    for column in [0, 1] {
        place(&mut m, column, 0);
    }
    assert_eq!(phase(&m), Phase::Move);
    // The fourth unconfirmed drop stalls the Seat at the end of its turn.
    let log = place_until_stalled(&mut m, 3);
    assert_eq!(phase(&m), Phase::WaitConfirmGarbage);
    let sent = messages(&log);
    assert_eq!(sent.last(), Some(&GameMessage::NoGarbage));
    run_until(&mut m, 1000, |m| phase(m) == Phase::Move);
    assert_eq!(phase(&m), Phase::WaitConfirmGarbage);
    // One `d` brings the peer back to three behind, and the turn ends.
    send_remote(&mut m, [GameMessage::Ack]);
    run_until(&mut m, 10, |m| phase(m) == Phase::Move);
    assert_eq!(phase(&m), Phase::Move);
}

/// Places one piece in `column` with Down held, then plays on until the
/// next piece or 600 Ticks.
fn place_until_stalled(m: &mut puyovs_core::game::Match, column: i32) -> Vec<TickOutput> {
    let mut log = Vec::new();
    while axis(m).0 != column {
        let dir = if axis(m).0 < column {
            Buttons::RIGHT
        } else {
            Buttons::LEFT
        };
        log.push(m.tick(hold(dir)));
        log.push(m.tick(TickInput::new()));
    }
    while phase(m) == Phase::Move {
        log.push(m.tick(hold(Buttons::DOWN)));
    }
    log.extend(run_until(m, 600, |m| phase(m) == Phase::Move));
    log
}

#[test]
fn garbage_drop_cap() {
    // A target point of 1: the Remote Seat's 4 reds send 40 garbage.
    let options = RoomOptions {
        target_point: 1,
        ..RoomOptions::default()
    };
    let mut m = two_seat(6, options);
    send_remote(
        &mut m,
        [
            GameMessage::NoGarbage,
            remote_place((0, 0), (0, 0), (0, 1)),
            GameMessage::NoGarbage,
            remote_place((0, 0), (1, 0), (1, 1)),
        ],
    );
    let mut log = run_until(&mut m, 400, |m| m.view().seat(0).garbage().ready > 0);
    assert_eq!(attack(&log), [40]);
    assert_eq!(m.view().seat(0).garbage().ready, 40);
    // The Local Seat's next drop is 30, the one after that the other 10.
    log.extend(place(&mut m, 2, 0));
    assert_eq!(nuisance(&m, 0), 30);
    log.extend(place(&mut m, 0, 0));
    assert_eq!(garbage_sent(&log, 0), [30, 10]);
    assert_eq!(nuisance(&m, 0), 40);

    // A Remote Seat's `g` above 30 drops 30 too.
    let mut m = two_seat(6, RoomOptions::default());
    send_remote(
        &mut m,
        [
            GameMessage::NoGarbage,
            remote_place((0, 1), (0, 0), (0, 1)),
            GameMessage::Garbage { amount: 45 },
        ],
    );
    run_until(&mut m, 400, |_| false);
    assert_eq!(nuisance(&m, 1), 30);
}

#[test]
fn all_clear_draw() {
    // Seed 1472 deals (Y,Y) (Y,Y) (R,R) (R,R).
    let mut m = tsu(1472);
    let mut log = place_with(&mut m, 0, 0, Drop::Off);
    log.extend(place_with(&mut m, 0, 0, Drop::Off));
    assert!(events(&log).contains(&Event::AllClear { seat: 0 }));
    // Nothing was drawn for it: the coming pieces are those of the same
    // seed played without an all clear.
    let mut plain = tsu(1472);
    place_with(&mut plain, 0, 0, Drop::Off);
    place_with(&mut plain, 3, 0, Drop::Off);
    assert_eq!(
        m.view().seat(0).next_pairs(),
        plain.view().seat(0).next_pairs()
    );

    // The next chain's first link pays 30 garbage on top: 4 reds score 40,
    // plus the 40 the yellows left below one garbage, plus 30 x 70 for the
    // all clear: 2180 / 70 = 31.
    let mut log = place_with(&mut m, 5, 0, Drop::Off);
    log.extend(place_with(&mut m, 5, 0, Drop::Off));
    assert_eq!(attack(&log), [31]);
}

#[test]
fn lowest_id_seed() {
    use puyovs_core::game::{SeedProposal, agreed_seed};
    let seat = |active, peer_id, seed| SeedProposal {
        active,
        peer_id,
        seed,
    };
    // The active Seat with the lowest peer id proposes the seed.
    assert_eq!(
        agreed_seed(&[seat(true, 40, 1), seat(true, 12, 2), seat(true, 30, 3)]),
        Some(2)
    );
    // Inactive Seats don't count...
    assert_eq!(
        agreed_seed(&[seat(true, 40, 1), seat(false, 5, 2), seat(true, 30, 3)]),
        Some(3)
    );
    // ...except Seat 0, where the scan starts: inactive with the lowest id,
    // it still supplies the seed.
    assert_eq!(
        agreed_seed(&[seat(false, 5, 1), seat(true, 12, 2), seat(true, 30, 3)]),
        Some(1)
    );
    assert_eq!(agreed_seed(&[]), None);
}

/// A Match fed with what headless Puyolib's two Seats sent, and the
/// `spectate|` text Puyolib wrote for each Seat at a few Ticks
/// (`tests/fixtures/spectate/tsu-seed5.txt`).
struct LegacySpectateExample {
    /// `(tick, seat, text)` sent by each Seat.
    sent: Vec<(u32, usize, String)>,
    /// `(tick, seat, spectate text)` after that Tick.
    snapshots: Vec<(u32, usize, String)>,
}

fn legacy_spectate_example() -> LegacySpectateExample {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/spectate/tsu-seed5.txt");
    let text = std::fs::read_to_string(path).expect("fixture");
    let mut example = LegacySpectateExample {
        sent: Vec::new(),
        snapshots: Vec::new(),
    };
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let mut parts = line.splitn(3, ' ');
        let tick = parts.next().unwrap().parse().unwrap();
        let seat = parts.next().unwrap().parse().unwrap();
        let message = parts.next().unwrap().to_owned();
        if message.starts_with("spectate|") {
            example.snapshots.push((tick, seat, message));
        } else {
            example.sent.push((tick, seat, message));
        }
    }
    example
}

fn seed5_match() -> puyovs_core::game::Match {
    use puyovs_core::game::{Match, MatchSetup, RuleSetKind, SeatSetup};
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed: 5,
        seats: vec![SeatSetup::remote(1), SeatSetup::remote(2)],
    })
}

#[test]
fn spectate_snapshot_format() {
    // A fresh Match after one Tick, as Puyolib writes it: 15 fields, an
    // empty board as all 90 cells (Legacy's trim keeps them when nothing is
    // left to trim), Tsu's fever values, and no fever garbage queue.
    let mut m = seed5_match();
    m.tick(TickInput::new());
    let empty = "0".repeat(90);
    let text = |m: &puyovs_core::game::Match, seat| {
        GameMessage::Spectate(Box::new(m.snapshot(seat).expect("seat"))).to_text()
    };
    assert_eq!(
        text(&m, 0),
        format!("spectate|0|{empty} |0|{empty} |0|5|0|0|4|1|0|5|0|0|0|")
    );

    // Mid-Match, byte for byte what Puyolib sent for the same Seats.
    let example = legacy_spectate_example();
    let mut m = seed5_match();
    let last = example.snapshots.last().unwrap().0;
    for t in 0..=last {
        let mut input = TickInput::new();
        for (_, seat, message) in example.sent.iter().filter(|(at, ..)| *at == t) {
            input = input.receive_text(*seat, message);
        }
        m.tick(input);
        for (_, seat, expected) in example.snapshots.iter().filter(|(at, ..)| *at == t) {
            assert_eq!(&text(&m, *seat), expected, "Tick {t}, Seat {seat}");
        }
    }
}
