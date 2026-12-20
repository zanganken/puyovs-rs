//! The offline modes (no parity promise): Endless, the offline Fever
//! modes, and giving up a solo game.

mod common;

use common::*;
use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, Phase, PieceShape, RoomOptions, RuleSetKind, SeatSetup,
    TickInput,
};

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
