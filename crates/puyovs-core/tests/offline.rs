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
