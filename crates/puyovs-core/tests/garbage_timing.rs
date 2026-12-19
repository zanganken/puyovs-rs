//! When a Remote Seat's garbage came due on its peer's client, as far as this
//! client can tell, and what that changes: only the desync check of the
//! peer's `g`/`n`, never what drops.

mod common;

use common::*;
use puyovs_core::conformance;
use puyovs_core::game::{
    Diagnostic, Event, Match, MatchSetup, Phase, Problem, RoomOptions, RoundTripMargin,
    RuleSetKind, SeatSetup, TickInput, TickOutput,
};
use puyovs_core::message::GameMessage;

const RED: (i32, i32) = (0, 0);
const GREEN: (i32, i32) = (1, 1);

/// A Match this client only watches: Remote Seats 0 and 1. Each Seat's
/// peer confirms the other Seat's `g`/`n` with `d`, `round_trip` Ticks
/// after this client played it, or before it when negative.
struct Watched {
    m: Match,
    round_trip: i32,
    /// Round trips each Seat's peer takes in turn, when they vary.
    round_trips: Vec<i32>,
    acks_sent: [usize; 2],
    acks_due: Vec<(u32, usize)>,
    log: Vec<TickOutput>,
    /// Both Seats' game state after each Tick.
    states: Vec<String>,
}

impl Watched {
    fn new(round_trip: i32) -> Self {
        Self::with_round_trips(vec![round_trip])
    }

    /// Each Seat's peer takes these round trips in turn (all `>= 0`).
    fn with_round_trips(round_trips: Vec<i32>) -> Self {
        let mut w = Self {
            m: Match::new(MatchSetup {
                rule_set: RuleSetKind::Tsu,
                options: RoomOptions::default(),
                seed: 6,
                seats: vec![SeatSetup::remote(1), SeatSetup::remote(2)],
            }),
            round_trip: round_trips[0],
            round_trips,
            acks_sent: [0; 2],
            acks_due: Vec::new(),
            log: Vec::new(),
            states: Vec::new(),
        };
        w.until(|m| (0..2).all(|s| m.view().seat(s).phase() == Phase::WaitGarbage));
        w.drop_message(0, GameMessage::NoGarbage);
        w.drop_message(1, GameMessage::NoGarbage);
        w
    }

    fn tick(&mut self) -> u32 {
        self.tick_with(vec![])
    }

    /// One Tick in which each `(seat, message)` arrives. Returns the Tick.
    fn tick_with(&mut self, messages: Vec<(usize, GameMessage)>) -> u32 {
        let t = self.m.view().tick();
        let mut input = TickInput::new();
        for (seat, msg) in messages {
            input = input.receive(seat, msg);
        }
        for &(_, seat) in self.acks_due.iter().filter(|(due, _)| *due == t) {
            input = input.receive(seat, GameMessage::Ack);
        }
        let out = self.m.tick(input);
        if self.round_trip >= 0 {
            for o in out
                .messages
                .iter()
                .filter(|o| o.message == GameMessage::Ack)
            {
                let to = 1 - o.seat;
                let rtt = self.round_trips[self.acks_sent[to] % self.round_trips.len()];
                self.acks_sent[to] += 1;
                self.acks_due.push((t + rtt as u32, to));
            }
        }
        self.log.push(out);
        self.states.push(game_state(&self.m));
        t
    }

    fn until(&mut self, done: impl Fn(&Match) -> bool) {
        for _ in 0..2000 {
            if done(&self.m) {
                return;
            }
            self.tick();
        }
        panic!("never happened");
    }

    /// Seat `seat`'s `g` or `n`. With a negative round trip, the other
    /// Seat's peer confirms it before it arrives here.
    fn drop_message(&mut self, seat: usize, message: GameMessage) {
        self.until(|m| m.view().seat(seat).phase() == Phase::WaitGarbage);
        if self.round_trip < 0 {
            self.tick_with(vec![(1 - seat, GameMessage::Ack)]);
            for _ in 1..-self.round_trip {
                self.tick();
            }
        }
        self.tick_with(vec![(seat, message)]);
    }

    /// One turn of Seat `seat`: its `p` (a pair at two cells), then `n`.
    fn turn(&mut self, seat: usize, colors: (i32, i32), a: (i32, i32), b: (i32, i32)) {
        self.tick_with(vec![(seat, remote_place(colors, a, b))]);
        self.drop_message(seat, GameMessage::NoGarbage);
    }

    /// Seat 1 places three red pairs that pop as one group of 6 on the
    /// third `p` (180 points: 2 garbage on Seat 0, 40 left over), with a
    /// green pair at the side so its field is never all clear. Its `n` for
    /// that last turn is still to come.
    fn seat_1_pops_six_reds(&mut self) {
        self.turn(1, GREEN, (5, 0), (5, 1));
        self.turn(1, RED, (0, 0), (0, 1));
        self.turn(1, RED, (2, 0), (2, 1));
        self.tick_with(vec![(1, remote_place(RED, (1, 0), (1, 1)))]);
    }

    fn ready(&self, seat: usize) -> i32 {
        self.m.view().seat(seat).garbage().ready
    }

    /// Ticks until Seat 0's garbage is due, then `after - 1` more: the next
    /// Tick is `after` Ticks after it came due.
    fn after_seat_0_due(&mut self, after: u32) {
        self.until(|m| m.view().seat(0).garbage().ready > 0);
        for _ in 1..after {
            self.tick();
        }
    }

    /// The desyncs about Seat 0's `g`/`n` so far.
    fn drop_desyncs(&self) -> Vec<Problem> {
        events(&self.log)
            .into_iter()
            .filter_map(|e| match e {
                Event::Diagnostic(Diagnostic {
                    seat: 0, problem, ..
                }) => Some(problem),
                _ => None,
            })
            .filter(|p| {
                matches!(
                    p,
                    Problem::Desync {
                        received: GameMessage::NoGarbage | GameMessage::Garbage { .. },
                        ..
                    }
                )
            })
            .collect()
    }
}

/// Seat 1 pops six reds, which puts garbage due on Seat 0; Seat 0's `p`
/// arrives `after` Ticks later, then its `n`.
fn watched_n_after_garbage_came_due(round_trip: i32, after: u32) -> Watched {
    watched_n_with_round_trips(vec![round_trip], after)
}

fn watched_n_with_round_trips(round_trips: Vec<i32>, after: u32) -> Watched {
    let mut w = Watched::with_round_trips(round_trips);
    w.seat_1_pops_six_reds();
    w.after_seat_0_due(after);
    w.tick_with(vec![(0, remote_place(GREEN, (5, 0), (5, 1)))]);
    w.drop_message(0, GameMessage::NoGarbage);
    w
}

#[test]
fn a_spectator_measures_each_peers_round_trip_against_the_other_seats_drops() {
    // Each peer confirms the other Seat's drops 10 Ticks after they are
    // played here: garbage due 9 Ticks before the `p` was not yet due on
    // the peer's client, so its `n` is right.
    assert_eq!(
        watched_n_after_garbage_came_due(10, 9).drop_desyncs(),
        vec![]
    );
    let late = watched_n_after_garbage_came_due(10, 10).drop_desyncs();
    assert!(
        matches!(
            late.as_slice(),
            [Problem::Desync {
                computed: GameMessage::Garbage { amount: 2 },
                ..
            }]
        ),
        "{late:?}"
    );
}

#[test]
fn a_d_that_arrives_before_its_drop_is_a_negative_round_trip() {
    // Seat 0's peer confirms each of Seat 1's drops 5 Ticks before this
    // client hears of it: it saw the garbage come due before this client
    // did, so garbage due 1 Tick before its `p` was due there too.
    let early = watched_n_after_garbage_came_due(-5, 1).drop_desyncs();
    assert!(
        matches!(
            early.as_slice(),
            [Problem::Desync {
                computed: GameMessage::Garbage { amount: 2 },
                ..
            }]
        ),
        "{early:?}"
    );
}

/// Seat 1 pops six reds twice: 2 garbage come due on Seat 0, which places
/// long after (not forgiven), then 3 more while it waits to drop. Its `g|2`
/// arrives `after` Ticks after the 3 came due.
fn watched_g_after_more_came_due(after: u32) -> Watched {
    watched_g_with_round_trip(10, after)
}

fn watched_g_with_round_trip(round_trip: i32, after: u32) -> Watched {
    let mut w = Watched::new(round_trip);
    w.seat_1_pops_six_reds();
    w.after_seat_0_due(30);
    w.tick_with(vec![(0, remote_place(GREEN, (5, 0), (5, 1)))]);
    w.until(|m| m.view().seat(0).phase() == Phase::WaitGarbage);
    w.drop_message(1, GameMessage::NoGarbage);
    w.turn(1, RED, (0, 0), (0, 1));
    w.turn(1, RED, (2, 0), (2, 1));
    w.tick_with(vec![(1, remote_place(RED, (1, 0), (1, 1)))]);
    w.until(|m| m.view().seat(0).garbage().ready > 2);
    assert_eq!(w.ready(0), 5);
    for _ in 1..after {
        w.tick();
    }
    w.drop_message(0, GameMessage::Garbage { amount: 2 });
    w
}

#[test]
fn garbage_due_less_than_a_round_trip_before_a_g_is_not_in_it() {
    // The peer had not yet seen the second pop when it dropped: 2 is right.
    assert_eq!(watched_g_after_more_came_due(9).drop_desyncs(), vec![]);
    // A round trip later, it had: all 5 should have dropped.
    let late = watched_g_after_more_came_due(10).drop_desyncs();
    assert!(
        matches!(
            late.as_slice(),
            [Problem::Desync {
                computed: GameMessage::Garbage { amount: 5 },
                ..
            }]
        ),
        "{late:?}"
    );
}

fn full_margins(problems: &[Problem]) -> Vec<Option<RoundTripMargin>> {
    problems
        .iter()
        .map(|p| match p {
            Problem::Desync {
                round_trip_margin, ..
            } => *round_trip_margin,
            _ => unreachable!(),
        })
        .collect()
}

fn margins(problems: &[Problem]) -> Vec<Option<u32>> {
    full_margins(problems)
        .into_iter()
        .map(|m| m.map(|m| m.ticks))
        .collect()
}

#[test]
fn a_spectator_seat_with_jittery_round_trips_is_inconclusive_within_the_spread() {
    // Seat 0's peer takes 4 and 10 Ticks in turn: the last round trip is
    // 10, and they spread over 6. Garbage due 12 Ticks before the `p` is 3
    // Ticks from forgiven: inside the spread, so it could be jitter.
    let w = watched_n_with_round_trips(vec![4, 10], 12);
    let m = full_margins(&w.drop_desyncs());
    let [Some(m)] = m[..] else { panic!("{m:?}") };
    assert_eq!(
        m,
        RoundTripMargin {
            ticks: 3,
            spectator_spread: Some(6)
        }
    );
    assert!(conformance::inconclusive(&m));
}

#[test]
fn a_spectator_seat_with_stable_round_trips_desyncs_two_ticks_off() {
    let at = |after| {
        let m = full_margins(&watched_n_after_garbage_came_due(10, after).drop_desyncs());
        let [Some(m)] = m[..] else { panic!("{m:?}") };
        m
    };
    let one_off = at(10);
    assert_eq!(
        one_off,
        RoundTripMargin {
            ticks: 1,
            spectator_spread: Some(0)
        }
    );
    assert!(conformance::inconclusive(&one_off));
    let two_off = at(11);
    assert_eq!(two_off.ticks, 2);
    assert!(!conformance::inconclusive(&two_off));
}

#[test]
fn a_desync_says_how_far_the_round_trip_is_from_explaining_it() {
    // Garbage due 10 Ticks before the `p`, with a round trip of 10: one
    // more Tick of round trip and it was forgiven; 12 Ticks, three more.
    let n_at = |after| margins(&watched_n_after_garbage_came_due(10, after).drop_desyncs());
    assert_eq!(n_at(10), [Some(1)]);
    assert_eq!(n_at(12), [Some(3)]);
    // The same for the garbage left out of a `g`.
    let g_at = |after| margins(&watched_g_after_more_came_due(after).drop_desyncs());
    assert_eq!(g_at(10), [Some(1)]);
    assert_eq!(g_at(13), [Some(4)]);
}

#[test]
fn a_desync_no_round_trip_explains_has_no_margin() {
    // The peer dropped 4 when 2 was all that was ever due.
    let mut w = Watched::new(10);
    w.seat_1_pops_six_reds();
    w.after_seat_0_due(30);
    w.tick_with(vec![(0, remote_place(GREEN, (5, 0), (5, 1)))]);
    w.drop_message(0, GameMessage::Garbage { amount: 4 });
    assert_eq!(margins(&w.drop_desyncs()), [None]);
}

/// Every Seat's Phase, board, piece, next pairs, score, garbage and result.
fn game_state(m: &Match) -> String {
    let v = m.view();
    (0..v.seat_count())
        .map(|i| {
            let s = v.seat(i);
            let cells: Vec<_> = (0..6)
                .flat_map(|x| (0..14).map(move |y| (x, y)))
                .map(|(x, y)| s.cell(x, y))
                .collect();
            format!(
                "{:?} {:?} {:?} {:?} {} {:?} {} {} {} {} {:?}",
                s.phase(),
                cells,
                s.piece(),
                s.next_pairs(),
                s.score(),
                s.garbage(),
                s.turns(),
                s.chain(),
                s.won(),
                s.lost(),
                s.queued_messages(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_round_trip_changes_only_the_desync_check_never_the_game() {
    // The same messages at the same Ticks, with `d` at once, soon or late:
    // the round trip moves the desyncs, and nothing else. Seat 0's `g|2`
    // comes 5 Ticks after 3 more came due, and its `p` came 30 Ticks after
    // the first 2 did.
    let runs: Vec<Watched> = [0, 10, 40]
        .into_iter()
        .map(|rtt| watched_g_with_round_trip(rtt, 5))
        .collect();
    let computed: Vec<_> = runs
        .iter()
        .map(|w| match w.drop_desyncs().as_slice() {
            [] => None,
            [Problem::Desync { computed, .. }] => Some(computed.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        computed,
        [
            Some(GameMessage::Garbage { amount: 5 }),
            None,
            Some(GameMessage::NoGarbage)
        ]
    );
    for w in &runs[1..] {
        assert_eq!(w.states.len(), runs[0].states.len());
        for (t, (a, b)) in w.states.iter().zip(&runs[0].states).enumerate() {
            assert_eq!(a, b, "Tick {t}");
        }
    }
}
