//! The offline modes (no parity promise): Endless, and giving up a solo game.

mod common;

use common::*;
use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, PieceShape, RoomOptions, RuleSetKind, SeatSetup, TickInput,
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
