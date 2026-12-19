//! One test per Legacy Rule, named after it (see `docs/legacy-rules.md`).
//! Each drives a `Match` through `tick` and asserts on `view()` and
//! `TickOutput`; `tick_16ms` also checks the `TICK` constant, and
//! `spectate_snapshot_format` the snapshot text.

mod common;

use std::time::Duration;

use common::*;
use puyovs_core::game::{
    Buttons, Color, Event, Match, MatchSetup, Phase, PuyoKind, RoomOptions, RuleSetKind, SeatSetup,
    TICK, TickInput, TickOutput,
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

    // Mid-Match, byte for byte what Puyolib sent for the same Seats, here
    // both Remote. A Remote Seat confirms no drops, so it leaves a turn's
    // end a Tick before the player's own client: snapshots taken in the
    // Phases between (DROPGARBAGE, CHECKLOSER, WAITCONFIRMGARBAGE, then
    // PREPARE) are compared with the player's own Seat instead, in
    // `tests/spectate.rs`.
    let example = legacy_spectate_example();
    let turn_end = |text: &str| {
        [
            "spectate|1|",
            "spectate|41|",
            "spectate|43|",
            "spectate|46|",
        ]
        .iter()
        .any(|p| text.starts_with(p))
    };
    let mut m = seed5_match();
    let last = example.snapshots.last().unwrap().0;
    for t in 0..=last {
        let mut input = TickInput::new();
        for (_, seat, message) in example.sent.iter().filter(|(at, ..)| *at == t) {
            input = input.receive_text(*seat, message);
        }
        m.tick(input);
        for (_, seat, expected) in example
            .snapshots
            .iter()
            .filter(|(at, _, text)| *at == t && !turn_end(text))
        {
            assert_eq!(&text(&m, *seat), expected, "Tick {t}, Seat {seat}");
        }
    }
}

#[test]
fn quick_drop() {
    let quick = RoomOptions {
        quick_drop: true,
        ..RoomOptions::default()
    };
    let mut m = tsu_with(6, quick);
    to_move(&mut m, &mut Vec::new());
    // A fresh piece at the spawn cell: Up drops it the 11 rows to the floor
    // and locks it in the same Tick. `q` carries where it was, then `p`.
    let out = m.tick(hold(Buttons::UP));
    assert_ne!(phase(&m), Phase::Move);
    let sent = messages(std::slice::from_ref(&out));
    assert_eq!(
        sent[0],
        GameMessage::QuickDrop {
            positions: [(2, 11), (2, 12)]
        }
    );
    let p = placements(&[out]);
    assert_eq!(p.len(), 1);
    // The two unused cells fall with the piece, and nothing scores.
    assert_eq!(p[0].positions, [(2, 0), (2, 1), (-10, -21), (-10, -21)]);
    assert_eq!((p[0].score_val, p[0].drop_bonus), (0, 0));
    assert_eq!(
        m.view().seat(0).cell(2, 0).unwrap().kind,
        PuyoKind::Color(Color::Green)
    );

    // Without the room option, Up does nothing.
    let mut m = tsu(6);
    to_move(&mut m, &mut Vec::new());
    let out = m.tick(hold(Buttons::UP));
    assert_eq!(phase(&m), Phase::Move);
    assert_eq!(axis(&m), (2, 11));
    assert!(out.messages.is_empty());
}

/// A Seat's next queue as the oracle writes it: `RGBYP`, the next piece
/// first.
fn next_letters(m: &Match, seat: usize) -> String {
    m.view().seat(seat).next_string()
}

/// A Match of one Remote Seat.
fn one_remote(rule_set: RuleSetKind, options: RoomOptions, character: u8) -> Match {
    Match::new(MatchSetup {
        rule_set,
        options,
        seed: 1,
        seats: vec![SeatSetup {
            character,
            ..SeatSetup::remote(1)
        }],
    })
}

/// Remote Seat `seat` places `p` and re-simulates the turn, taking `n`
/// whenever it waits for garbage: on to its next piece, or to waiting for
/// its `l`. Returns every Tick's output.
fn remote_turn(m: &mut Match, seat: usize, p: GameMessage) -> Vec<TickOutput> {
    let phase = |m: &Match| m.view().seat(seat).phase();
    let mut log = Vec::new();
    let mut p = Some(p);
    loop {
        log.extend(run_until(m, 400, |m| {
            matches!(phase(m), Phase::Move | Phase::WaitGarbage | Phase::WaitLose)
        }));
        let message = match phase(m) {
            Phase::WaitGarbage => GameMessage::NoGarbage,
            Phase::Move => match p.take() {
                Some(p) => p,
                None => return log,
            },
            _ => return log,
        };
        log.push(m.tick(TickInput::new().receive(seat, message)));
    }
}

/// A vertical pair dropped into `column` from the top: `colors.0` lands
/// below `colors.1`.
fn drop_pair(colors: (i32, i32), column: i32) -> GameMessage {
    remote_place(colors, (column, 12), (column, 13))
}

#[test]
fn tsu_piece_rng() {
    // Literals from headless Puyolib: Seat 1's next queue each time it
    // changes in the golden traces tsu-default (seed 5, 4 colours) and
    // tsu-custom-colours (seed 1, 5 colours).
    let cases = [
        (
            5,
            4,
            [
                "YRGGGR", "GGGRBB", "GRBBRR", "BBRRRR", "RRRRBR", "RRBRYG", "BRYGBY", "YGBYRB",
            ],
        ),
        (
            1,
            5,
            [
                "YRYRRY", "YRRYYY", "RYYYYG", "YYYGYY", "YGYYRR", "YYRRRG", "RRRGBB", "RGBBRG",
            ],
        ),
    ];
    for (seed, colors, expected) in cases {
        let seat = |s: SeatSetup| SeatSetup { colors, ..s };
        // Every Seat gets the same pieces, whatever its peer id.
        let remotes = Match::new(MatchSetup {
            rule_set: RuleSetKind::Tsu,
            options: RoomOptions::default(),
            seed,
            seats: vec![seat(SeatSetup::remote(3)), seat(SeatSetup::remote(8))],
        });
        assert_eq!(next_letters(&remotes, 0), expected[0], "seed {seed}");
        assert_eq!(next_letters(&remotes, 1), expected[0], "seed {seed}");

        let mut m = Match::new(MatchSetup {
            rule_set: RuleSetKind::Tsu,
            options: RoomOptions::default(),
            seed,
            seats: vec![seat(SeatSetup::local())],
        });
        let mut seen = vec![next_letters(&m, 0)];
        to_move(&mut m, &mut Vec::new());
        seen.push(next_letters(&m, 0));
        for column in [0, 1, 2, 3, 4, 5] {
            place_with(&mut m, column, 0, Drop::Off);
            let now = next_letters(&m, 0);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        assert_eq!(seen, expected, "seed {seed}");
    }
}

#[test]
fn tsu_garbage_bag() {
    // Seed 5482 and peer id 7 seed the Remote Seat's bag with 5489, whose
    // Mersenne Twister outputs are mt19937ar's reference 3499211612,
    // 581869302, 3890346734, 3586334585. Drawn among 6, 5 and 4 columns
    // (`int(n * y / (2^32 - 1))`), they pick index 4 of 0-5, index 0 of
    // 0,1,2,3,5 and index 3 of 5,1,2,3: columns 4, 0 and 3.
    let mut m = two_seat(5482, RoomOptions::default());
    send_remote(
        &mut m,
        [
            GameMessage::NoGarbage,
            remote_place((0, 0), (1, 0), (1, 1)),
            GameMessage::Garbage { amount: 3 },
        ],
    );
    run_until(&mut m, 400, |m| nuisance(m, 1) == 3);
    let nuisance_at = |m: &Match, x: i32| {
        m.view()
            .seat(1)
            .cell(x, 0)
            .is_some_and(|p| p.kind == PuyoKind::Nuisance)
    };
    let row: Vec<bool> = (0..6).map(|x| nuisance_at(&m, x)).collect();
    assert_eq!(row, [true, false, false, true, true, false]);
    // The next drop starts from a full bag: the fourth output among 6 is
    // index 5, column 5.
    send_remote(
        &mut m,
        [
            remote_place((1, 1), (2, 0), (2, 1)),
            GameMessage::Garbage { amount: 1 },
        ],
    );
    run_until(&mut m, 400, |m| nuisance(m, 1) == 4);
    assert!(nuisance_at(&m, 5));
}

#[test]
fn hidden_rows() {
    let mut m = one_remote(RuleSetKind::Tsu, RoomOptions::default(), 2);
    // Column 0, bottom up: B B G G B B G G B, then reds in rows 9-11.
    for pair in [(2, 2), (1, 1), (2, 2), (1, 1), (2, 0), (0, 0)] {
        remote_turn(&mut m, 0, drop_pair(pair, 0));
    }
    // A fourth red in the 13th row (row 12) does not link, and the green
    // above it in row 13 is wiped.
    let log = remote_turn(&mut m, 0, drop_pair((0, 1), 0));
    assert!(
        !events(&log)
            .iter()
            .any(|e| matches!(e, Event::Popped { .. }))
    );
    let s = m.view().seat(0);
    let kind = |y| s.cell(0, y).map(|p| p.kind);
    for y in 9..=12 {
        assert_eq!(kind(y), Some(PuyoKind::Color(Color::Red)), "row {y}");
    }
    assert_eq!(kind(13), None);

    // A nuisance puyo in the 13th row right above a popped puyo stays.
    // Column 0, bottom up: B B G G B B G G B B G, then a red in row 11.
    let mut m = one_remote(RuleSetKind::Tsu, RoomOptions::default(), 2);
    for pair in [(2, 2), (1, 1), (2, 2), (1, 1), (2, 2), (1, 0)] {
        remote_turn(&mut m, 0, drop_pair(pair, 0));
    }
    // Two greens in column 1, then a full row of garbage: column 0's
    // nuisance lands in the 13th row, column 1's in row 2.
    let phase = |m: &Match| m.view().seat(0).phase();
    m.tick(TickInput::new().receive(0, drop_pair((1, 1), 1)));
    run_until(&mut m, 400, |m| phase(m) == Phase::WaitGarbage);
    m.tick(TickInput::new().receive(0, GameMessage::Garbage { amount: 6 }));
    run_until(&mut m, 400, |m| phase(m) == Phase::Move);
    let kind = |m: &Match, x, y| m.view().seat(0).cell(x, y).map(|p| p.kind);
    assert_eq!(kind(&m, 0, 12), Some(PuyoKind::Nuisance));
    // Column 1, above its nuisance: Y Y P P Y Y, then reds in rows 9 and
    // 10. The red that lands in row 11 pops with them and column 0's.
    for pair in [(3, 3), (4, 4), (3, 3), (0, 0)] {
        remote_turn(&mut m, 0, drop_pair(pair, 1));
    }
    let log = remote_turn(&mut m, 0, drop_pair((0, 2), 1));
    assert!(
        events(&log)
            .iter()
            .any(|e| matches!(e, Event::Popped { .. }))
    );
    assert_eq!(kind(&m, 0, 11), Some(PuyoKind::Nuisance));
}

#[test]
fn fever_puyo_to_clear() {
    // Three reds in a column, with groups of 3 asked for: Tsu pops them;
    // the Fever Rule Sets always want 4.
    let pops = |rule_set| {
        let options = RoomOptions {
            puyo_to_clear: 3,
            target_point: 120,
            ..RoomOptions::default()
        };
        let mut m = one_remote(rule_set, options, 2);
        let mut log = remote_turn(&mut m, 0, drop_pair((0, 0), 0));
        log.extend(remote_turn(&mut m, 0, drop_pair((0, 1), 0)));
        events(&log)
            .iter()
            .filter(|e| matches!(e, Event::Popped { .. }))
            .count()
    };
    assert_eq!(pops(RuleSetKind::Tsu), 1);
    for rule_set in [RuleSetKind::Fever, RuleSetKind::Fever15] {
        assert_eq!(pops(rule_set), 0, "{rule_set:?}");
    }
}

#[test]
fn lose_check() {
    // Six pairs fill a column to the 12th row, blue and green in turn
    // (green first in column 2), so that nothing links.
    let fill = |m: &mut Match, column| {
        let (a, b) = if column == 2 { (1, 2) } else { (2, 1) };
        for pair in [(a, a), (b, b), (a, a), (b, b), (a, a), (b, b)] {
            remote_turn(m, 0, drop_pair(pair, column));
        }
    };
    // Tsu: the column right of the spawn cell can fill up; the spawn
    // cell's cannot.
    let mut m = one_remote(RuleSetKind::Tsu, RoomOptions::default(), 2);
    fill(&mut m, 3);
    assert_eq!(m.view().seat(0).phase(), Phase::Move);
    fill(&mut m, 2);
    assert_eq!(m.view().seat(0).phase(), Phase::WaitLose);
    // Fever (character 2 deals only doublets): the cell right of the spawn
    // cell loses too.
    let mut m = one_remote(
        RuleSetKind::Fever,
        RoomOptions {
            target_point: 120,
            ..RoomOptions::default()
        },
        2,
    );
    fill(&mut m, 3);
    assert_eq!(m.view().seat(0).phase(), Phase::WaitLose);
}

#[test]
fn attack_formula() {
    // Seed 6's two-chain, dropped without Down: 4 reds score 40, then 4
    // greens 320 (`Player::destroyPuyos`): `units * 3 / (divider + 1)`,
    // the score left below a unit carried to the next link.
    let two_chain = |m: &mut Match, confirm: &[usize]| {
        let mut log = Vec::new();
        for (column, rotation) in TWO_CHAIN {
            log.extend(place_with(m, column, rotation, Drop::Off));
            let input = confirm
                .iter()
                .fold(TickInput::new(), |i, &s| i.receive(s, GameMessage::Ack));
            log.push(m.tick(input));
        }
        attack(&log)
    };
    let room = |target_point, seats: usize| {
        let mut all = vec![SeatSetup::local()];
        all.extend((1..seats as u32).map(SeatSetup::remote));
        Match::new(MatchSetup {
            rule_set: RuleSetKind::Tsu,
            options: RoomOptions {
                target_point,
                ..RoomOptions::default()
            },
            seed: 6,
            seats: all,
        })
    };
    // Alone, the divider is 2: 40 and 320 garbage at target point 1.
    assert_eq!(two_chain(&mut room(1, 1), &[]), [40, 320]);
    // Three Seats: the divider is 3, so 40 * 3 / 4 = 30 and 320 * 3 / 4.
    assert_eq!(two_chain(&mut room(1, 3), &[1, 2]), [30, 240]);
    // Target point 70, alone: 40 is no unit and carries over, so the
    // second link's 320 makes 360, 5 units (not 320's 4).
    let sent = two_chain(&mut room(70, 1), &[]);
    assert_eq!(positive(&sent), [5]);

    // Fever: a `p` that says its Seat placed with garbage on its way
    // (bonus EQ) adds one garbage to the next link. Four reds there score
    // 40, no unit of 120.
    let pop = |bonus_eq| {
        let mut m = one_remote(
            RuleSetKind::Fever,
            RoomOptions {
                target_point: 120,
                ..RoomOptions::default()
            },
            2,
        );
        remote_turn(&mut m, 0, drop_pair((0, 0), 0));
        let GameMessage::Place(mut p) = drop_pair((0, 0), 0) else {
            unreachable!()
        };
        p.bonus_eq = bonus_eq;
        positive(&attack(&remote_turn(&mut m, 0, GameMessage::Place(p))))
    };
    assert_eq!(pop(0), [] as [i32; 0]);
    assert_eq!(pop(1), [1]);
}

fn positive(sent: &[i32]) -> Vec<i32> {
    sent.iter().copied().filter(|&a| a > 0).collect()
}

#[test]
fn attacker_deregistration() {
    // The Remote Seat's two-chain: four reds pop, then the greens.
    let mut m = two_seat(
        6,
        RoomOptions {
            target_point: 1,
            ..RoomOptions::default()
        },
    );
    send_remote(&mut m, [GameMessage::NoGarbage]);
    for p in [
        remote_place((1, 1), (1, 0), (1, 1)),
        remote_place((0, 0), (0, 0), (0, 1)),
        remote_place((0, 1), (0, 2), (0, 3)),
    ] {
        remote_turn(&mut m, 1, p);
    }
    let phase = |m: &Match| m.view().seat(1).phase();
    run_until(&mut m, 400, |m| phase(m) == Phase::Move);
    send_remote(&mut m, [remote_place((0, 1), (1, 2), (1, 3))]);
    // The Local Seat's garbage each time it changes: in flight while the
    // chain goes on, due once it ends.
    let mut trays = vec![(0, 0)];
    for _ in 0..200 {
        m.tick(TickInput::new());
        let g = m.view().seat(0).garbage();
        if trays.last() != Some(&(g.incoming, g.ready)) {
            trays.push((g.incoming, g.ready));
        }
    }
    assert_eq!(trays[..3], [(0, 0), (40, 0), (0, 360)]);
}

#[test]
fn counter_attack_timing() {
    // Two Remote Seats, target point 10. Seat 1 pops 4 reds: 40 points, 4
    // garbage, due on Seat 2. Seat 2 then pops 5 greens: 100 points, 10
    // garbage, 6 more than its own, so the link counters with 6.
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions {
            target_point: 10,
            ..RoomOptions::default()
        },
        seed: 1,
        seats: vec![SeatSetup::remote(1), SeatSetup::remote(2)],
    });
    // A pair that stays on each field, so that no pop is an all clear.
    for seat in [0, 1] {
        remote_turn(&mut m, seat, drop_pair((2, 2), 5));
    }
    remote_turn(&mut m, 0, drop_pair((0, 0), 0));
    remote_turn(&mut m, 1, drop_pair((1, 1), 0));
    remote_turn(&mut m, 1, drop_pair((3, 1), 1));
    remote_turn(&mut m, 0, drop_pair((0, 0), 0));
    assert_eq!(m.view().seat(1).garbage().ready, 4);

    // The fifth green: where Seat 2's GARBAGE Phase ends, and where its
    // counter lands on Seat 1.
    m.tick(TickInput::new().receive(1, drop_pair((1, 1), 2)));
    let (mut garbage_ended, mut landed) = (None, None);
    let mut was_garbage = false;
    for _ in 0..200 {
        m.tick(TickInput::new());
        let tick = m.view().tick();
        let is_garbage = m.view().seat(1).phase() == Phase::Garbage;
        if was_garbage && !is_garbage && garbage_ended.is_none() {
            garbage_ended = Some(tick);
        }
        was_garbage = is_garbage;
        let tray = m.view().seat(0).garbage();
        if landed.is_none() && (tray.incoming, tray.ready) != (0, 0) {
            landed = Some((tick, tray.incoming, tray.ready));
        }
    }
    let ended = garbage_ended.expect("Seat 2 chained");
    let (tick, incoming, ready) = landed.expect("the counter landed");
    // All 6 are due at once: the counter came from the chain's last link.
    assert_eq!((incoming, ready), (0, 6));
    // The counter's animation took its first step in the Tick the GARBAGE
    // Phase ended, so it lands 20 Ticks later, not 21.
    assert_eq!(tick - ended, 20);
}

#[test]
fn margin_time() {
    // A Remote Seat, target point 8, margin time 16 s (960 Ticks). Four
    // reds score 40 each time; each `p` carries the peer's margin timer.
    let mut m = one_remote(
        RuleSetKind::Tsu,
        RoomOptions {
            target_point: 8,
            margin_time: 16,
            ..RoomOptions::default()
        },
        2,
    );
    // A pair that stays, so that no pop is an all clear.
    remote_turn(&mut m, 0, drop_pair((1, 2), 5));
    let mut pop = |margin_timer| {
        let with_timer = |p: GameMessage| match p {
            GameMessage::Place(mut p) => {
                p.margin_timer = margin_timer;
                GameMessage::Place(p)
            }
            other => other,
        };
        remote_turn(&mut m, 0, with_timer(drop_pair((0, 0), 0)));
        attack(&remote_turn(&mut m, 0, with_timer(drop_pair((0, 0), 0))))
    };
    // Within the margin time the target point stands: 40 / 8 = 5.
    assert_eq!(pop(0), [5]);
    // Past it, 3/4 of it (6): 6 units, 4 points carried.
    assert_eq!(pop(1000), [6]);
    // 16 s later, half of it (4): 44 / 4 = 11.
    assert_eq!(pop(1960), [11]);
    // Then 3/4 of that half (3): 13 units, 1 point carried.
    assert_eq!(pop(2920), [13]);
    // A timer more than 20 s (1200 Ticks) ahead of the Seat's own (about
    // 3100 by now) is not taken: still 3, 41 / 3 = 13, where 4700's step
    // (2) would send 41 / 2 = 20.
    assert_eq!(pop(4700), [13]);
}

#[test]
fn win_check() {
    // Two Remote Seats. One fills the spawn column (blue and green in turn,
    // so that nothing links) and takes its peer's `l`, while the other waits
    // for its next `p`. Returns, for the Ticks from the `l` on, whether the
    // other Seat had won and its Phase.
    let lose = |loser: usize| {
        let mut m = Match::new(MatchSetup {
            rule_set: RuleSetKind::Tsu,
            options: RoomOptions::default(),
            seed: 1,
            seats: vec![SeatSetup::remote(1), SeatSetup::remote(2)],
        });
        for pair in [(1, 1), (2, 2), (1, 1), (2, 2), (1, 1), (2, 2)] {
            remote_turn(&mut m, loser, drop_pair(pair, 2));
        }
        // The other Seat takes its opening `n` and waits for its first `p`.
        let winner = 1 - loser;
        m.tick(TickInput::new().receive(winner, GameMessage::NoGarbage));
        run_until(&mut m, 10, |m| m.view().seat(winner).phase() == Phase::Move);
        assert_eq!(m.view().seat(loser).phase(), Phase::WaitLose);
        assert_eq!(m.view().seat(winner).phase(), Phase::Move);
        m.tick(TickInput::new().receive(loser, GameMessage::Lose));
        assert!(m.view().seat(loser).lost());
        let mut seen = Vec::new();
        for _ in 0..3 {
            let s = m.view().seat(winner);
            seen.push((s.won(), s.phase()));
            m.tick(TickInput::new());
        }
        seen
    };
    // A Remote Seat's loss is final as its `l` is taken, but the others
    // check whether they won only in its next Tick, from its LOSEDROP
    // handler (which comes before WAITLOSE's). A winner that plays before
    // the loser in the Tick order shows WIN_IDLE until its own next Tick.
    assert_eq!(
        lose(1),
        [
            (false, Phase::Move),
            (true, Phase::WinIdle),
            (true, Phase::Idle)
        ]
    );
    // A winner that plays after it goes idle in the same Tick.
    assert_eq!(
        lose(0),
        [
            (false, Phase::Move),
            (true, Phase::Idle),
            (true, Phase::Idle)
        ]
    );
}
