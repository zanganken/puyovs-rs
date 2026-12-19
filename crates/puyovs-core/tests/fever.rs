//! The Fever Rule Sets' Legacy Rules, one test each (`docs/legacy-rules.md`).
//! Most drive Remote Seats with the messages a peer sends; where a value
//! comes from the Legacy Client, it is a literal written down from headless
//! Puyolib (the oracle in `crates/puyolib-oracle`) or from the Legacy Source.

mod common;

use common::remote_place;
use puyovs_core::game::{
    Buttons, Color, Event, Match, MatchSetup, Phase, PieceShape, RoomOptions, RuleSetKind,
    SeatSetup, TickInput, TickOutput,
};
use puyovs_core::message::GameMessage;

fn fever_options() -> RoomOptions {
    RoomOptions {
        target_point: 120,
        ..RoomOptions::default()
    }
}

fn new_match(kind: RuleSetKind, seed: u32, options: RoomOptions, seats: Vec<SeatSetup>) -> Match {
    Match::new(MatchSetup {
        rule_set: kind,
        options,
        seed,
        seats,
    })
}

fn remote(peer_id: u32, character: u8) -> SeatSetup {
    SeatSetup {
        character,
        ..SeatSetup::remote(peer_id)
    }
}

/// One Seat of Fever: a Remote Seat with peer id 1.
fn one_seat(kind: RuleSetKind, options: RoomOptions, character: u8) -> Match {
    new_match(kind, 1, options, vec![remote(1, character)])
}

fn phase(m: &Match, seat: usize) -> Phase {
    m.view().seat(seat).phase()
}

/// Ticks with nothing received until `done`, at most `limit` Ticks.
fn run_until(m: &mut Match, limit: u32, done: impl Fn(&Match) -> bool) -> Vec<TickOutput> {
    let mut log = Vec::new();
    for _ in 0..limit {
        if done(m) {
            return log;
        }
        log.push(m.tick(TickInput::new()));
    }
    assert!(done(m), "not reached in {limit} Ticks");
    log
}

fn receive(m: &mut Match, seat: usize, message: GameMessage) -> TickOutput {
    m.tick(TickInput::new().receive(seat, message))
}

/// A Seat's board as the oracle writes it (`SeatView::board_string`).
fn board(m: &Match, seat: usize) -> String {
    m.view().seat(seat).board_string()
}

fn next(m: &Match, seat: usize) -> String {
    m.view().seat(seat).next_string()
}

/// Seat 0's opening: its first `n`, then on to its first piece.
fn to_first_move(m: &mut Match) {
    receive(m, 0, GameMessage::NoGarbage);
    run_until(m, 400, |m| phase(m, 0) == Phase::Move);
}

/// Seat 0 places `p`, chains if it does, and takes `n` each time it waits
/// for garbage (twice when an all clear drops a fever chain): on to its
/// next piece, or to its `fe`/`fc` in fever.
fn turn(m: &mut Match, p: GameMessage) -> Vec<TickOutput> {
    let mut log = vec![receive(m, 0, p)];
    loop {
        log.extend(run_until(m, 600, |m| {
            matches!(
                phase(m, 0),
                Phase::WaitGarbage | Phase::CheckEndFeverOnline | Phase::Move
            )
        }));
        if phase(m, 0) != Phase::WaitGarbage {
            return log;
        }
        log.push(receive(m, 0, GameMessage::NoGarbage));
    }
}

/// Four vertical pairs: two greens in column 1, three reds and a green in
/// column 0, then a red and a green on top of column 1. The fourth red
/// pops, and the greens fall together into a second link, leaving the
/// field empty.
fn two_chain() -> [GameMessage; 4] {
    [
        remote_place((1, 1), (1, 0), (1, 1)),
        remote_place((0, 0), (0, 0), (0, 1)),
        remote_place((0, 1), (0, 2), (0, 3)),
        remote_place((0, 1), (1, 2), (1, 3)),
    ]
}

fn events(log: &[TickOutput]) -> Vec<Event> {
    log.iter().flat_map(|o| o.events.clone()).collect()
}

#[test]
fn fever_piece_rng() {
    // Headless Puyolib, seed 1: Arle deals doublets only; Rulue (17) deals
    // a quadruplet at turn 3, so every opening pair with two equal colours
    // is drawn again: (B, B) becomes (B, R).
    let m = new_match(
        RuleSetKind::Fever,
        1,
        fever_options(),
        vec![remote(1, 2), remote(2, 17)],
    );
    assert_eq!(next(&m, 0), "GBBBRR");
    assert_eq!(next(&m, 1), "GBBRYR");
    // Tsu deals from its pools instead.
    let tsu = new_match(
        RuleSetKind::Tsu,
        1,
        RoomOptions::default(),
        vec![remote(1, 2)],
    );
    assert_ne!(next(&tsu, 0), "GBBBRR");
}

#[test]
fn fever_rng_seeds() {
    // Headless Puyolib, seed 1, fever gauge full from the start: the first
    // fever chain of peer 1 and of peer 2, after it has fallen. Both deal
    // the same pieces.
    let mut m = new_match(
        RuleSetKind::Fever,
        1,
        RoomOptions {
            initial_fever_count: 7,
            ..fever_options()
        },
        vec![remote(1, 2), remote(2, 2)],
    );
    m.tick(
        TickInput::new()
            .receive(0, GameMessage::NoGarbage)
            .receive(1, GameMessage::NoGarbage),
    );
    run_until(&mut m, 400, |m| {
        phase(m, 0) == Phase::CheckEndFeverOnline && phase(m, 1) == Phase::CheckEndFeverOnline
    });
    assert_eq!(board(&m, 0), ".YGBRY.YYBBY..GGRR..GBRY.....Y.....R.....R");
    assert_eq!(board(&m, 1), "GBBYRRRGGBYYRRBYRRG....YG....YG.....R");
    assert_eq!(next(&m, 0), next(&m, 1));
}

#[test]
fn fever_chains() {
    // The same first fever chain as Legacy's, as in `fever_rng_seeds`, is
    // type 0 or another of the 4 types of 4-colour 5-link chains, turned by
    // the colour draw: as many puyos as Legacy's table holds.
    let mut m = one_seat(
        RuleSetKind::Fever,
        RoomOptions {
            initial_fever_count: 7,
            ..fever_options()
        },
        2,
    );
    receive(&mut m, 0, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::CheckEndFeverOnline);
    let puyos = board(&m, 0).chars().filter(|c| *c != '.').count();
    // The puyos in Legacy's 4-colour 5-link chains of types 0-3
    // (`feverChains[0..4][1][2]`).
    let sizes = [22, 21, 24, 24];
    assert!(
        sizes.contains(&puyos),
        "{puyos} puyos, table sizes {sizes:?}"
    );
    assert_eq!(m.view().seat(0).fever().chain_length, 5);
}

fn board_heights(m: &Match, seat: usize) -> [usize; 6] {
    let s = m.view().seat(seat);
    let mut h = [0; 6];
    for (x, h) in h.iter_mut().enumerate() {
        *h = (0..15).filter(|&y| s.cell(x as i32, y).is_some()).count();
    }
    h
}

#[test]
fn fever_chain_type_collapse() {
    // Fever 15th's first fever chains for 60 peers: each fits one of the 12
    // 4-colour 5-link types by its column heights. Types 5-11 are never
    // drawn, and type 0 is drawn about 8 times in 12.
    // The column heights of Legacy's 12 4-colour 5-link chains, once
    // fallen (`feverChains[type][1][2]`).
    const TYPES: [[usize; 6]; 12] = [
        [1, 4, 5, 5, 5, 2],
        [0, 2, 4, 4, 4, 7],
        [7, 3, 3, 3, 3, 5],
        [10, 5, 5, 2, 2, 0],
        [0, 4, 5, 5, 5, 2],
        [0, 2, 4, 5, 5, 4],
        [4, 3, 3, 4, 3, 4],
        [0, 4, 5, 5, 6, 1],
        [1, 4, 4, 5, 2, 5],
        [8, 8, 1, 2, 2, 0],
        [0, 0, 0, 2, 8, 11],
        [0, 6, 5, 7, 2, 0],
    ];
    let mut type0 = 0;
    for peer in 1..=60 {
        let mut m = new_match(
            RuleSetKind::Fever15,
            1,
            RoomOptions {
                initial_fever_count: 7,
                ..fever_options()
            },
            vec![remote(peer, 2)],
        );
        receive(&mut m, 0, GameMessage::NoGarbage);
        run_until(&mut m, 400, |m| phase(m, 0) == Phase::CheckEndFeverOnline);
        let h = board_heights(&m, 0);
        let fits: Vec<usize> = (0..12).filter(|&t| TYPES[t] == h).collect();
        assert!(
            fits.iter().any(|&t| t <= 4),
            "peer {peer}: heights {h:?} fit types {fits:?}"
        );
        if fits.contains(&0) {
            type0 += 1;
        }
    }
    assert!(type0 >= 30, "type 0 drawn {type0} times in 60");
}

#[test]
fn fever_garbage_cycle() {
    // Garbage falls in columns 0, 3, 2, 5, 1, 4, carrying on across drops.
    let mut m = one_seat(RuleSetKind::Fever, fever_options(), 2);
    receive(&mut m, 0, GameMessage::Garbage { amount: 3 });
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
    assert_eq!(board(&m, 0), "o.oo");
    receive(&mut m, 0, remote_place((0, 1), (4, 5), (4, 6)));
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::WaitGarbage);
    receive(&mut m, 0, GameMessage::Garbage { amount: 4 });
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
    // Columns 5, 1, 4 and 0 come next: 4 lands on the pair placed there.
    assert_eq!(board(&m, 0), "ooooRo".to_owned() + "o...G." + "....o");
}

#[test]
fn character_chain_power() {
    // The second link of four greens scores 40 x the Character's bonus for
    // a 2-chain (`chainBonusNormal`): Oshare Bones (12) has 11, Arle (2) 12.
    // Fever scales it by 699/999 (7 and 8) and gives the first link none (so
    // 1); Fever 15th uses it as it is, and 4 for the first link.
    let score = |kind, character| {
        let mut m = one_seat(kind, fever_options(), character);
        to_first_move(&mut m);
        for p in two_chain() {
            turn(&mut m, p);
        }
        m.view().seat(0).score()
    };
    assert_eq!(score(RuleSetKind::Fever, 12), 40 + 40 * 7);
    assert_eq!(score(RuleSetKind::Fever, 2), 40 + 40 * 8);
    assert_eq!(score(RuleSetKind::Fever15, 12), 40 * 4 + 40 * 11);
    assert_eq!(score(RuleSetKind::Fever15, 2), 40 * 4 + 40 * 12);
}

#[test]
fn character_drop_pattern() {
    // Accord's first eight pieces (`DropPattern.cpp`): doublet, triplet,
    // doublet, transposed triplet, doublet, triplet, doublet, big.
    let mut m = one_seat(RuleSetKind::Fever, fever_options(), 0);
    to_first_move(&mut m);
    let mut shapes = Vec::new();
    for t in 0..8 {
        shapes.push(m.view().seat(0).piece().expect("steering").shape);
        let x = t % 6;
        turn(&mut m, remote_place((t % 5, (t + 2) % 5), (x, 10), (x, 11)));
    }
    use PieceShape::*;
    assert_eq!(
        shapes,
        [
            Doublet, Triplet, Doublet, TripletR, Doublet, Triplet, Doublet, Big
        ]
    );
    // Tsu deals doublets only, whatever the Character.
    let mut tsu = new_match(
        RuleSetKind::Tsu,
        1,
        RoomOptions::default(),
        vec![remote(1, 0)],
    );
    to_first_move(&mut tsu);
    turn(&mut tsu, remote_place((0, 1), (0, 10), (0, 11)));
    assert_eq!(tsu.view().seat(0).piece().unwrap().shape, Doublet);
}

#[test]
fn fever_offset() {
    // Each `fo` fills the gauge by one, up to 7; Tsu has no gauge.
    let gauge = |kind, start| {
        let mut m = one_seat(
            kind,
            RoomOptions {
                initial_fever_count: start,
                ..fever_options()
            },
            2,
        );
        receive(&mut m, 0, GameMessage::FeverOffset);
        let one = m.view().seat(0).fever().count;
        receive(&mut m, 0, GameMessage::FeverOffset);
        (one, m.view().seat(0).fever().count)
    };
    assert_eq!(gauge(RuleSetKind::Fever, 0), (1, 2));
    assert_eq!(gauge(RuleSetKind::Fever15, 6), (7, 7));
    assert_eq!(gauge(RuleSetKind::Tsu, 0), (0, 0));
}

#[test]
fn fever_gauge_delay() {
    // The `fo` that fills the gauge comes with the turn's `n`: the Seat
    // waits in CHECKFEVER until the gauge shows full, on the 45th Tick.
    let mut m = one_seat(
        RuleSetKind::Fever,
        RoomOptions {
            initial_fever_count: 6,
            ..fever_options()
        },
        2,
    );
    to_first_move(&mut m);
    receive(&mut m, 0, remote_place((0, 1), (0, 0), (0, 1)));
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::WaitGarbage);
    let fo_tick = m.view().tick();
    m.tick(
        TickInput::new()
            .receive(0, GameMessage::FeverOffset)
            .receive(0, GameMessage::NoGarbage),
    );
    let log = run_until(&mut m, 100, |m| m.view().seat(0).fever().active);
    let started = fo_tick + log.len() as u32;
    assert_eq!(started, fo_tick + 44);
    assert!(events(&log).contains(&Event::FeverStarted { seat: 0 }));
}

#[test]
fn fever_end_messages() {
    // In fever, a Remote Seat waits after each turn for `fc` (the fever
    // goes on) or `fe` (it ends); an `fe` with fever time left is a desync,
    // and still ends the fever.
    let mut m = one_seat(
        RuleSetKind::Fever,
        RoomOptions {
            initial_fever_count: 7,
            ..fever_options()
        },
        2,
    );
    receive(&mut m, 0, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::CheckEndFeverOnline);
    for _ in 0..5 {
        m.tick(TickInput::new());
    }
    assert_eq!(phase(&m, 0), Phase::CheckEndFeverOnline);
    let out = receive(&mut m, 0, GameMessage::FeverContinue);
    assert!(
        out.events
            .iter()
            .all(|e| !matches!(e, Event::Diagnostic(_)))
    );
    run_until(&mut m, 10, |m| phase(m, 0) == Phase::WaitGarbage);
    assert!(m.view().seat(0).fever().active);

    receive(&mut m, 0, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
    turn(&mut m, remote_place((0, 1), (0, 12), (0, 13)));
    assert_eq!(phase(&m, 0), Phase::CheckEndFeverOnline);
    let mut log = vec![receive(&mut m, 0, GameMessage::FeverEnd)];
    log.extend(run_until(&mut m, 100, |m| {
        phase(m, 0) == Phase::WaitGarbage
    }));
    let ev = events(&log);
    assert!(
        ev.iter().any(|e| matches!(e, Event::Diagnostic(_))),
        "{ev:?}"
    );
    assert!(ev.contains(&Event::FeverEnded { seat: 0 }));
    assert!(!m.view().seat(0).fever().active);
}

/// Seat 0 in fever, steering its first piece over its first fever chain,
/// and a `p` that sets the chain off.
fn fever_trigger(options: RoomOptions) -> (Match, GameMessage) {
    let mut m = one_seat(
        RuleSetKind::Fever,
        RoomOptions {
            initial_fever_count: 7,
            ..options
        },
        2,
    );
    receive(&mut m, 0, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::CheckEndFeverOnline);
    receive(&mut m, 0, GameMessage::FeverContinue);
    run_until(&mut m, 10, |m| phase(m, 0) == Phase::WaitGarbage);
    receive(&mut m, 0, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
    for x in 0..6 {
        let top = (0..13)
            .find(|&y| m.view().seat(0).cell(x, y).is_none())
            .unwrap_or(13);
        for c in 0..4 {
            let p = remote_place((c, c), (x, top), (x, top + 1));
            let mut trial = m.clone();
            receive(&mut trial, 0, p.clone());
            let mut popped = false;
            for _ in 0..200 {
                if phase(&trial, 0) == Phase::DestroyPuyo {
                    popped = true;
                    break;
                }
                trial.tick(TickInput::new());
            }
            if popped {
                return (m, p);
            }
        }
    }
    panic!("no pair sets the fever chain off");
}

/// For each link of the chain `p` sets off: the Ticks from the one where
/// its groups pop to the one where its garbage animation starts, and from
/// that one to the one where it ends, both counted inclusively.
fn link_ticks(m: &mut Match, p: GameMessage, limit: u32) -> Vec<(u32, u32)> {
    receive(m, 0, p);
    let mut links = Vec::new();
    let (mut popped, mut garbage) = (None, None);
    for _ in 0..limit {
        let t = m.view().tick();
        let out = m.tick(TickInput::new());
        let now = phase(m, 0);
        if out.events.iter().any(|e| matches!(e, Event::Popped { .. })) {
            popped = Some(t);
        }
        match (popped, garbage) {
            (Some(_), None) if now == Phase::Garbage => garbage = Some(t),
            (Some(p), Some(g)) if now != Phase::Garbage => {
                links.push((g - p + 1, t - g + 1));
                popped = None;
                garbage = None;
            }
            _ => {}
        }
    }
    links
}

#[test]
fn fever_timings() {
    // Outside fever a group's attack comes on the 24th Tick from its pop,
    // and the garbage animation takes 21 Ticks; in fever, 10 and 11.
    let mut m = one_seat(RuleSetKind::Fever, fever_options(), 2);
    to_first_move(&mut m);
    let [a, b, c, d] = two_chain();
    for p in [a, b, c] {
        turn(&mut m, p);
    }
    assert_eq!(link_ticks(&mut m, d, 200), [(24, 21), (24, 21)]);
    let (mut m, p) = fever_trigger(fever_options());
    let links = link_ticks(&mut m, p, 150);
    assert!(links.len() >= 2, "{links:?}");
    assert!(links.iter().all(|&l| l == (10, 11)), "{links:?}");
}

#[test]
fn fever_attack_f64() {
    // In fever the attack is multiplied by the fever power, 192 % here,
    // which Legacy stores as the float 1.91999996. With the target point
    // making the first link worth 25 units, Build 31's extended precision
    // sends 25 x 1.91999996 = 47.99999... -> 47, where the Legacy Source's
    // float steps would round to 48.
    let options = RoomOptions {
        fever_power: 192,
        ..fever_options()
    };
    let first_link_score = {
        let (mut m, p) = fever_trigger(options);
        let before = m.view().seat(0).score();
        receive(&mut m, 0, p);
        run_until(&mut m, 200, |m| phase(m, 0) == Phase::DestroyPuyo);
        m.view().seat(0).score() - before
    };
    let target_point = first_link_score / 25;
    assert_eq!(first_link_score / target_point, 25);
    let (mut m, p) = fever_trigger(RoomOptions {
        target_point,
        ..options
    });
    let mut log = vec![receive(&mut m, 0, p)];
    log.extend(run_until(&mut m, 200, |m| phase(m, 0) == Phase::Garbage));
    let sent: Vec<i32> = events(&log)
        .into_iter()
        .filter_map(|e| match e {
            Event::AttackSent { amount, .. } => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [47]);
}

#[test]
fn all_clear_draw_in_fever() {
    // Outside fever, an all clear drops a 4-link fever chain on the field
    // and adds 5 seconds of fever time. Its type is drawn from the piece
    // stream, so the pieces dealt after it differ from the same Match's
    // without the all clear.
    let play = |all_clear: bool| {
        let mut m = one_seat(RuleSetKind::Fever, fever_options(), 2);
        to_first_move(&mut m);
        let [a, b, c, d] = two_chain();
        let mut log = Vec::new();
        for p in [a, b, c] {
            log.extend(turn(&mut m, p));
        }
        let last = if all_clear {
            d
        } else {
            remote_place((2, 3), (5, 0), (5, 1))
        };
        log.extend(turn(&mut m, last));
        (m, log)
    };
    let (cleared, log) = play(true);
    assert!(events(&log).contains(&Event::AllClear { seat: 0 }));
    assert!(!board(&cleared, 0).is_empty());
    assert_eq!(cleared.view().seat(0).fever().seconds, 15 * 60 + 5 * 60);
    let (plain, _) = play(false);
    assert_eq!(plain.view().seat(0).fever().seconds, 15 * 60);
    assert_ne!(next(&cleared, 0), next(&plain, 0));
}

#[test]
fn stale_opening_turns() {
    // A rematch: the recording player's Seat of a Fever 15th replay deals
    // its opening as Legacy did only with the previous Match's turn count,
    // which the ReplayPlayer finds from the recorded placements.
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/rvs/fever15-2p-1.rvs");
    let replay = puyovs_core::rvs::Replay::read(&std::fs::read(path).unwrap()).unwrap();
    let recorded: Vec<(i32, i32)> = replay.players[0]
        .messages
        .iter()
        .filter_map(|m| match &m.message {
            GameMessage::Place(p) => Some((p.color1, p.color2)),
            _ => None,
        })
        .take(3)
        .collect();
    let dealt = |setup: MatchSetup| -> Vec<(i32, i32)> {
        Match::new(setup)
            .view()
            .seat(0)
            .next_pairs()
            .into_iter()
            .map(|(a, b)| (a as i32, b as i32))
            .collect()
    };
    let setup = puyovs_core::replay::setup(&replay).unwrap();
    assert_ne!(setup.seats[0].previous_turns, 0);
    assert_eq!(dealt(setup.clone()), recorded);
    let mut fresh = setup;
    fresh.seats[0].previous_turns = 0;
    assert_ne!(dealt(fresh), recorded);
}

/// A Local Seat, and a peer's view of it: a Remote Seat fed everything the
/// Local Seat sends, in the same Tick.
struct Mirrored {
    local: Match,
    peer: Match,
}

impl Mirrored {
    fn tick(&mut self, held: Buttons) {
        let out = self.local.tick(TickInput::new().hold(0, held));
        let input = out
            .messages
            .into_iter()
            .fold(TickInput::new(), |i, o| i.receive(0, o.message));
        self.peer.tick(input);
    }
}

#[test]
fn own_piece_orientation_of_fever_shapes() {
    // Carbuncle (5) deals a doublet, a triplet, a big piece, a doublet, a
    // quadruplet, a transposed triplet. A triplet starts turned right: its
    // second puyo right of the axis, its third above. A quadruplet and a
    // big piece fill the square above and right of the axis. A peer lays
    // out a quadruplet's colours by the rotation in the Seat's `m`, so it
    // ends with the same board.
    let setup = |seat: SeatSetup| MatchSetup {
        rule_set: RuleSetKind::Fever,
        options: fever_options(),
        seed: 3,
        seats: vec![SeatSetup {
            character: 5,
            ..seat
        }],
    };
    let mut m = Mirrored {
        local: Match::new(setup(SeatSetup::local())),
        peer: Match::new(setup(SeatSetup::remote(0))),
    };
    let mut seen = Vec::new();
    for _ in 0..6 {
        while phase(&m.local, 0) != Phase::Move {
            m.tick(Buttons::NONE);
        }
        let piece = m.local.view().seat(0).piece().unwrap();
        let [(x1, y1, c1), (x2, y2, c2)] = piece.cells;
        let more: Vec<_> = piece.more.iter().flatten().copied().collect();
        match piece.shape {
            PieceShape::Triplet => {
                assert_eq!(((x1, y1), (x2, y2)), ((2, 11), (3, 11)));
                assert_eq!(more, [(2, 12, c1)]);
            }
            PieceShape::TripletR => {
                assert_eq!(c1, c2);
                assert_eq!((more[0].0, more[0].1), (2, 12));
            }
            PieceShape::Quadruplet => {
                // Rotation 1: colours 2, 1, 2, 1.
                assert_eq!(((x1, y1), (x2, y2)), ((2, 11), (3, 11)));
                assert_eq!((more[0].2, more[1].2), (c1, c2));
                assert_ne!(c1, c2);
                // A turns it: rotation 2 is colours 1, 1, 2, 2.
                m.tick(Buttons::A);
                let turned = m.local.view().seat(0).piece().unwrap();
                assert_eq!(turned.rotation, 2);
                assert_eq!(turned.cells[0].2, turned.cells[1].2);
                assert_eq!(turned.more[0].unwrap().2, turned.more[1].unwrap().2);
                assert_eq!(turned.cells[0].2, c2);
            }
            PieceShape::Big => {
                assert_eq!(more.len(), 2);
                assert!(more.iter().all(|c| c.2 == c1) && c2 == c1);
                // A steps its colour on.
                m.tick(Buttons::A);
                let changed = m.local.view().seat(0).piece().unwrap().cells[0].2;
                assert_ne!(changed, c1);
            }
            PieceShape::Doublet => assert!(more.is_empty()),
        }
        seen.push(piece.shape);
        while phase(&m.local, 0) == Phase::Move {
            m.tick(Buttons::DOWN);
        }
    }
    use PieceShape::*;
    assert_eq!(seen, [Doublet, Triplet, Big, Doublet, Quadruplet, TripletR]);
    for _ in 0..200 {
        m.tick(Buttons::NONE);
    }
    assert_eq!(board(&m.peer, 0), board(&m.local, 0));
}

#[test]
fn x87_mt_draw() {
    // With seed 649762698 the Mersenne Twister's first output is
    // 2863311530, two thirds of 2^32 - 1 exactly. The first colour is drawn
    // among 3: `int(3 * genrand_real1())` is 2 (Blue) in `f64`, but Build
    // 31's x87 code lands just below 2 and deals 1 (Green).
    let m = new_match(
        RuleSetKind::Fever,
        649_762_698,
        fever_options(),
        vec![remote(1, 2)],
    );
    assert_eq!(m.view().seat(0).next_pairs()[0].0, Color::Green);
}

#[test]
fn endless_fever_vs() {
    // Seat 0 picked 5 colours with the 12-garbage handicap, which joins the
    // 270 every Seat starts with (`chooseColor` adds to the tray).
    let mut m = new_match(
        RuleSetKind::EndlessFeverVs,
        1,
        fever_options(),
        vec![SeatSetup::local().pick_colors(4), remote(2, 0)],
    );
    for (seat, garbage) in [(0, 282), (1, 270)] {
        let s = m.view().seat(seat);
        assert_eq!(s.garbage().ready, garbage, "Seat {seat}");
        assert_eq!(s.fever().count, 7, "Seat {seat}");
        assert_eq!(s.fever().seconds, 99 * 60, "Seat {seat}");
    }
    // The fever starts straight after the get-ready, before any piece.
    let log = run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
    assert!(events(&log).contains(&Event::FeverStarted { seat: 0 }));
    assert!(m.view().seat(0).fever().active);
    assert!(!board(&m, 0).is_empty(), "a fever chain on the field");
    // Its 99 seconds never run down, and the normal tray keeps its garbage.
    run_until(&mut m, 2000, |m| m.view().tick() >= 2000);
    let s = m.view().seat(0);
    assert!(s.fever().active);
    assert_eq!(s.fever().seconds, 99 * 60);
    assert_eq!(s.garbage().ready, 282);
}

#[test]
fn fever_death() {
    // `Rules::fever_death` (the base RuleSet's default, which only Fever
    // clears): a Seat whose fever field covers the spawn cell as its fever
    // ends loses there and then, in Fever 15th. In Fever it goes back to its
    // normal field, and the lose check after its garbage looks at that.
    let ends = |kind| {
        let mut m = one_seat(
            kind,
            RoomOptions {
                initial_fever_count: 7,
                ..fever_options()
            },
            2,
        );
        // The first fever chain falls; then on to the first piece.
        receive(&mut m, 0, GameMessage::NoGarbage);
        run_until(&mut m, 400, |m| phase(m, 0) == Phase::CheckEndFeverOnline);
        receive(&mut m, 0, GameMessage::FeverContinue);
        run_until(&mut m, 10, |m| phase(m, 0) == Phase::WaitGarbage);
        receive(&mut m, 0, GameMessage::NoGarbage);
        run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
        // Purple and yellow pairs up column 2 (the spawn column), clear of
        // the fever chain's colours, until the last covers the spawn cell
        // and the peer says the fever is over.
        for (k, colors) in [(4, 4), (3, 3), (4, 4), (3, 3)].into_iter().enumerate() {
            turn(&mut m, remote_place(colors, (2, 12), (2, 13)));
            assert_eq!(phase(&m, 0), Phase::CheckEndFeverOnline);
            if k == 3 {
                break;
            }
            receive(&mut m, 0, GameMessage::FeverContinue);
            run_until(&mut m, 10, |m| phase(m, 0) == Phase::WaitGarbage);
            receive(&mut m, 0, GameMessage::NoGarbage);
            run_until(&mut m, 400, |m| phase(m, 0) == Phase::Move);
        }
        assert!(m.view().seat(0).cell(2, 11).is_some(), "{kind:?}");
        receive(&mut m, 0, GameMessage::FeverEnd);
        run_until(&mut m, 200, |m| {
            matches!(phase(m, 0), Phase::WaitLose | Phase::WaitGarbage)
        });
        phase(&m, 0)
    };
    assert_eq!(ends(RuleSetKind::Fever15), Phase::WaitLose);
    assert_eq!(ends(RuleSetKind::Fever), Phase::WaitGarbage);
}
