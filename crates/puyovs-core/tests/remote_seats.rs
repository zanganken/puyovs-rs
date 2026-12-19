//! Remote Seats through the `Match` interface: bad peer input, a peer
//! leaving, and seeking a replay.

mod common;

use std::path::PathBuf;

use common::*;
use puyovs_core::game::{
    Buttons, Diagnostic, Event, Match, Phase, Problem, PuyoKind, Recipient, RoomOptions, TickInput,
    TickOutput,
};
use puyovs_core::message::GameMessage;
use puyovs_core::replay::ReplayPlayer;
use puyovs_core::rvs::Replay;

fn diagnostics(log: &[TickOutput]) -> Vec<Diagnostic> {
    events(log)
        .into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d),
            _ => None,
        })
        .collect()
}

fn acks(log: &[TickOutput]) -> usize {
    log.iter()
        .flat_map(|o| &o.messages)
        .filter(|o| o.seat == 1 && o.message == GameMessage::Ack)
        .count()
}

/// A two-Seat Match whose Remote Seat is waiting for its first `g`/`n`.
fn waiting() -> puyovs_core::game::Match {
    let mut m = two_seat(6, RoomOptions::default());
    run_until(&mut m, 200, |m| {
        m.view().seat(1).phase() == Phase::WaitGarbage
    });
    m
}

#[test]
fn unreadable_garbage_reads_as_zero_like_legacy() {
    // Legacy's `sscanf("g|%i")` reads nothing from `g|abc`: 0 garbage, `d`.
    let mut m = waiting();
    let mut log = vec![m.tick(TickInput::new().receive_text(1, "g|abc"))];
    log.extend(run_until(&mut m, 5, |_| false));
    assert!(matches!(
        diagnostics(&log)[0],
        Diagnostic {
            seat: 1,
            message: Some(0),
            problem: Problem::Malformed { .. }
        }
    ));
    assert_eq!(acks(&log), 1);
    assert_eq!(nuisance(&m, 1), 0);
    assert_ne!(m.view().seat(1).phase(), Phase::WaitGarbage);
}

#[test]
fn unreadable_text_blocks_the_queue_like_legacy() {
    let mut m = waiting();
    let mut log = vec![
        m.tick(
            TickInput::new()
                .receive_text(1, "zzz|1")
                .receive(1, GameMessage::NoGarbage),
        ),
    ];
    log.extend(run_until(&mut m, 300, |_| false));
    assert_eq!(diagnostics(&log).len(), 1);
    let remote = m.view().seat(1);
    assert_eq!(remote.phase(), Phase::WaitGarbage);
    assert_eq!(remote.queued_messages(), 2);
}

#[test]
fn illegal_placements_place_only_what_fits() {
    let mut m = waiting();
    // Off the board, then a colour that is no puyo colour.
    let mut log = vec![send_remote(
        &mut m,
        [
            GameMessage::NoGarbage,
            remote_place((0, 1), (9, 3), (2, 0)),
            GameMessage::NoGarbage,
            remote_place((7, 3), (4, 0), (4, 1)),
        ],
    )];
    log.extend(run_until(&mut m, 300, |_| false));
    let illegal = diagnostics(&log)
        .into_iter()
        .filter(|d| matches!(d.problem, Problem::Illegal { .. }))
        .count();
    assert_eq!(illegal, 2);
    let remote = m.view().seat(1);
    assert_eq!(remote.turns(), 2);
    let kinds: Vec<_> = [(2, 0), (4, 0), (4, 1)]
        .into_iter()
        .map(|(x, y)| remote.cell(x, y).map(|p| p.kind))
        .collect();
    // The green landed; colour 7 placed nothing, so the yellow above it
    // fell to the floor.
    assert_eq!(
        kinds,
        [
            Some(PuyoKind::Color(puyovs_core::game::Color::Green)),
            Some(PuyoKind::Color(puyovs_core::game::Color::Yellow)),
            None,
        ]
    );
}

#[test]
fn out_of_range_garbage_drops_nothing_or_thirty() {
    let mut m = waiting();
    send_remote(
        &mut m,
        [
            GameMessage::Garbage { amount: -5 },
            remote_place((0, 1), (0, 0), (0, 1)),
            GameMessage::Garbage { amount: i32::MAX },
        ],
    );
    run_until(&mut m, 300, |_| false);
    assert_eq!(nuisance(&m, 1), 30);
}

#[test]
fn messages_for_no_remote_seat_are_ignored() {
    let mut m = two_seat(6, RoomOptions::default());
    let out = m.tick(
        TickInput::new()
            .receive(0, GameMessage::NoGarbage)
            .receive(9, GameMessage::Lose)
            .receive(1, GameMessage::Select { character: 3 })
            .leave(0),
    );
    let d = diagnostics(&[out]);
    assert_eq!(d.len(), 4);
    assert!(d.iter().all(|d| d.problem == Problem::Ignored));
    assert!(!m.view().seat(0).lost());
}

#[test]
fn a_placement_unlike_the_simulation_is_a_desync() {
    let mut m = waiting();
    // Seed 6 deals (G,R) first; this `p` says red and red.
    let log: Vec<_> = std::iter::once(send_remote(
        &mut m,
        [GameMessage::NoGarbage, remote_place((0, 0), (0, 0), (0, 1))],
    ))
    .chain(run_until(&mut m, 10, |_| false))
    .collect();
    let d = diagnostics(&log);
    assert_eq!(d.len(), 1);
    let Problem::Desync {
        computed: GameMessage::Place(p),
        ..
    } = &d[0].problem
    else {
        panic!("{d:?}");
    };
    assert_eq!((p.color1, p.color2), (1, 0));
    // The peer's word goes: red and red are on the field.
    let remote = m.view().seat(1);
    assert_eq!(
        remote.cell(0, 1).unwrap().kind,
        PuyoKind::Color(puyovs_core::game::Color::Red)
    );
}

#[test]
fn any_peer_input_never_panics() {
    // A small fixed LCG drives random texts and typed messages.
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % n
    };
    let pieces = [
        "p",
        "g",
        "n",
        "l",
        "m",
        "q",
        "fo",
        "d",
        "o",
        "x",
        "",
        "|",
        "-",
        "9",
        "2147483648",
        "0x7f",
        "010",
    ];
    let mut m = two_seat(6, RoomOptions::default());
    for _ in 0..5000 {
        let mut input = TickInput::new();
        if next(3) == 0 {
            let text: Vec<&str> = (0..next(20))
                .map(|_| pieces[next(pieces.len() as u64) as usize])
                .collect();
            input = input.receive_text(1, &text.join("|"));
        }
        if next(20) == 0 {
            let v: Vec<i32> = (0..6).map(|_| (next(40) as i32) - 15).collect();
            let msg = match next(5) {
                0 => remote_place((v[0], v[1]), (v[2], v[3]), (v[4], v[5])),
                1 => GameMessage::Garbage { amount: v[0] * 10 },
                2 => GameMessage::NoGarbage,
                3 => GameMessage::Ack,
                _ => GameMessage::Lose,
            };
            input = input.receive(1, msg);
        }
        m.tick(input.hold(0, puyovs_core::game::Buttons::DOWN));
    }
}

#[test]
fn a_seat_whose_peer_leaves_loses_and_nobody_waits_on_it() {
    let mut m = two_seat(6, RoomOptions::default());
    // Two local drops unconfirmed by the Remote Seat, which then leaves.
    place(&mut m, 0, 0);
    let out = m.tick(TickInput::new().leave(1));
    assert!(events(&[out]).contains(&Event::Lost { seat: 1 }));
    assert!(m.view().seat(1).lost());
    run_until(&mut m, 5, |_| false);
    assert!(m.view().seat(0).won());
    // Messages from a peer that left are ignored.
    let out = m.tick(TickInput::new().receive(1, GameMessage::NoGarbage));
    assert_eq!(diagnostics(&[out])[0].problem, Problem::Ignored);
}

#[test]
fn a_remote_loss_is_confirmed_to_that_peer_alone() {
    let mut m = waiting();
    // Twelve pieces in the spawn column top the Remote Seat out.
    let mut msgs = Vec::new();
    for y in 0..6 {
        msgs.push(GameMessage::NoGarbage);
        msgs.push(remote_place((y % 2, y % 2), (2, 2 * y), (2, 2 * y + 1)));
    }
    msgs.extend([GameMessage::NoGarbage, GameMessage::Lose]);
    let mut log = vec![send_remote(&mut m, msgs)];
    log.extend(run_until(&mut m, 2000, |m| m.view().seat(1).lost()));
    log.extend(run_until(&mut m, 5, |_| false));
    assert!(m.view().seat(1).lost());
    let confirm: Vec<_> = log
        .iter()
        .flat_map(|o| &o.messages)
        .filter(|o| o.message == GameMessage::LoseAck)
        .collect();
    assert_eq!(confirm.len(), 1);
    assert_eq!(confirm[0].to, Recipient::Peer(1));
    assert!(m.view().seat(0).won());
}

#[test]
fn a_local_loss_is_final_once_the_peer_confirms_it() {
    let mut m = two_seat(6, RoomOptions::default());
    let mut log = Vec::new();
    for _ in 0..7 {
        if m.view().seat(0).lost() {
            break;
        }
        // Confirm each drop so the Local Seat never stalls.
        log.push(send_remote(&mut m, [GameMessage::Ack]));
        log.extend(run_until(&mut m, 900, |m| {
            phase(m) == Phase::Move || m.view().seat(0).lost()
        }));
        while phase(&m) == Phase::Move {
            log.push(m.tick(hold(puyovs_core::game::Buttons::DOWN)));
        }
    }
    log.extend(run_until(&mut m, 900, |m| m.view().seat(0).lost()));
    assert!(messages(&log).contains(&GameMessage::Lose));
    run_until(&mut m, 100, |_| false);
    assert!(!m.view().seat(1).won());
    send_remote(&mut m, [GameMessage::LoseAck]);
    run_until(&mut m, 5, |_| false);
    assert!(m.view().seat(1).won());
}

fn fixture(name: &str) -> Replay {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/rvs")
        .join(format!("{name}.rvs"));
    Replay::read(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn replay_player_seeks_to_the_same_match_as_playing_through() {
    // The player-recorded one has a Replayed Seat, steered by held Buttons.
    for name in ["tsu-2p-spectator-standard", "tsu-2p-player-standard"] {
        let replay = fixture(name);
        let mut straight = ReplayPlayer::new(&replay).unwrap();
        let mut seeking = straight.clone();
        seeking.seek(2000);
        for target in [1300, 700, 1300, 0, 2300] {
            seeking.seek(target);
            let mut fresh = straight.clone();
            fresh.seek(target);
            assert_eq!(seeking.current(), fresh.current(), "{name} Tick {target}");
        }
        while straight.view().tick() < 2300 {
            straight.tick();
        }
        assert_eq!(seeking.current(), straight.current(), "{name}");
    }
}

#[test]
fn replay_player_reports_what_it_cannot_play() {
    // An offline Rule Set (9, Excavation): a Fever replay stands in for one.
    let mut replay = fixture("fever-2p-1");
    replay.rules.rule_set = 9;
    assert!(ReplayPlayer::new(&replay).is_err());
}

#[test]
fn replay_player_plays_endless_fever_vs() {
    // The corpus has no Endless Fever VS replay (8), so a Fever one stands
    // in for it; the golden trace `efvs-default` proves the play itself.
    let mut replay = fixture("fever-2p-1");
    replay.rules.rule_set = 8;
    let mut player = ReplayPlayer::new(&replay).expect("Endless Fever VS is supported");
    player.tick();
    assert_eq!(player.view().seat(0).garbage().ready, 270);
}

/// The peer of Remote Seat 1, confirming each `g`/`n` of Local Seat 0 with
/// `d` a fixed round trip later.
struct Peer {
    round_trip: u32,
    acks_due: Vec<u32>,
}

impl Peer {
    fn tick(&mut self, m: &mut Match, held: Buttons) -> TickOutput {
        self.tick_with(m, held, [])
    }

    /// One Tick in which Seat 1 also receives `messages`.
    fn tick_with(
        &mut self,
        m: &mut Match,
        held: Buttons,
        messages: impl IntoIterator<Item = GameMessage>,
    ) -> TickOutput {
        let t = m.view().tick();
        let mut input = TickInput::new().hold(0, held);
        for msg in messages {
            input = input.receive(1, msg);
        }
        for _ in self.acks_due.iter().filter(|&&due| due == t) {
            input = input.receive(1, GameMessage::Ack);
        }
        let out = m.tick(input);
        for o in &out.messages {
            if o.seat == 0
                && matches!(
                    o.message,
                    GameMessage::Garbage { .. } | GameMessage::NoGarbage
                )
            {
                self.acks_due.push(t + self.round_trip);
            }
        }
        out
    }

    /// Steers Local Seat 0's piece to `column` and `rotation` and holds Down
    /// until it locks, as `place` does.
    fn place(&mut self, m: &mut Match, column: i32, rotation: u32) {
        while phase(m) != Phase::Move {
            self.tick(m, Buttons::NONE);
        }
        let turns: &[Buttons] = match rotation {
            0 => &[],
            1 => &[Buttons::A],
            2 => &[Buttons::A, Buttons::A],
            _ => &[Buttons::B],
        };
        for &b in turns {
            self.tick(m, b);
            self.tick(m, Buttons::NONE);
        }
        while axis(m).0 != column {
            let dir = if axis(m).0 < column {
                Buttons::RIGHT
            } else {
                Buttons::LEFT
            };
            self.tick(m, dir);
            self.tick(m, Buttons::NONE);
        }
        while phase(m) == Phase::Move {
            self.tick(m, Buttons::DOWN);
        }
    }
}

/// Seat 0 plays the two-chain while Remote Seat 1 waits for its first `p`,
/// with a round trip of 10 Ticks. The chain's garbage comes due on Seat 1;
/// its `p` arrives `after` Ticks later, then its `n`. Returns the
/// diagnostics about that `n`.
fn n_after_garbage_came_due(after: u32) -> Vec<Diagnostic> {
    let mut m = two_seat(6, RoomOptions::default());
    let mut peer = Peer {
        round_trip: 10,
        acks_due: Vec::new(),
    };
    while m.view().seat(1).phase() != Phase::WaitGarbage {
        peer.tick(&mut m, Buttons::NONE);
    }
    peer.tick_with(&mut m, Buttons::NONE, [GameMessage::NoGarbage]);
    for (column, rotation) in TWO_CHAIN {
        if m.view().seat(1).garbage().ready > 0 {
            break;
        }
        peer.place(&mut m, column, rotation);
    }
    while m.view().seat(1).garbage().ready <= 0 {
        peer.tick(&mut m, Buttons::NONE);
    }
    for _ in 1..after {
        peer.tick(&mut m, Buttons::NONE);
    }
    let mut log = vec![peer.tick_with(
        &mut m,
        Buttons::NONE,
        [remote_place((1, 0), (0, 0), (0, 1))],
    )];
    log.extend(run_until(&mut m, 200, |m| {
        m.view().seat(1).phase() == Phase::WaitGarbage
    }));
    log.push(send_remote(&mut m, [GameMessage::NoGarbage]));
    diagnostics(&log)
        .into_iter()
        .filter(|d| {
            matches!(
                &d.problem,
                Problem::Desync {
                    received: GameMessage::NoGarbage,
                    ..
                }
            )
        })
        .collect()
}

#[test]
fn garbage_due_less_than_a_round_trip_before_a_p_is_forgiven() {
    // The peer had not yet seen the chain end when it placed: forgiven, so
    // its `n` is what it should send.
    assert_eq!(n_after_garbage_came_due(9), vec![]);
    // A full round trip later, it had: the garbage should have dropped.
    let late = n_after_garbage_came_due(10);
    assert!(
        matches!(
            late.as_slice(),
            [Diagnostic {
                problem: Problem::Desync {
                    computed: GameMessage::Garbage { amount: 6 },
                    ..
                },
                ..
            }]
        ),
        "{late:?}"
    );
}
