//! Replayed Seats through the `Match` interface: the recording player's own
//! Seat, steered by recorded Buttons and placed by its recorded `p`.

mod common;

use common::*;
use puyovs_core::game::{
    Buttons, Color, Match, MatchSetup, Phase, PuyoKind, RoomOptions, RuleSetKind, SeatSetup,
    TickInput,
};
use puyovs_core::message::GameMessage;

/// One Replayed Seat. Seed 6 deals (G,R) first.
fn replayed() -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed: 6,
        seats: vec![SeatSetup::replayed(0)],
    })
}

fn kind(m: &Match, x: i32, y: i32) -> Option<PuyoKind> {
    m.view().seat(0).cell(x, y).map(|p| p.kind)
}

fn place_at_column_4() -> GameMessage {
    remote_place((1, 0), (4, 0), (4, 1))
}

#[test]
fn a_replayed_seat_is_placed_by_its_recorded_p_not_by_its_buttons() {
    let mut m = replayed();
    to_move(&mut m, &mut Vec::new());
    // Down held: the piece lands in its spawn column and locks, scoring soft
    // drop points, but nothing goes on the field without the recorded `p`.
    let mut ticks = 0;
    while phase(&m) == Phase::Move && ticks < 300 {
        m.tick(hold(Buttons::DOWN));
        ticks += 1;
    }
    run_until(&mut m, 60, |_| false);
    assert!(m.view().seat(0).score() > 0);
    assert_eq!(kind(&m, 2, 0), None);
    assert_eq!(m.view().seat(0).turns(), 1);

    m.tick(TickInput::new().receive(0, place_at_column_4()));
    run_until(&mut m, 60, |_| false);
    assert_eq!(kind(&m, 4, 0), Some(PuyoKind::Color(Color::Green)));
    assert_eq!(kind(&m, 4, 1), Some(PuyoKind::Color(Color::Red)));
    assert_eq!(kind(&m, 2, 0), None);
    // The recorded score wins over the soft drop simulated here.
    assert_eq!(m.view().seat(0).score(), 0);
    assert_eq!(m.view().seat(0).turns(), 1);
}

#[test]
fn a_recorded_p_ends_the_turn_before_the_piece_lands() {
    let mut m = replayed();
    to_move(&mut m, &mut Vec::new());
    m.tick(TickInput::new().receive(0, place_at_column_4()));
    run_until(&mut m, 60, |_| false);
    assert_eq!(kind(&m, 4, 0), Some(PuyoKind::Color(Color::Green)));
    assert_eq!(m.view().seat(0).turns(), 1);
}
