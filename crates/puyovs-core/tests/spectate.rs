//! Rebuilding a Match from Legacy's `spectate|` snapshots, as a Spectator
//! who joins a Legacy-only Match does.

mod common;

use common::*;
use puyovs_core::game::{Event, Match, TickInput, TickOutput};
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

/// The first Tick after `after` at which Seat `seat` sent a message
/// starting with one of `kinds`.
fn next_sent(example: &LegacySpectateExample, seat: usize, after: u32, kinds: &[char]) -> u32 {
    example
        .sent
        .iter()
        .find(|(t, s, m)| *t > after && *s == seat && m.starts_with(kinds))
        .expect("a later message")
        .0
}

#[test]
fn each_seat_catches_up_at_its_next_placement_or_garbage_message() {
    let example = legacy_spectate_example();
    // Rebuilt with Seat 0 steering and Seat 1 mid-chain; Seat 0's garbage
    // falling and Seat 1 steering; Seat 0 mid-chain and Seat 1 steering.
    // A chain's attack still to come is not in a snapshot, so after the
    // last the other Seat's garbage is only best effort.
    for (rebuilt, exact) in [(3120, true), (3180, true), (3640, false)] {
        let mut m = rebuilt_at(&example, rebuilt);
        let expected =
            [0, 1].map(|seat| Some(next_sent(&example, seat, rebuilt, &['p', 'g', 'n'])));

        let mut caught_up = [None, None];
        let mut snapshots = Vec::new();
        let log = follow(&mut m, &example, rebuilt, 3870, |t, m| {
            for (seat, at) in caught_up.iter_mut().enumerate() {
                if at.is_none() && !m.view().seat(seat).catching_up() {
                    *at = Some(t);
                }
            }
            for (_, seat, _) in example.snapshots.iter().filter(|(at, ..)| *at == t) {
                let text = GameMessage::Spectate(Box::new(m.snapshot(*seat).unwrap())).to_text();
                snapshots.push((t, *seat, text));
            }
        });
        assert_eq!(caught_up, expected, "rebuilt at {rebuilt}");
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
            .filter(|(t, ..)| *t > rebuilt)
            .cloned()
            .collect();
        assert_eq!(snapshots, legacy, "rebuilt at {rebuilt}");
    }
}

#[test]
fn a_snapshot_rebuilds_only_a_remote_seat() {
    use puyovs_core::game::{MatchSetup, RoomOptions, RuleSetKind, SeatSetup, SnapshotError};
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
