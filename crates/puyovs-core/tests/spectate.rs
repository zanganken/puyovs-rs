//! Rebuilding a Match from Legacy's `spectate|` snapshots, as a Spectator
//! who joins a Legacy-only Match does.

mod common;

use common::*;
use puyovs_core::game::{
    Color, ColorCount, Event, FeverView, Match, MatchSetup, Phase, PreGame, RoomOptions,
    RuleSetKind, SeatSetup, TickInput, TickOutput, pregame_snapshot,
};
use puyovs_core::message::{GameMessage, SpectateState};

/// The Legacy snapshot of Seat `seat` at Tick `tick`, read as a peer reads
/// it off the wire.
fn legacy_snapshot(example: &LegacySpectateExample, tick: u32, seat: usize) -> SpectateState {
    let (.., text) = example
        .snapshots
        .iter()
        .find(|(t, s, _)| *t == tick && *s == seat)
        .expect("snapshot in the fixture");
    match GameMessage::parse(text).expect("valid") {
        GameMessage::Spectate(s) => *s,
        other => panic!("not a snapshot: {other:?}"),
    }
}

/// A Spectator's Match: both Seats Remote, rebuilt from Puyolib's snapshots
/// at Tick `tick`. The seed is unknown until the snapshots arrive.
fn rebuilt_at(example: &LegacySpectateExample, tick: u32) -> Match {
    let mut m = seed5_match_with_seed(0);
    for seat in 0..2 {
        m.rebuild_seat(seat, &legacy_snapshot(example, tick, seat))
            .expect("Remote Seat");
    }
    m
}

/// Feeds the Spectator the messages sent after Tick `from`, up to Tick
/// `to`, calling `each` after every Tick. Returns every Tick's output.
fn follow(
    m: &mut Match,
    example: &LegacySpectateExample,
    from: u32,
    to: u32,
    mut each: impl FnMut(u32, &Match),
) -> Vec<TickOutput> {
    let mut log = Vec::new();
    for t in from + 1..=to {
        let mut input = TickInput::new();
        for (_, seat, message) in example.sent.iter().filter(|(at, ..)| *at == t) {
            input = input.receive_text(*seat, message);
        }
        log.push(m.tick(input));
        each(t, m);
    }
    log
}

#[test]
fn rebuilt_seats_show_the_snapshot_and_the_coming_pieces() {
    let example = legacy_spectate_example();
    let m = rebuilt_at(&example, 3120);

    // The same Match played from its first Tick, for the coming pieces.
    let mut played = seed5_match();
    played.tick(TickInput::new());
    follow(&mut played, &example, 0, 3120, |_, _| {});

    for seat in 0..2 {
        let (rebuilt, original) = (m.view().seat(seat), played.view().seat(seat));
        assert_eq!(rebuilt.phase(), original.phase(), "Seat {seat}");
        assert!(rebuilt.catching_up(), "Seat {seat}");
        assert!(!original.catching_up(), "Seat {seat}");
        assert_eq!(rebuilt.next_pairs(), original.next_pairs(), "Seat {seat}");
        assert_eq!(rebuilt.turns(), original.turns(), "Seat {seat}");
        for y in 0..15 {
            for x in 0..6 {
                assert_eq!(
                    rebuilt.cell(x, y).map(|p| p.kind),
                    original.cell(x, y).map(|p| p.kind),
                    "Seat {seat} ({x}, {y})"
                );
            }
        }
    }
}

/// The first Tick after `after`, up to Tick 3870, at which Seat `seat` sent
/// a message starting with one of `kinds`.
fn next_sent(
    example: &LegacySpectateExample,
    seat: usize,
    after: u32,
    kinds: &[char],
) -> Option<u32> {
    example
        .sent
        .iter()
        .find(|(t, s, m)| *t > after && *t <= 3870 && *s == seat && m.starts_with(kinds))
        .map(|(t, ..)| *t)
}

#[test]
fn each_seat_catches_up_once_it_has_placed_and_taken_its_garbage() {
    let example = legacy_spectate_example();
    // Rebuilt with Seat 0 steering and Seat 1 mid-chain; Seat 0's garbage
    // falling and Seat 1 steering; Seat 0 mid-chain and Seat 1 steering.
    // A chain's attack still to come is not in a snapshot, so after the
    // last the other Seat's garbage is only best effort.
    for (rebuilt, exact) in [(3120, true), (3180, true), (3640, false)] {
        let mut m = rebuilt_at(&example, rebuilt);
        // A Seat catches up at the later of its next `p` and its next `g`
        // or `n`: the snapshot has neither its score nor its garbage in
        // flight.
        let expected = [0, 1].map(|seat| {
            let placed = next_sent(&example, seat, rebuilt, &['p'])?;
            Some(placed.max(next_sent(&example, seat, rebuilt, &['g', 'n'])?))
        });

        let mut caught_up = [None, None];
        let mut snapshots = Vec::new();
        let log = follow(&mut m, &example, rebuilt, 3870, |t, m| {
            for (seat, at) in caught_up.iter_mut().enumerate() {
                if at.is_none() && !m.view().seat(seat).catching_up() {
                    *at = Some(t);
                }
            }
            for (_, seat, _) in example
                .snapshots
                .iter()
                .filter(|(at, _, text)| *at == t && !at_turn_end(text))
            {
                let text = GameMessage::Spectate(Box::new(m.snapshot(*seat).unwrap())).to_text();
                snapshots.push((t, *seat, text));
            }
        });
        assert_eq!(caught_up, expected, "rebuilt at {rebuilt}");
        // Seat 1's `g|17` at Tick 3842 is not whole rows: where the garbage
        // columns stand is in no snapshot, so from there on its board may
        // differ, and it is catching up for good. Seat 0's `g|6` is a row.
        assert_eq!(
            m.view().seat(0).catching_up(),
            expected[0].is_none(),
            "rebuilt at {rebuilt}"
        );
        assert!(m.view().seat(1).catching_up(), "rebuilt at {rebuilt}");
        if !exact {
            continue;
        }
        // The score a Seat catching up has is not its own, so its next
        // placement is not a Desync; and once caught up, nothing disagrees.
        let diagnostics: Vec<_> = events(&log)
            .into_iter()
            .filter(|e| matches!(e, Event::Diagnostic(_)))
            .collect();
        assert_eq!(diagnostics, [], "rebuilt at {rebuilt}");

        // From there on the Spectator shows what the players' clients show.
        let legacy: Vec<_> = example
            .snapshots
            .iter()
            .filter(|(t, _, text)| *t > rebuilt && !at_turn_end(text))
            .cloned()
            .collect();
        assert_eq!(snapshots, legacy, "rebuilt at {rebuilt}");
    }
}

#[test]
fn a_snapshot_rebuilds_only_a_remote_seat() {
    use puyovs_core::game::SnapshotError;
    let example = legacy_spectate_example();
    let snapshot = legacy_snapshot(&example, 3120, 0);
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed: 5,
        seats: vec![SeatSetup::local(), SeatSetup::remote(2)],
    });
    assert_eq!(m.rebuild_seat(0, &snapshot), Err(SnapshotError::NotRemote));
    assert_eq!(m.rebuild_seat(2, &snapshot), Err(SnapshotError::NoSuchSeat));
    assert!(!m.view().seat(0).catching_up());
    assert_eq!(m.rebuild_seat(1, &snapshot), Ok(()));
    assert!(m.view().seat(1).catching_up());
}

#[test]
fn malformed_snapshots_never_panic() {
    let example = legacy_spectate_example();
    let base = legacy_snapshot(&example, 3120, 0);
    let fields = [
        String::new(),
        "9".repeat(600),
        "6".repeat(600),
        "1é2\u{0}x-3".repeat(40),
        "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000555555".into(),
    ];
    let numbers = [i32::MIN, -1, 0, 1, 7, 1000, i32::MAX];
    let mut snapshots = Vec::new();
    for phase in (-3..=70).chain([i32::MIN, i32::MAX]) {
        for &v in &numbers {
            snapshots.push(SpectateState {
                phase,
                field: fields[(phase.unsigned_abs() as usize) % fields.len()].clone(),
                fever_mode: v,
                fever_field: fields[0].clone(),
                fever_count: v,
                seed: v,
                fever_rng_called: v,
                turns: v,
                colors: v,
                margin_timer: v,
                chain: v,
                current_fever_chain: v,
                normal_garbage_queue: v,
                predicted_chain: v,
                all_clear: v,
            });
        }
    }
    snapshots.push(base);
    for snapshot in &snapshots {
        let mut m = seed5_match_with_seed(0);
        m.rebuild_seat(0, snapshot).expect("Remote Seat");
        m.rebuild_seat(1, snapshot).expect("Remote Seat");
        // Play on: the Seats get pieces, garbage and a loss, sense or not.
        for t in 0..400 {
            let mut input = TickInput::new();
            if t % 40 == 0 {
                for seat in 0..2 {
                    input = input
                        .receive_text(seat, "p|0|1|0|2|11|2|12|-10|-10|-10|-10|10|0|99|2|0")
                        .receive_text(seat, "g|40")
                        .receive_text(seat, "n");
                }
            }
            if t == 300 {
                input = input.receive_text(1, "l");
            }
            m.tick(input);
            for seat in 0..2 {
                let text = GameMessage::Spectate(Box::new(m.snapshot(seat).unwrap())).to_text();
                assert!(GameMessage::parse(&text).is_ok(), "{text}");
            }
        }
    }
}

#[test]
fn garbled_snapshot_texts_never_panic() {
    let example = legacy_spectate_example();
    let (.., text) = &example.snapshots[0];
    let mut texts: Vec<String> = (0..text.len()).map(|n| text[..n].to_owned()).collect();
    for (i, _) in text.char_indices() {
        for c in ['|', ' ', '-', 'x', '9', 'é'] {
            let mut t = text.clone();
            t.replace_range(i..i + 1, &c.to_string());
            texts.push(t);
        }
    }
    texts.push(format!("{text}{text}"));
    texts.push(text.replace('|', "||"));
    for t in &texts {
        if let Ok(GameMessage::Spectate(s)) = GameMessage::parse(t) {
            let mut m = seed5_match_with_seed(0);
            m.rebuild_seat(0, &s).expect("Remote Seat");
            for _ in 0..10 {
                m.tick(TickInput::new());
            }
        }
    }
}

#[test]
fn rebuilding_a_seat_keeps_the_match_seed() {
    let example = legacy_spectate_example();
    let mut m = seed5_match_with_seed(9);
    let mut snapshot = legacy_snapshot(&example, 3120, 0);
    snapshot.seed = 5;
    m.rebuild_seat(0, &snapshot).expect("Remote Seat");
    let seed = |m: &Match, seat| m.snapshot(seat).unwrap().seed;
    // The rebuilt Seat's pieces come from its snapshot's seed; the other
    // Seat, and the Match, keep theirs.
    assert_eq!((seed(&m, 0), seed(&m, 1)), (5, 9));
}

/// One Remote Seat of `kind`, Arle (doublets only), seed `seed`, starting
/// with a full gauge.
fn fever_seat(kind: RuleSetKind, seed: u32) -> Match {
    Match::new(MatchSetup {
        rule_set: kind,
        options: RoomOptions {
            target_point: 120,
            initial_fever_count: 7,
            ..RoomOptions::default()
        },
        seed,
        seats: vec![SeatSetup {
            character: 2,
            ..SeatSetup::remote(1)
        }],
    })
}

fn run_to(m: &mut Match, phase: Phase) {
    for _ in 0..600 {
        if m.view().seat(0).phase() == phase {
            return;
        }
        m.tick(TickInput::new());
    }
    panic!("{phase:?} not reached");
}

fn receive(m: &mut Match, message: &str) -> TickOutput {
    m.tick(TickInput::new().receive_text(0, message))
}

/// A Seat in fever, steering its first piece: its first fever chain has
/// fallen.
fn in_fever(kind: RuleSetKind, seed: u32) -> Match {
    let mut m = fever_seat(kind, seed);
    // Endless Fever VS goes straight into its fever, with no garbage to
    // wait for first.
    if kind != RuleSetKind::EndlessFeverVs {
        receive(&mut m, "n");
    }
    run_to(&mut m, Phase::CheckEndFeverOnline);
    receive(&mut m, "fc");
    run_to(&mut m, Phase::WaitGarbage);
    receive(&mut m, "n");
    run_to(&mut m, Phase::Move);
    m
}

fn snapshot_text(m: &Match) -> String {
    GameMessage::Spectate(Box::new(m.snapshot(0).unwrap())).to_text()
}

/// The colours of the pair Seat 0 steers.
fn dealt(m: &Match) -> (Color, Color) {
    let piece = m.view().seat(0).piece().expect("steering");
    (piece.cells[0].2, piece.cells[1].2)
}

/// Seat 0 places the pair it was dealt upright in `column`, and finishes
/// its turn in fever (see [`finish_turn`]) with `fc`.
fn fever_turn(m: &mut Match, column: i32) -> Vec<TickOutput> {
    let (c1, c2) = dealt(m);
    let mut log = vec![receive(m, &place(c1 as i32, c2 as i32, column))];
    log.extend(finish_turn(m, "fc"));
    log
}

/// An upright pair of colours `c1` below `c2` in `column`.
fn place(c1: i32, c2: i32, column: i32) -> String {
    format!("p|{c1}|{c2}|0|{column}|12|{column}|13|-10|-10|-10|-10|0|0|0|2|0")
}

/// Plays Seat 0's turn out, answering `end` (`fe` or `fc`) each time it
/// waits for one, and `n` each time it waits for garbage, until it steers
/// again; returns every Tick's output.
fn finish_turn(m: &mut Match, end: &str) -> Vec<TickOutput> {
    let mut log = Vec::new();
    for _ in 0..2000 {
        let idle = m.view().seat(0).queued_messages() == 0;
        let input = match m.view().seat(0).phase() {
            Phase::Move => return log,
            Phase::CheckEndFeverOnline if idle => TickInput::new().receive_text(0, end),
            Phase::WaitGarbage if idle => TickInput::new().receive_text(0, "n"),
            _ => TickInput::new(),
        };
        log.push(m.tick(input));
    }
    panic!("the turn did not end");
}

#[test]
fn a_rebuilt_fever_seat_carries_the_snapshots_fever_state() {
    for kind in [
        RuleSetKind::Fever,
        RuleSetKind::Fever15,
        RuleSetKind::EndlessFeverVs,
    ] {
        let mut played = in_fever(kind, 3);
        let snapshot = played.snapshot(0).unwrap();
        assert_eq!(snapshot.fever_mode, 1, "{kind:?}");
        assert_eq!(snapshot.fever_rng_called, 1, "{kind:?}");
        let mut rebuilt = fever_seat(kind, 0);
        rebuilt.rebuild_seat(0, &snapshot).expect("Remote Seat");
        // Everything the snapshot holds comes back: its text is the same.
        assert_eq!(snapshot_text(&rebuilt), snapshot_text(&played), "{kind:?}");
        let (a, b) = (played.view(), rebuilt.view());
        // All but the fever time left, which no snapshot holds (outside
        // Endless Fever VS, where it never runs down).
        let fever = |v: FeverView| (v.active, v.count, v.chain_length);
        assert_eq!(
            fever(a.seat(0).fever()),
            fever(b.seat(0).fever()),
            "{kind:?}"
        );
        assert_eq!(
            a.seat(0).fever().seconds == b.seat(0).fever().seconds,
            kind == RuleSetKind::EndlessFeverVs,
            "{kind:?}"
        );
        assert_eq!(a.seat(0).next_pairs(), b.seat(0).next_pairs(), "{kind:?}");
        assert_eq!(a.seat(0).board_string(), b.seat(0).board_string());
        // And the two play on alike, in fever's timings.
        for column in [0, 0, 5] {
            let (x, y) = (
                fever_turn(&mut played, column),
                fever_turn(&mut rebuilt, column),
            );
            assert_eq!(x.len(), y.len(), "{kind:?}");
            assert_eq!(
                played.view().seat(0).board_string(),
                rebuilt.view().seat(0).board_string(),
                "{kind:?}"
            );
        }
    }
}

#[test]
fn a_rebuilt_fever_seat_catches_up_once_its_fever_time_is_known() {
    // Endless Fever VS: the fever time never runs down, so it is known, and
    // the Seat catches up with its next `p` and `n`.
    let mut m = fever_seat(RuleSetKind::EndlessFeverVs, 0);
    m.rebuild_seat(
        0,
        &in_fever(RuleSetKind::EndlessFeverVs, 3)
            .snapshot(0)
            .unwrap(),
    )
    .expect("Remote Seat");
    assert!(m.view().seat(0).catching_up());
    fever_turn(&mut m, 0);
    assert!(!m.view().seat(0).catching_up());

    // Fever: the fever time left is in no snapshot, so the Seat is catching
    // up until its fever ends and the time starts over.
    let mut m = fever_seat(RuleSetKind::Fever, 0);
    m.rebuild_seat(0, &in_fever(RuleSetKind::Fever, 3).snapshot(0).unwrap())
        .expect("Remote Seat");
    fever_turn(&mut m, 0);
    assert!(m.view().seat(0).catching_up());
    let (c1, c2) = dealt(&m);
    receive(&mut m, &place(c1 as i32, c2 as i32, 5));
    run_to(&mut m, Phase::CheckEndFeverOnline);
    receive(&mut m, "fe");
    run_to(&mut m, Phase::WaitGarbage);
    assert!(!m.view().seat(0).fever().active);
    receive(&mut m, "n");
    assert!(!m.view().seat(0).catching_up());
}

#[test]
fn a_rebuilt_fever_seat_whose_pieces_are_off_stays_catching_up() {
    // An all clear outside fever takes a draw from the piece stream that no
    // snapshot counts: a `p` with other colours than the piece dealt shows
    // the stream is off, for good.
    let snapshot = in_fever(RuleSetKind::EndlessFeverVs, 3)
        .snapshot(0)
        .unwrap();
    let mut m = fever_seat(RuleSetKind::EndlessFeverVs, 0);
    m.rebuild_seat(0, &snapshot).expect("Remote Seat");
    let (c1, c2) = dealt(&m);
    let other = |c: Color| (c as i32 + 1) % 4;
    let mut log = vec![receive(&mut m, &place(other(c1), other(c2), 0))];
    log.extend(finish_turn(&mut m, "fc"));
    assert!(m.view().seat(0).catching_up());
    assert!(
        events(&log)
            .iter()
            .all(|e| !matches!(e, Event::Diagnostic(_)))
    );
}

/// A spectate fixture and the Match it records.
struct Recorded {
    name: &'static str,
    rule_set: RuleSetKind,
    options: RoomOptions,
    seed: u32,
    /// No garbage drop is confirmed before the end of this Tick
    /// (`--hold-confirms`).
    hold_confirms: u32,
}

const RECORDED: [Recorded; 3] = [
    Recorded {
        name: "tsu-seed5",
        rule_set: RuleSetKind::Tsu,
        options: TSU_DEFAULTS,
        seed: 5,
        hold_confirms: 0,
    },
    Recorded {
        name: "tsu-seed5-held",
        rule_set: RuleSetKind::Tsu,
        options: TSU_DEFAULTS,
        seed: 5,
        hold_confirms: 1500,
    },
    Recorded {
        name: "fever-seed1",
        rule_set: RuleSetKind::Fever,
        options: RoomOptions {
            target_point: 120,
            initial_fever_count: 6,
            ..TSU_DEFAULTS
        },
        seed: 1,
        hold_confirms: 0,
    },
];

const TSU_DEFAULTS: RoomOptions = RoomOptions {
    target_point: 70,
    margin_time: 192,
    required_chain: 0,
    puyo_to_clear: 4,
    quick_drop: false,
    color_count: puyovs_core::game::ColorCount::PlayersChoose,
    fever_power: 100,
    initial_fever_count: 0,
};

/// Plays the fixture's Match with Seat `own` played as the player's own
/// client plays it (a Replayed Seat: Local rules, placed by its recorded
/// `p`) and the other Seat Remote, and returns `(tick, seat, expected,
/// actual)` for each of `own`'s snapshots.
fn own_seat_snapshots(r: &Recorded, own: usize) -> Vec<(u32, String, String)> {
    let example = spectate_fixture(r.name);
    let other = 1 - own;
    let mut seats: Vec<SeatSetup> = (0..2)
        .map(|i| SeatSetup {
            character: 2,
            ..SeatSetup::remote(i as u32 + 1)
        })
        .collect();
    seats[own] = SeatSetup {
        character: 2,
        ..SeatSetup::replayed(own as u32 + 1)
    };
    let mut m = Match::new(MatchSetup {
        rule_set: r.rule_set,
        options: r.options,
        seed: r.seed,
        seats,
    });
    let last = example.snapshots.last().expect("snapshots").0;
    // The oracle's peers confirm every drop at the end of each Tick from
    // `hold_confirms` on, which this Match sees the Tick after.
    let mut unconfirmed = 0;
    let mut out = Vec::new();
    for t in 0..=last {
        let mut input = TickInput::new();
        if t > r.hold_confirms {
            for _ in 0..std::mem::take(&mut unconfirmed) {
                input = input.receive(other, GameMessage::Ack);
            }
        }
        for (_, seat, message) in example.sent.iter().filter(|(at, ..)| *at == t) {
            if *seat == other || message.starts_with("p|") {
                input = input.receive_text(*seat, message);
            }
        }
        unconfirmed += m
            .tick(input)
            .messages
            .iter()
            .filter(|o| {
                o.seat == own
                    && matches!(
                        o.message,
                        GameMessage::Garbage { .. } | GameMessage::NoGarbage
                    )
            })
            .count();
        for (_, _, expected) in example
            .snapshots
            .iter()
            .filter(|(at, seat, _)| *at == t && *seat == own)
        {
            let actual = GameMessage::Spectate(Box::new(m.snapshot(own).unwrap())).to_text();
            out.push((t, expected.clone(), actual));
        }
    }
    out
}

/// Legacy Rule `spectate-snapshot-format`, for the player's own Seat: in
/// every Phase it can be in, steering, mid-chain, dropping garbage (41),
/// checking for a loss (43), waiting for its drops to be confirmed (46),
/// in fever and on the way in and out of it, its snapshot is Legacy's byte
/// for byte.
#[test]
fn the_players_own_seat_snapshots_as_legacy_does() {
    let mut phases = std::collections::BTreeSet::new();
    let mut in_fever = false;
    for r in &RECORDED {
        for own in 0..2 {
            for (t, expected, actual) in own_seat_snapshots(r, own) {
                assert_eq!(actual, expected, "{} Tick {t} Seat {own}", r.name);
                let GameMessage::Spectate(s) = GameMessage::parse(&expected).unwrap() else {
                    unreachable!()
                };
                phases.insert(s.phase);
                in_fever |= s.fever_mode == 1 && s.fever_rng_called > 0;
            }
        }
    }
    for phase in [1, 10, 22, 33, 41, 42, 43, 46, 50, 51, 52, 54] {
        assert!(
            phases.contains(&phase),
            "no snapshot in Phase {phase}: {phases:?}"
        );
    }
    assert!(in_fever);
}

/// Both Seats Remote, as a peer sees them: their snapshots in fever are
/// Legacy's too, outside a turn's end (see `at_turn_end`) and a fever
/// turn's end (DROPFEVER to CHECKENDFEVERONLINE), which a Remote Seat runs
/// a Tick behind its `fe` or `fc` (Legacy Rule `fever-end-messages`). The
/// player's own Seat is compared there instead.
#[test]
fn remote_seats_snapshot_fever_as_legacy_does() {
    let r = &RECORDED[2];
    let example = spectate_fixture(r.name);
    let mut m = Match::new(MatchSetup {
        rule_set: r.rule_set,
        options: r.options,
        seed: r.seed,
        seats: (1..=2)
            .map(|id| SeatSetup {
                character: 2,
                ..SeatSetup::remote(id)
            })
            .collect(),
    });
    let mut compared = 0;
    for t in 0..=example.snapshots.last().unwrap().0 {
        let mut input = TickInput::new();
        for (_, seat, message) in example.sent.iter().filter(|(at, ..)| *at == t) {
            input = input.receive_text(*seat, message);
        }
        m.tick(input);
        for (_, seat, expected) in example
            .snapshots
            .iter()
            .filter(|(at, _, text)| *at == t && !at_turn_end(text) && !at_fever_turn_end(text))
        {
            let actual = GameMessage::Spectate(Box::new(m.snapshot(*seat).unwrap())).to_text();
            assert_eq!(&actual, expected, "Tick {t} Seat {seat}");
            compared += 1;
        }
    }
    assert_eq!(compared, 17);
}

fn at_fever_turn_end(snapshot: &str) -> bool {
    (52..=55).any(|phase| snapshot.starts_with(&format!("spectate|{phase}|")))
}

/// Puyolib's own next-list seed in the pre-game fixtures (CPU seed 1).
const PUYOLIB_PREGAME_SEED: u32 = 41702;

fn pregame_text(kind: RuleSetKind, options: &RoomOptions, state: PreGame) -> String {
    GameMessage::Spectate(Box::new(pregame_snapshot(kind, options, state))).to_text()
}

/// Before the first Match (a Room waiting for its second player, in
/// character select, or just after a Spectator took a Seat), a Seat's
/// snapshot is Legacy's byte for byte: IDLE, empty boards, 4 colours
/// whatever the Room says, the gauge as the Rule Set starts it and, in
/// Endless Fever VS, its 270 garbage.
#[test]
fn before_the_first_match_a_seat_snapshots_as_legacy_does() {
    let cases = [
        (
            "pregame-tsu",
            RuleSetKind::Tsu,
            RoomOptions {
                color_count: ColorCount::Fixed(3),
                ..RoomOptions::default()
            },
        ),
        (
            "pregame-fever",
            RuleSetKind::Fever,
            RoomOptions {
                initial_fever_count: 3,
                ..RoomOptions::default()
            },
        ),
        (
            "pregame-efvs",
            RuleSetKind::EndlessFeverVs,
            RoomOptions::default(),
        ),
    ];
    for (name, kind, options) in cases {
        let example = spectate_fixture(name);
        assert_eq!(example.snapshots.len(), 2, "{name}");
        let waiting = PreGame::Waiting {
            seed: PUYOLIB_PREGAME_SEED,
        };
        for (_, seat, expected) in &example.snapshots {
            assert_eq!(
                &pregame_text(kind, &options, waiting),
                expected,
                "{name} Seat {seat}"
            );
        }
    }
}

/// The first colour pick: PICKCOLORS with the agreed seed, the colours the
/// menu stands on, and a handicap pick's 12 garbage once it is made.
#[test]
fn the_first_colour_pick_snapshots_as_legacy_does() {
    let example = spectate_fixture("pregame-colour-pick");
    let options = RoomOptions {
        color_count: ColorCount::PlayersChoose,
        ..RoomOptions::default()
    };
    let at = |tick: u32, seat: usize| {
        &example
            .snapshots
            .iter()
            .find(|(t, s, _)| *t == tick && *s == seat)
            .expect("snapshot in the fixture")
            .2
    };
    let text = |state| pregame_text(RuleSetKind::Tsu, &options, state);
    let waiting = PreGame::Waiting {
        seed: PUYOLIB_PREGAME_SEED,
    };
    let pick = |highlight, picked| PreGame::PickingColors {
        seed: 5,
        highlight,
        picked,
        colors_before_menu: None,
    };
    assert_eq!(&text(waiting), at(0, 0));
    assert_eq!(&text(waiting), at(0, 1));
    assert_eq!(&text(pick(4, false)), at(30, 0));
    assert_eq!(&text(pick(0, false)), at(30, 1));
    assert_eq!(&text(pick(4, true)), at(600, 0));
    assert_eq!(&text(pick(0, false)), at(600, 1));
}

/// A later colour pick, after a Match of 3 colours: PICKCOLORS with the newly
/// agreed seed and empty boards, but until the menu sets the colours (its
/// 24th frame, or a move of the highlight) the Seat still has the previous
/// Match's.
#[test]
fn a_later_colour_pick_snapshots_as_legacy_does() {
    let example = spectate_fixture("later-colour-pick");
    assert_eq!(example.snapshots.len(), 10);
    let options = RoomOptions {
        color_count: ColorCount::PlayersChoose,
        ..RoomOptions::default()
    };
    let at = |tick: u32, seat: usize| {
        &example
            .snapshots
            .iter()
            .find(|(t, s, _)| *t == tick && *s == seat)
            .expect("snapshot in the fixture")
            .2
    };
    let text = |highlight, picked, colors_before_menu| {
        pregame_text(
            RuleSetKind::Tsu,
            &options,
            PreGame::PickingColors {
                seed: 77,
                highlight,
                picked,
                colors_before_menu,
            },
        )
    };
    for tick in [0, 1] {
        assert_eq!(&text(4, false, Some(3)), at(tick, 0), "Tick {tick}");
        assert_eq!(&text(2, false, Some(3)), at(tick, 1), "Tick {tick}");
    }
    for tick in [24, 30] {
        assert_eq!(&text(4, false, None), at(tick, 0), "Tick {tick}");
        assert_eq!(&text(2, false, None), at(tick, 1), "Tick {tick}");
    }
    assert_eq!(&text(4, true, None), at(600, 0));
    assert_eq!(&text(2, false, None), at(600, 1));
}
