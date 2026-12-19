//! A whole single-Seat Tsu Match, played from a script.

mod common;

use common::*;
use puyovs_core::game::{Color, Event, PoppedGroup};
use puyovs_core::message::GameMessage;

#[test]
fn scripted_tsu_game_plays_to_a_loss_with_legacy_scoring() {
    let mut m = tsu(6);
    let mut log = Vec::new();
    // Seed 6, then (Y,Y) (B,Y) (Y,Y) (Y,Y) (Y,G) (B,B) (R,R): stacked in
    // the spawn column without popping, the 14th piece tops out.
    let script =
        TWO_CHAIN
            .into_iter()
            .chain([(2, 0), (2, 0), (2, 0), (0, 0), (2, 2), (2, 0), (2, 0)]);
    for (column, rotation) in script {
        assert!(!m.view().seat(0).lost());
        log.extend(place_with(&mut m, column, rotation, Drop::Off));
    }

    let seat = m.view().seat(0);
    assert!(seat.lost());
    assert_eq!(seat.turns(), 14);
    // Link 1: 4 reds, 40 points x bonus 1 (raised from 0). Link 2: 4
    // greens, 40 x chain bonus 8 = 320. No soft drop.
    assert_eq!(seat.score(), 40 + 320);

    let popped: Vec<(u32, Vec<PoppedGroup>)> = events(&log)
        .into_iter()
        .filter_map(|e| match e {
            Event::Popped { chain, groups, .. } => Some((chain, groups)),
            _ => None,
        })
        .collect();
    let summary: Vec<(u32, Color, usize)> = popped
        .iter()
        .flat_map(|(chain, groups)| groups.iter().map(move |g| (*chain, g.color, g.cells.len())))
        .collect();
    assert_eq!(summary, [(1, Color::Red, 4), (2, Color::Green, 4)]);
    // (40 + 320) / target point 70: 5 garbage, sent with link 2.
    assert_eq!(attack(&log), [5]);

    let events = events(&log);
    assert_eq!(events.last(), Some(&Event::Lost { seat: 0 }));
    let messages = messages(&log);
    assert_eq!(messages.last(), Some(&GameMessage::Lose));
    let placed = messages
        .iter()
        .filter(|m| matches!(m, GameMessage::Place(_)))
        .count();
    assert_eq!(placed, 14);
}
