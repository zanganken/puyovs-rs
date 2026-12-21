//! The offline modes (no parity promise): Endless, the offline Fever
//! modes, and giving up a solo game.

mod common;

use common::*;
use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, Phase, PieceShape, RoomOptions, RuleSetKind, SeatSetup,
    TickInput,
};
use puyovs_core::message::GameMessage;

fn solo(rule_set: RuleSetKind, character: u8) -> Match {
    Match::new(MatchSetup {
        rule_set,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup {
            character,
            ..SeatSetup::local()
        }],
    })
}

/// The shapes of the first `n` pieces, dropped one after another.
fn shapes(m: &mut Match, n: usize) -> Vec<PieceShape> {
    let mut out = Vec::new();
    for i in 0..n {
        let mut log = Vec::new();
        to_move(m, &mut log);
        out.push(m.view().seat(0).piece().expect("steering").shape);
        place(m, (i % 6) as i32, 0);
    }
    out
}

#[test]
fn endless_deals_the_characters_drop_pattern() {
    use PieceShape::*;
    // Character Slot 0's pattern starts D T D R (`DropPattern.cpp`).
    let mut endless = solo(RuleSetKind::Endless, 0);
    assert_eq!(
        shapes(&mut endless, 4),
        [Doublet, Triplet, Doublet, TripletR]
    );
    let mut tsu = solo(RuleSetKind::Tsu, 0);
    assert_eq!(shapes(&mut tsu, 4), [Doublet; 4]);
}

#[test]
fn a_seat_that_gives_up_loses_once() {
    let mut m = solo(RuleSetKind::Endless, 2);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    let out = m.tick(TickInput::new().hold(0, Buttons::START).give_up(0));
    assert!(out.events.contains(&Event::Lost { seat: 0 }));
    assert!(m.view().seat(0).lost());
    for _ in 0..10 {
        let out = m.tick(TickInput::new().give_up(0));
        assert!(!out.events.iter().any(|e| matches!(e, Event::Lost { .. })));
    }
}

#[test]
fn an_offline_loss_is_final_at_once_and_the_last_seat_wins() {
    // Offline every Seat is Local (the player's and the CPUs'): nobody is
    // left to confirm a loss with `o`, so it counts at once, as in Legacy's
    // offline rule sets (`RuleSet::onLose`).
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup::local(), SeatSetup::local(), SeatSetup::local()],
    });
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    m.tick(TickInput::new().give_up(1));
    for _ in 0..5 {
        m.tick(TickInput::new());
    }
    assert!(m.view().seat(1).lost());
    assert!(!m.view().seat(0).won(), "two Seats are still playing");
    m.tick(TickInput::new().give_up(2));
    for _ in 0..5 {
        m.tick(TickInput::new());
    }
    assert!(m.view().seat(0).won());
}

#[test]
fn popped_groups_carry_the_links_point_and_bonus() {
    // Seed 6's 2-chain in Tsu: 4 reds score 40 x 1 (no bonus counts as 1
    // on the first link), then 4 greens 40 x 8 (Tsu's 2-chain bonus).
    let mut m = common::tsu(6);
    let mut log = Vec::new();
    for (column, rotation) in TWO_CHAIN {
        log.extend(place(&mut m, column, rotation));
    }
    let links: Vec<(u32, i32, i32)> = events(&log)
        .into_iter()
        .filter_map(|e| match e {
            Event::Popped {
                chain,
                point,
                bonus,
                ..
            } => Some((chain, point, bonus)),
            _ => None,
        })
        .collect();
    assert_eq!(links, [(1, 40, 1), (2, 40, 8)]);
}

/// Ticks until the Seat has lost, steering each piece into an outer column
/// and letting it fall on its own.
fn play_slowly_until_lost(m: &mut Match, limit: u32) {
    let columns = [0, 5, 1, 4];
    let mut i = 0;
    while !m.view().seat(0).lost() && m.view().tick() < limit {
        if m.view().seat(0).phase() == Phase::Move {
            place_with(m, columns[i % columns.len()], 0, Drop::Off);
            i += 1;
        } else {
            m.tick(TickInput::new());
        }
    }
}

#[test]
fn endless_fever_is_a_minute_of_fever_that_loses_when_it_runs_out() {
    // `EndlessFeverRuleSet`: a full gauge and 60 seconds, so the fever
    // starts after the get-ready; its time runs down, and when it is up
    // the Seat loses.
    let mut m = solo(RuleSetKind::EndlessFever, 0);
    assert_eq!(m.view().seat(0).fever().seconds, 60 * 60);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    assert!(events(&log).contains(&Event::FeverStarted { seat: 0 }));
    let started = m.view().seat(0).fever().seconds;
    for _ in 0..30 {
        m.tick(TickInput::new());
    }
    assert_eq!(m.view().seat(0).fever().seconds, started - 30);
    play_slowly_until_lost(&mut m, 20_000);
    let s = m.view().seat(0);
    assert!(s.lost());
    assert_eq!(s.fever().seconds, 0, "lost to the clock, not a top-out");
}

#[test]
fn non_stop_fever_starts_in_a_fever_that_never_ends() {
    // Offline `EndlessFeverVsRuleSet`: 99 seconds that never run down, and
    // 270 garbage waiting on the normal tray.
    let mut m = solo(RuleSetKind::NonStopFever, 0);
    assert_eq!(m.view().seat(0).garbage().ready, 270);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    assert!(events(&log).contains(&Event::FeverStarted { seat: 0 }));
    for _ in 0..500 {
        m.tick(TickInput::new());
    }
    let s = m.view().seat(0);
    assert!(s.fever().active);
    assert_eq!(s.fever().seconds, 99 * 60);
}

#[test]
fn offline_fever_starts_out_of_fever_with_the_characters_pieces() {
    // Offline `FeverRuleSet`: 15 seconds banked, an empty gauge, and each
    // Character's drop pattern.
    let mut m = solo(RuleSetKind::OfflineFever, 0);
    let s = m.view().seat(0);
    assert_eq!((s.fever().active, s.fever().count), (false, 0));
    assert_eq!(s.fever().seconds, 15 * 60);
    use PieceShape::*;
    assert_eq!(shapes(&mut m, 4), [Doublet, Triplet, Doublet, TripletR]);
}

/// Places the next piece at `column` and `rotation`, holding Down to the
/// floor or not, and returns the Ticks from its lock (the last Tick the
/// Seat steers) to the next deal (the first Tick it steers again).
fn lock_to_deal(m: &mut Match, column: i32, rotation: u32, soft_drop: bool) -> u32 {
    let mut log = Vec::new();
    to_move(m, &mut log);
    for _ in 0..rotation {
        m.tick(hold(Buttons::A));
        m.tick(TickInput::new());
    }
    while axis(m).0 != column {
        let dir = if axis(m).0 < column {
            Buttons::RIGHT
        } else {
            Buttons::LEFT
        };
        m.tick(hold(dir));
        m.tick(TickInput::new());
    }
    let down = if soft_drop {
        Buttons::DOWN
    } else {
        Buttons::NONE
    };
    while phase(m) == Phase::Move {
        m.tick(hold(down));
    }
    let lock = m.view().tick();
    to_move(m, &mut log);
    m.view().tick() - lock
}

fn tsu_seat(rule_set: RuleSetKind) -> Match {
    Match::new(MatchSetup {
        rule_set,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup::local()],
    })
}

/// Legacy's offline Tsu (`TsuRuleSet`, `RuleSet.cpp:391`) checks for a loss
/// on the Tick its garbage has fallen, where online Tsu
/// (`TsuOnlineRuleSet`, `RuleSet.cpp:1106-1114`) first waits a Tick for
/// its peers' confirmations, so offline the next piece comes a Tick
/// sooner. Headless Puyolib, playing a pair that lands whole: 26 Ticks
/// from the lock to the next deal offline, 27 online.
#[test]
fn offline_tsu_deals_the_next_piece_a_tick_sooner_than_online_tsu() {
    for soft_drop in [true, false] {
        let mut offline = tsu_seat(RuleSetKind::OfflineTsu);
        let mut online = tsu_seat(RuleSetKind::Tsu);
        assert_eq!(lock_to_deal(&mut offline, 2, 0, soft_drop), 26);
        assert_eq!(lock_to_deal(&mut online, 2, 0, soft_drop), 27);
    }
    // After a chain too: the same turn, a Tick sooner.
    let mut offline = tsu_seat(RuleSetKind::OfflineTsu);
    let mut online = tsu_seat(RuleSetKind::Tsu);
    let (&last, setup) = TWO_CHAIN.split_last().unwrap();
    for &(column, rotation) in setup {
        place(&mut offline, column, rotation);
        place(&mut online, column, rotation);
    }
    let chain_online = lock_to_deal(&mut online, last.0, last.1, true);
    let chain_offline = lock_to_deal(&mut offline, last.0, last.1, true);
    assert!(chain_online > 60, "the 2-chain plays: {chain_online}");
    assert_eq!(chain_offline, chain_online - 1);
}

/// A vertical pair dropped into `column` from the top: `colors.0` lands
/// first.
fn drop_pair(colors: (i32, i32), column: i32) -> GameMessage {
    remote_place(colors, (column, 12), (column, 13))
}

/// The end of a turn with an offset that leaves garbage. Local Seat 0
/// against Remote Seat 1, target point 10, nothing soft dropped: Seat 0
/// builds [`TWO_CHAIN`] while Seat 1 builds two columns of three reds.
/// Seat 0 plays its last piece with nothing due, so it is forgiven the
/// turn's drop; on the next Tick Seat 1 plays the pair that pops its 8
/// reds as one group (40 garbage). Seat 0's first link sends 4, which that
/// group offsets, countering with 36; Seat 0's second link offsets 32 of
/// them, leaving 4. Returns
/// what Seat 0 sent from its last lock to its next piece, the nuisance on
/// its field and the garbage still due then.
fn offset_with_garbage_left(rule_set: RuleSetKind) -> (Vec<GameMessage>, usize, i32) {
    let mut m = Match::new(MatchSetup {
        rule_set,
        options: RoomOptions {
            target_point: 10,
            ..RoomOptions::default()
        },
        seed: 6,
        seats: vec![SeatSetup::local(), SeatSetup::remote(7)],
    });
    let remote = |m: &mut Match, message: GameMessage| m.tick(TickInput::new().receive(1, message));
    let seat_1 = |m: &Match| m.view().seat(1).phase();
    run_until(&mut m, 400, |m| seat_1(m) == Phase::WaitGarbage);
    remote(&mut m, GameMessage::NoGarbage);
    let setup_1 = [
        drop_pair((0, 0), 0),
        drop_pair((0, 2), 0),
        drop_pair((0, 0), 3),
        drop_pair((0, 2), 3),
    ];
    let (&last, setup_0) = TWO_CHAIN.split_last().unwrap();
    for (i, &(column, rotation)) in setup_0.iter().enumerate() {
        if let Some(p) = setup_1.get(i) {
            remote(&mut m, p.clone());
        }
        let log = place_with(&mut m, column, rotation, Drop::Off);
        // The peer confirms each `g`/`n`, so that online Seat 0 never stalls.
        let drops = messages(&log)
            .into_iter()
            .filter(|g| matches!(g, GameMessage::NoGarbage | GameMessage::Garbage { .. }))
            .count();
        let mut input = TickInput::new();
        for _ in 0..drops {
            input = input.receive(1, GameMessage::Ack);
        }
        if i < setup_1.len() {
            input = input.receive(1, GameMessage::NoGarbage);
        }
        m.tick(input);
    }
    run_until(&mut m, 100, |m| seat_1(m) == Phase::Move);
    assert_eq!(seat_1(&m), Phase::Move);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    while axis(&m).0 != last.0 {
        log.push(m.tick(hold(Buttons::LEFT)));
        log.push(m.tick(TickInput::new()));
    }
    while phase(&m) == Phase::Move {
        log.push(m.tick(TickInput::new()));
    }
    log.clear();
    log.push(remote(&mut m, remote_place((0, 0), (1, 12), (2, 12))));
    to_move(&mut m, &mut log);
    let drops = messages(&log)
        .into_iter()
        .filter(|g| !matches!(g, GameMessage::Move(_)))
        .collect();
    (drops, nuisance(&m, 0), m.view().seat(0).garbage().ready)
}

/// Legacy's offline `TsuRuleSet` has no `onOffset` of its own, so it keeps
/// the base `RuleSet`'s, which does nothing (`RuleSet.cpp:171`): an offset
/// (`Player.cpp:1653`) leaves the turn's forgiveness alone, and what the
/// offset leaves waits for the next turn. Online, `TsuOnlineRuleSet`'s
/// takes the forgiveness back (`RuleSet.cpp:1200-1203`), so it falls now.
#[test]
fn offline_tsu_keeps_the_turns_forgiveness_on_an_offset() {
    use GameMessage::{FeverOffset, Garbage, NoGarbage};
    assert_eq!(
        offset_with_garbage_left(RuleSetKind::OfflineTsu),
        (vec![FeverOffset, NoGarbage], 0, 4)
    );
    assert_eq!(
        offset_with_garbage_left(RuleSetKind::Tsu),
        (vec![FeverOffset, Garbage { amount: 4 }], 4, 0)
    );
}

/// Legacy draws the steered pair while `MovePuyo::m_visible`: set on every
/// Tick of the MOVE Phase (`MovePuyo.cpp:1101-1103`), cleared only when the
/// pair is placed (`Field.cpp:676`) or the Seat is reset
/// (`Player.cpp:219`). It moves only in MOVE (`MovePuyo.cpp:395, 431,
/// 489`), so a Seat that wins while steering keeps its pair shown, frozen.
#[test]
fn a_seat_that_wins_while_steering_keeps_its_pair_shown_where_it_was() {
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::OfflineTsu,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup::local(), SeatSetup::local()],
    });
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    assert_eq!(m.view().seat(0).shown_piece(), m.view().seat(0).piece());
    m.tick(hold(Buttons::RIGHT));
    for _ in 0..10 {
        m.tick(TickInput::new());
    }
    let mut steered = m.view().seat(0).piece().expect("steering");
    m.tick(TickInput::new().give_up(1));
    while let Some(piece) = m.view().seat(0).piece() {
        steered = piece;
        m.tick(TickInput::new());
    }
    assert!(m.view().seat(0).won());
    let shown = m.view().seat(0).shown_piece().expect("still shown");
    assert_eq!((shown.cells, shown.colors), (steered.cells, steered.colors));
    for _ in 0..60 {
        m.tick(TickInput::new());
        assert_eq!(m.view().seat(0).shown_piece(), Some(shown));
    }
}

/// Placed, the pair is no longer shown: the field has it.
#[test]
fn a_placed_pair_is_no_longer_shown() {
    let mut m = tsu_seat(RuleSetKind::OfflineTsu);
    let mut log = Vec::new();
    to_move(&mut m, &mut log);
    while phase(&m) == Phase::Move {
        assert!(m.view().seat(0).shown_piece().is_some());
        m.tick(hold(Buttons::DOWN));
    }
    while phase(&m) != Phase::Move {
        assert_eq!(m.view().seat(0).shown_piece(), None, "{:?}", phase(&m));
        m.tick(TickInput::new());
    }
}

/// What Seat 0 sent at the end of its first two turns of [`drop_turns`],
/// and the Ticks that decide what Legacy drops on them.
struct DropTurns {
    /// The Tick Seat 1's only link starts its GARBAGE Phase, attacking.
    attack: u32,
    /// The Tick Seat 0's first pair lands on its field (CREATEPUYO).
    placed: u32,
    drops: [GameMessage; 2],
}

/// Offline Tsu, Local Seat 0 against Seat 1, which places the pair that pops
/// four reds (4 garbage at target point 10) `delay` Ticks after Seat 0's
/// first piece is dealt. Seat 0 never touches its pairs, so they lock at the
/// same Ticks every time.
fn drop_turns(delay: u32) -> DropTurns {
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::OfflineTsu,
        options: RoomOptions {
            target_point: 10,
            ..RoomOptions::default()
        },
        seed: 6,
        seats: vec![SeatSetup::local(), SeatSetup::remote(7)],
    });
    let seat_1 = |m: &Match| m.view().seat(1).phase();
    let remote = |m: &mut Match, message: GameMessage| {
        m.tick(TickInput::new().receive(1, message));
    };
    run_until(&mut m, 400, |m| seat_1(m) == Phase::WaitGarbage);
    remote(&mut m, GameMessage::NoGarbage);
    remote(&mut m, drop_pair((0, 0), 0));
    run_until(&mut m, 200, |m| seat_1(m) == Phase::WaitGarbage);
    remote(&mut m, GameMessage::NoGarbage);
    run_until(&mut m, 400, |m| phase(m) == Phase::Move);
    let (mut attack, mut placed) = (None, None);
    let mut drops = Vec::new();
    for t in 0..2000 {
        let input = if t == delay {
            TickInput::new().receive(1, drop_pair((0, 0), 0))
        } else {
            TickInput::new()
        };
        let out = m.tick(input);
        let now = m.view().tick();
        if out.events.iter().any(|e| {
            matches!(
                e,
                Event::AttackSent {
                    seat: 1,
                    amount: 4,
                    ..
                }
            )
        }) {
            assert_eq!(attack.replace(now), None, "Seat 1 attacks once");
        }
        for o in out.messages.into_iter().filter(|o| o.seat == 0) {
            match o.message {
                GameMessage::Place(_) => {
                    placed.get_or_insert(now);
                }
                GameMessage::Garbage { .. } | GameMessage::NoGarbage => drops.push(o.message),
                _ => {}
            }
        }
        if drops.len() == 2 {
            break;
        }
    }
    DropTurns {
        attack: attack.expect("Seat 1 attacked"),
        placed: placed.expect("Seat 0 placed its pair"),
        drops: drops.try_into().expect("two turns"),
    }
}

/// When garbage falls offline (`TsuRuleSet`), by Legacy's rules alone:
///
/// - the attack lands, and comes due with its chain's last link, on the
///   21st Tick of the link's GARBAGE Phase (`Player::garbagePhase` steps
///   `m_garbageTimer` by 48 until it passes 1000), so 20 Ticks after its
///   first;
/// - a pair placed with nothing due forgives its turn
///   (`Field.cpp:800-805`), and Seat 0 plays before Seat 1 within a Tick,
///   so garbage due on the very Tick of the placement is too late.
///
/// So it falls on the first turn if it came due before the pair was placed,
/// and on the second, not a later one, if not.
#[test]
fn offline_tsu_garbage_falls_on_the_first_turn_placed_after_it_came_due() {
    use GameMessage::{Garbage, NoGarbage};
    let (mut same_turn, mut next_turn) = (0, 0);
    // A coarse sweep of the whole fall, and every Tick around the
    // one where the outcome turns.
    let boundary = {
        let t = drop_turns(0);
        t.placed - (t.attack + 20)
    };
    for delay in (0..boundary + 40)
        .step_by(20)
        .chain(boundary - 3..boundary + 4)
    {
        let t = drop_turns(delay);
        let expected = if t.attack + 20 < t.placed {
            same_turn += 1;
            [Garbage { amount: 4 }, NoGarbage]
        } else {
            next_turn += 1;
            [NoGarbage, Garbage { amount: 4 }]
        };
        assert_eq!(
            t.drops, expected,
            "delay {delay}: attack at {}, placed at {}",
            t.attack, t.placed
        );
    }
    assert!(
        same_turn > 3 && next_turn > 3,
        "{same_turn} same, {next_turn} next"
    );
}
