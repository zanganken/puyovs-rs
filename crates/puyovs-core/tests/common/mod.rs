//! Drives a single Local Seat through the public `Match` interface.
#![allow(dead_code)]

use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, Phase, RoomOptions, RuleSetKind, SeatSetup, TickInput,
    TickOutput,
};
use puyovs_core::message::GameMessage;

/// Seed 6 deals (G,R) (R,G) (R,G) (R,B) (B,B) (R,G) (R,G). Placed so, the
/// 4th red in column 0 pops, and the green above it falls into three more:
/// a 2-chain of 4 reds then 4 greens.
pub const TWO_CHAIN: [(i32, u32); 7] = [(1, 3), (0, 1), (0, 1), (5, 0), (5, 0), (3, 0), (0, 0)];

pub fn tsu(seed: u32) -> Match {
    tsu_with(seed, RoomOptions::default())
}

pub fn tsu_with(seed: u32, options: RoomOptions) -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options,
        seed,
        seats: vec![SeatSetup::local()],
    })
}

pub fn hold(buttons: Buttons) -> TickInput {
    TickInput::new().hold(0, buttons)
}

pub fn phase(m: &Match) -> Phase {
    m.view().seat(0).phase()
}

/// Ticks with no Buttons held until the Seat steers a piece or has lost.
pub fn to_move(m: &mut Match, log: &mut Vec<TickOutput>) {
    while phase(m) != Phase::Move && !m.view().seat(0).lost() {
        log.push(m.tick(TickInput::new()));
    }
}

/// The axis puyo's cell, while steering.
pub fn axis(m: &Match) -> (i32, i32) {
    let c = m.view().seat(0).piece().expect("steering").cells[0];
    (c.0, c.1)
}

/// How Down is used while a piece falls.
#[derive(Clone, Copy)]
pub enum Drop {
    /// Held all the way.
    Hold,
    /// Never pressed.
    Off,
    /// Pressed every other Tick: each press scores a point, on the floor
    /// too, until the piece locks.
    Tap,
}

/// Turn the piece to `rotation` (A once for 1, twice for 2, B once for 3),
/// tap it to column `column`, then hold Down until it locks, and wait for
/// the next piece. Returns every Tick's output.
pub fn place(m: &mut Match, column: i32, rotation: u32) -> Vec<TickOutput> {
    place_with(m, column, rotation, Drop::Hold)
}

/// As [`place`], using Down as `drop` says.
pub fn place_with(m: &mut Match, column: i32, rotation: u32, drop: Drop) -> Vec<TickOutput> {
    let mut log = Vec::new();
    to_move(m, &mut log);
    let turns: &[Buttons] = match rotation {
        0 => &[],
        1 => &[Buttons::A],
        2 => &[Buttons::A, Buttons::A],
        _ => &[Buttons::B],
    };
    for &b in turns {
        log.push(m.tick(hold(b)));
        log.push(m.tick(TickInput::new()));
    }
    for _ in 0..12 {
        let (x, _) = axis(m);
        if x == column {
            break;
        }
        let dir = if x < column {
            Buttons::RIGHT
        } else {
            Buttons::LEFT
        };
        log.push(m.tick(hold(dir)));
        log.push(m.tick(TickInput::new()));
    }
    while phase(m) == Phase::Move {
        let down = match drop {
            Drop::Hold => true,
            Drop::Off => false,
            Drop::Tap => m.view().tick().is_multiple_of(2),
        };
        log.push(m.tick(hold(if down { Buttons::DOWN } else { Buttons::NONE })));
    }
    to_move(m, &mut log);
    log
}

pub fn events(log: &[TickOutput]) -> Vec<Event> {
    log.iter().flat_map(|o| o.events.clone()).collect()
}

pub fn messages(log: &[TickOutput]) -> Vec<GameMessage> {
    log.iter()
        .flat_map(|o| o.messages.iter().map(|m| m.message.clone()))
        .collect()
}

/// Total attack sent in `log`.
pub fn attack(log: &[TickOutput]) -> Vec<i32> {
    events(log)
        .into_iter()
        .filter_map(|e| match e {
            Event::AttackSent { amount, .. } => Some(amount),
            _ => None,
        })
        .collect()
}
