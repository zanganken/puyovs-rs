//! Room options that decide each Seat's colours, through `Match`.

mod common;

use common::*;
use puyovs_core::game::{
    ColourCount, Match, MatchSetup, RoomOptions, RuleSetKind, SeatSetup, TickOutput,
};
use puyovs_core::message::GameMessage;

fn one_seat(colour_count: ColourCount, pick: i32) -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions {
            colour_count,
            ..RoomOptions::default()
        },
        seed: 6,
        seats: vec![SeatSetup::local().pick_colours(pick)],
    })
}

/// The first garbage message the Seat sends, and the colours of the first
/// 12 pieces it is dealt.
fn first_turn(mut m: Match) -> (GameMessage, Vec<(u8, u8)>) {
    let mut log: Vec<TickOutput> = Vec::new();
    to_move(&mut m, &mut log);
    let first = messages(&log)
        .into_iter()
        .find(|g| matches!(g, GameMessage::Garbage { .. } | GameMessage::NoGarbage))
        .expect("g or n");
    let mut dealt = Vec::new();
    for column in [0, 1, 3, 4, 5].into_iter().cycle().take(12) {
        let (a, b) = m.view().seat(0).next_pairs()[0];
        dealt.push((a as u8, b as u8));
        place(&mut m, column, 1);
    }
    (first, dealt)
}

fn distinct_colours(dealt: &[(u8, u8)]) -> usize {
    let mut seen: Vec<u8> = dealt.iter().flat_map(|&(a, b)| [a, b]).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// Legacy Rule `colour-pick-handicap`.
#[test]
fn colour_pick_handicap() {
    let (first, _) = first_turn(one_seat(ColourCount::PlayersChoose, 4));
    assert_eq!(first, GameMessage::Garbage { amount: 12 });
    let (first, _) = first_turn(one_seat(ColourCount::PlayersChoose, 3));
    assert_eq!(first, GameMessage::NoGarbage);
}

#[test]
fn a_fixed_colour_count_overrides_each_seats_pick_and_handicap() {
    // Picking 5 colours with a handicap, in a Room fixed at 3 colours,
    // plays as picking 3 colours without one.
    let fixed = first_turn(one_seat(ColourCount::Fixed(3), 4));
    let three = first_turn(one_seat(ColourCount::PlayersChoose, 0));
    assert_eq!(fixed, three);
    assert_eq!(fixed.0, GameMessage::NoGarbage);
    assert_eq!(distinct_colours(&fixed.1), 3);
    // Out of 3-5, the Room lets players choose, as Legacy does.
    let five = first_turn(one_seat(ColourCount::PlayersChoose, 3));
    assert_eq!(first_turn(one_seat(ColourCount::Fixed(6), 3)), five);
    assert_eq!(distinct_colours(&five.1), 5);
}
