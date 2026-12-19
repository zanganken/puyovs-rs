//! The game logic: a [`Match`] advanced one Tick at a time.
//!
//! The interface is three calls: [`Match::new`], [`Match::tick`] and
//! [`Match::view`]. Each Legacy Rule kept on purpose is named on the item
//! that implements it and listed in `docs/legacy-rules.md`.

mod field;
mod piece;
mod rng;
mod rules;
mod seat;
#[rustfmt::skip]
pub mod tables;

use std::ops::BitOr;
use std::time::Duration;

pub use rules::{RoomOptions, RuleSetKind};

use rules::Rules;
use seat::{Ctx, LoseWin, Seat};

/// Legacy Rule `tick-16ms`: one Tick is the integer `1000 / 60` = 16 ms, so
/// the game runs at 62.5 Ticks per second, as the Legacy Client does
/// (ADR 0004).
pub const TICK: Duration = Duration::from_millis(16);

/// Board columns.
pub const BOARD_WIDTH: usize = 6;
/// Board rows: 0-11 visible, 12 is the 13th row (never links), 13-14 hidden.
pub const BOARD_HEIGHT: usize = 15;

/// A puyo colour, numbered as on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    Red = 0,
    Green = 1,
    Blue = 2,
    Yellow = 3,
    Purple = 4,
}

/// What occupies a board cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PuyoKind {
    Color(Color),
    Nuisance,
}

/// A piece's shape, as in Legacy's drop patterns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceShape {
    Doublet,
    Triplet,
    /// A triplet with its colours transposed (`TRIPLET_R`).
    TripletR,
    Quadruplet,
    Big,
}

/// A Seat's Phase, named after Legacy's `Phase` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    PickColors,
    Idle,
    GetReady,
    Prepare,
    Move,
    CreatePuyo,
    DropPuyo,
    FallPuyo,
    SearchChain,
    DestroyPuyo,
    Garbage,
    CheckAllClear,
    DropGarbage,
    FallGarbage,
    CheckLoser,
    WaitConfirmGarbage,
    LoseDrop,
}

/// The Buttons a Local Seat's player holds during one Tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Buttons(u8);

impl Buttons {
    pub const NONE: Self = Self(0);
    pub const UP: Self = Self(1);
    pub const DOWN: Self = Self(1 << 1);
    pub const LEFT: Self = Self(1 << 2);
    pub const RIGHT: Self = Self(1 << 3);
    pub const A: Self = Self(1 << 4);
    pub const B: Self = Self(1 << 5);
    pub const START: Self = Self(1 << 6);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Buttons {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Who plays a Seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Driver {
    /// Played on this machine, from Buttons in [`TickInput`].
    Local,
}

/// One Seat of a [`MatchSetup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatSetup {
    /// The Character Slot, 0-23.
    pub character: u8,
    /// Colours in play, 3-5.
    pub colors: u8,
    /// The server-assigned peer id.
    pub peer_id: u32,
    pub driver: Driver,
}

impl SeatSetup {
    /// A Local Seat with Legacy's defaults: Arle, 4 colours.
    pub fn local() -> Self {
        Self {
            character: 2,
            colors: 4,
            peer_id: 0,
            driver: Driver::Local,
        }
    }
}

/// Everything that decides a Match before its first Tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchSetup {
    pub rule_set: RuleSetKind,
    pub options: RoomOptions,
    /// The agreed seed. There is no other source of randomness.
    pub seed: u32,
    pub seats: Vec<SeatSetup>,
}

/// One Tick's input: the Buttons held on each Local Seat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickInput {
    held: Vec<Buttons>,
}

impl TickInput {
    /// No Buttons held anywhere.
    pub fn new() -> Self {
        Self::default()
    }

    /// Hold `buttons` on Seat `seat` this Tick.
    pub fn hold(mut self, seat: usize, buttons: Buttons) -> Self {
        if self.held.len() <= seat {
            self.held.resize(seat + 1, Buttons::NONE);
        }
        self.held[seat] = buttons;
        self
    }

    fn held(&self, seat: usize) -> Buttons {
        self.held.get(seat).copied().unwrap_or_default()
    }
}

/// The payload of a `p` message: a Local Seat's piece committed to its
/// field. Field names follow the wire order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub color1: i32,
    pub color2: i32,
    pub color_big: i32,
    /// Legacy Rule `own-piece-legal-p`: the axis first, then the second
    /// puyo, then two more cells that a doublet leaves at (-10, -10).
    pub positions: [(i32, i32); 4],
    pub score_val: i32,
    pub drop_bonus: i32,
    pub margin_timer: i32,
    pub divider: i32,
    pub bonus_eq: i32,
}

/// A message a Local Seat sends its peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeatMessage {
    /// `p|...`
    Place(Placement),
    /// `n`: the turn ended with no garbage dropped.
    NoGarbage,
    /// `l`: the Seat lost.
    Lose,
}

/// A group of puyos popped together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoppedGroup {
    pub color: Color,
    /// `(x, y)` cells.
    pub cells: Vec<(i32, i32)>,
}

/// Something the presentation layer shows or plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Groups popped as link `chain` of a chain.
    Popped {
        seat: usize,
        chain: u32,
        groups: Vec<PoppedGroup>,
    },
    /// A link's attack left the Seat.
    AttackSent {
        seat: usize,
        chain: u32,
        amount: i32,
    },
    /// The field was cleared.
    AllClear { seat: usize },
    /// The Seat topped out.
    Lost { seat: usize },
}

/// What one Tick produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutput {
    /// Messages for peers, by sending Seat.
    pub messages: Vec<(usize, SeatMessage)>,
    pub events: Vec<Event>,
}

/// One game between Seats, from the ready signal until a winner is decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    rules: Rules,
    tick: u32,
    seats: Vec<Seat>,
}

impl Match {
    pub fn new(setup: MatchSetup) -> Self {
        let rules = Rules::resolve(setup.rule_set, &setup.options);
        let seats = setup
            .seats
            .iter()
            .map(|s| Seat::new(&rules, setup.seed, s.colors.clamp(3, 5)))
            .collect();
        Self {
            rules,
            tick: 0,
            seats,
        }
    }

    /// Advance the Match by one Tick.
    pub fn tick(&mut self, input: TickInput) -> TickOutput {
        let mut out = TickOutput::default();
        for (i, seat) in self.seats.iter_mut().enumerate() {
            seat.controls.sample(input.held(i));
        }
        let seats = self.seats.len();
        for i in 0..seats {
            let active = self
                .seats
                .iter()
                .filter(|s| s.lose_win == LoseWin::Playing)
                .count();
            let ctx = Ctx {
                rules: &self.rules,
                seat: i,
                seats,
                active,
            };
            self.seats[i].play(&ctx, &mut out);
        }
        self.tick += 1;
        out
    }

    /// Read-only state for rendering and AI.
    pub fn view(&self) -> MatchView<'_> {
        MatchView { m: self }
    }
}

/// A read-only look at a [`Match`].
#[derive(Debug, Clone, Copy)]
pub struct MatchView<'a> {
    m: &'a Match,
}

impl<'a> MatchView<'a> {
    /// Ticks played so far.
    pub fn tick(&self) -> u32 {
        self.m.tick
    }

    /// Match time so far: Ticks times [`TICK`].
    pub fn elapsed(&self) -> Duration {
        TICK * self.m.tick
    }

    pub fn seat_count(&self) -> usize {
        self.m.seats.len()
    }

    pub fn seat(&self, seat: usize) -> SeatView<'a> {
        SeatView {
            s: &self.m.seats[seat],
        }
    }
}

/// A read-only look at one Seat.
#[derive(Debug, Clone, Copy)]
pub struct SeatView<'a> {
    s: &'a Seat,
}

/// A puyo on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PuyoView {
    pub kind: PuyoKind,
    /// How far above its cell it is drawn while falling, in quarter-pixels
    /// of a 28-pixel row (112 per row). 0 once landed.
    pub rise: i32,
}

/// The piece a Local Seat is steering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceView {
    pub shape: PieceShape,
    /// 0 up, 1 right, 2 down, 3 left: where the second puyo sits.
    pub rotation: u32,
    /// `(x, y, colour)`, the axis first.
    pub cells: [(i32, i32, Color); 2],
    /// Progress towards the next row down, 0-100.
    pub fall_counter: i32,
}

impl SeatView<'_> {
    pub fn phase(&self) -> Phase {
        self.s.phase
    }

    /// The puyo at `(x, y)`, row 0 at the bottom.
    pub fn cell(&self, x: i32, y: i32) -> Option<PuyoView> {
        self.s.field.get(x, y).map(|p| PuyoView {
            kind: p.kind,
            rise: p.rise(y),
        })
    }

    /// The piece being steered, during the MOVE Phase.
    pub fn piece(&self) -> Option<PieceView> {
        if self.s.phase != Phase::Move {
            return None;
        }
        let p = &self.s.piece;
        let [((x1, y1), c1), ((x2, y2), c2)] = p.cells();
        Some(PieceView {
            shape: p.shape,
            rotation: p.rotation,
            cells: [(x1, y1, c1), (x2, y2, c2)],
            fall_counter: p.fall_counter,
        })
    }

    /// The coming pieces' colours, the next one first.
    pub fn next_pairs(&self) -> Vec<(Color, Color)> {
        self.s
            .next
            .iter()
            .collect::<Vec<_>>()
            .chunks(2)
            .map(|c| (*c[0], *c[1]))
            .collect()
    }

    /// The score shown.
    pub fn score(&self) -> i32 {
        self.s.score
    }

    /// Pieces locked so far.
    pub fn turns(&self) -> u32 {
        self.s.turns
    }

    /// The current or last chain's length.
    pub fn chain(&self) -> u32 {
        self.s.chain
    }

    pub fn lost(&self) -> bool {
        self.s.lose_win != LoseWin::Playing
    }
}
