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

/// A Local Seat 0 against a Remote Seat 1 (peer id 7).
pub fn two_seat(seed: u32, options: RoomOptions) -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options,
        seed,
        seats: vec![SeatSetup::local(), SeatSetup::remote(7)],
    })
}

/// A Remote Seat's `p` for a pair at two cells, scoring nothing.
pub fn remote_place(colors: (i32, i32), a: (i32, i32), b: (i32, i32)) -> GameMessage {
    GameMessage::Place(puyovs_core::message::Place {
        color1: colors.0,
        color2: colors.1,
        color_big: colors.0,
        positions: [a, b, (-10, -10), (-10, -10)],
        score_val: 0,
        drop_bonus: 0,
        margin_timer: 0,
        divider: 2,
        bonus_eq: 0,
    })
}

/// Seat 1 receives `messages`, all in one Tick.
pub fn send_remote(m: &mut Match, messages: impl IntoIterator<Item = GameMessage>) -> TickOutput {
    let input = messages
        .into_iter()
        .fold(TickInput::new(), |i, msg| i.receive(1, msg));
    m.tick(input)
}

/// Ticks with nothing held until `done` or `limit` Ticks have passed.
pub fn run_until(m: &mut Match, limit: u32, done: impl Fn(&Match) -> bool) -> Vec<TickOutput> {
    let mut log = Vec::new();
    for _ in 0..limit {
        if done(m) {
            break;
        }
        log.push(m.tick(TickInput::new()));
    }
    log
}

/// Nuisance puyos on a Seat's field.
pub fn nuisance(m: &Match, seat: usize) -> usize {
    let s = m.view().seat(seat);
    (0..6)
        .flat_map(|x| (0..15).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            s.cell(x, y)
                .is_some_and(|p| p.kind == puyovs_core::game::PuyoKind::Nuisance)
        })
        .count()
}

/// The `g` amounts a Seat sent.
pub fn garbage_sent(log: &[TickOutput], seat: usize) -> Vec<i32> {
    log.iter()
        .flat_map(|o| &o.messages)
        .filter(|o| o.seat == seat)
        .filter_map(|o| match o.message {
            GameMessage::Garbage { amount } => Some(amount),
            _ => None,
        })
        .collect()
}

/// What headless Puyolib's two Seats sent in one Match, and the
/// `spectate|` text Puyolib wrote for each Seat at a few Ticks
/// (`tests/fixtures/spectate/tsu-seed5.txt`).
pub struct LegacySpectateExample {
    /// `(tick, seat, text)` sent by each Seat.
    pub sent: Vec<(u32, usize, String)>,
    /// `(tick, seat, spectate text)` after that Tick.
    pub snapshots: Vec<(u32, usize, String)>,
}

pub fn legacy_spectate_example() -> LegacySpectateExample {
    spectate_fixture("tsu-seed5")
}

/// Whether a Legacy snapshot was taken at the end of a turn, from
/// DROPGARBAGE to PREPARE: a Remote Seat, which confirms no drops, leaves
/// those Phases a Tick before the player's own client does, so a Remote
/// Seat's snapshot there differs by its Phase.
pub fn at_turn_end(snapshot: &str) -> bool {
    [
        "spectate|1|",
        "spectate|41|",
        "spectate|43|",
        "spectate|46|",
    ]
    .iter()
    .any(|p| snapshot.starts_with(p))
}

/// A fixture in `tests/fixtures/spectate/`, by name.
pub fn spectate_fixture(name: &str) -> LegacySpectateExample {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/spectate")
        .join(format!("{name}.txt"));
    let text = std::fs::read_to_string(path).expect("fixture");
    let mut example = LegacySpectateExample {
        sent: Vec::new(),
        snapshots: Vec::new(),
    };
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let mut parts = line.splitn(3, ' ');
        let tick = parts.next().unwrap().parse().unwrap();
        let seat = parts.next().unwrap().parse().unwrap();
        let message = parts.next().unwrap().to_owned();
        if message.starts_with("spectate|") {
            example.snapshots.push((tick, seat, message));
        } else {
            example.sent.push((tick, seat, message));
        }
    }
    example
}

/// The example's Match, as its peers see it: both Seats Remote.
pub fn seed5_match() -> Match {
    seed5_match_with_seed(5)
}

/// The example's Seats, set up with `seed`.
pub fn seed5_match_with_seed(seed: u32) -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed,
        seats: vec![SeatSetup::remote(1), SeatSetup::remote(2)],
    })
}
