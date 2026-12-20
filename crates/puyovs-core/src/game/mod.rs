//! The game logic: a [`Match`] advanced one Tick at a time.
//!
//! The interface is three calls: [`Match::new`], [`Match::tick`] and
//! [`Match::view`]. Each Legacy Rule kept on purpose is named on the item
//! that implements it and listed in `docs/legacy-rules.md`.

mod fever;
mod field;
mod piece;
mod rng;
mod rules;
mod seat;
mod snapshot;
#[rustfmt::skip]
mod tables;
#[cfg(test)]
mod tables_spot_checks;

use std::ops::BitOr;
use std::time::Duration;

pub use rules::{ColorCount, RoomOptions, RuleSetKind};
pub use snapshot::{PreGame, SnapshotError, pregame_snapshot};

use crate::message::{GameMessage, MessageError};
pub(crate) use rules::Rules;
use seat::{LoseWin, Seat};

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

impl Color {
    /// The colour's letter in boards and reports: `RGBYP`.
    pub fn letter(self) -> char {
        match self {
            Self::Red => 'R',
            Self::Green => 'G',
            Self::Blue => 'B',
            Self::Yellow => 'Y',
            Self::Purple => 'P',
        }
    }
}

/// What occupies a board cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PuyoKind {
    Color(Color),
    Nuisance,
}

impl PuyoKind {
    /// The cell's letter in boards and reports: `RGBYP`, `o` nuisance.
    pub fn letter(self) -> char {
        match self {
            Self::Color(c) => c.letter(),
            Self::Nuisance => 'o',
        }
    }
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

/// A Character Slot's drop pattern (`DropPattern.cpp`): the shapes of its
/// pieces, turn by turn, repeating every 16 turns, in the Rule Sets that
/// use one. Character select shows it. Slots past 23 read as 23.
pub fn drop_pattern(character: u8) -> [PieceShape; 16] {
    tables::DROP_PATTERNS[usize::from(character).min(tables::DROP_PATTERNS.len() - 1)]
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
    /// A Remote Seat waits for its `g` or `n`.
    WaitGarbage,
    WaitConfirmGarbage,
    /// Fever Rule Sets: whether a full gauge starts a fever, or an all
    /// clear drops a fever chain.
    CheckFever,
    /// The field turning over into fever.
    PrepareFever,
    /// A fever chain falling.
    DropFever,
    /// Whether the fever goes on after a turn in fever.
    CheckEndFever,
    /// The field turning back out of fever.
    EndFever,
    /// A Remote Seat in fever waits for its `fe` or `fc`.
    CheckEndFeverOnline,
    LoseDrop,
    /// The Seat won.
    WinIdle,
    /// A Remote Seat topped out and waits for its `l`.
    WaitLose,
}

impl Phase {
    /// Legacy's number for the Phase (`RuleSet.h`), as `spectate|` and
    /// the golden traces write it.
    pub fn legacy_number(self) -> i32 {
        match self {
            Phase::PickColors => -2,
            Phase::Idle => -1,
            Phase::GetReady => 0,
            Phase::Prepare => 1,
            Phase::Move => 10,
            Phase::CreatePuyo => 20,
            Phase::DropPuyo => 21,
            Phase::FallPuyo => 22,
            Phase::SearchChain => 30,
            Phase::DestroyPuyo => 32,
            Phase::Garbage => 33,
            Phase::CheckAllClear => 40,
            Phase::DropGarbage => 41,
            Phase::FallGarbage => 42,
            Phase::CheckLoser => 43,
            Phase::WaitGarbage => 45,
            Phase::WaitConfirmGarbage => 46,
            Phase::CheckFever => 50,
            Phase::PrepareFever => 51,
            Phase::DropFever => 52,
            Phase::CheckEndFever => 53,
            Phase::EndFever => 54,
            Phase::CheckEndFeverOnline => 55,
            Phase::LoseDrop => 60,
            Phase::WinIdle => 61,
            Phase::WaitLose => 62,
        }
    }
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

    /// These Buttons with `other` released.
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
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
    /// Played on another client and re-simulated here from the
    /// [`GameMessage`]s that client sends, given to [`TickInput::receive`].
    Remote,
    /// Played back from a recording made on this Seat's own client: the
    /// recorded Buttons steer the piece, but it is placed only by the
    /// recorded `p` given to [`TickInput::receive`]. Everything else is
    /// simulated as for a Local Seat.
    Replayed,
}

/// One Seat of a [`MatchSetup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatSetup {
    /// The Character Slot, 0-23.
    pub character: u8,
    /// Colours in play, 3-5.
    pub colors: u8,
    /// Garbage due on the Seat's first turn: the handicap of Legacy's
    /// colour pick (see [`SeatSetup::pick_colors`]), 0 without one.
    pub handicap: i32,
    /// The server-assigned peer id.
    pub peer_id: u32,
    pub driver: Driver,
    /// Someone sits here. An inactive slot of the Room keeps its place in
    /// the Seat order but never plays (Legacy `m_active`).
    pub active: bool,
    /// Pieces this Seat locked in the previous Match of the Series, 0 for
    /// the first.
    ///
    /// Legacy Rule `stale-opening-turns`: Legacy deals a Match's opening
    /// pieces before it resets the Seat's turn count, so in the Fever Rule
    /// Sets the quadruplet check of the opening pairs (see
    /// `fever-piece-rng`) looks at the drop pattern three pieces after the
    /// previous Match's last turn (`Player::initNextList`).
    pub previous_turns: u32,
}

impl SeatSetup {
    /// A Local Seat with Legacy's defaults: Arle, 4 colours.
    pub fn local() -> Self {
        Self {
            character: 2,
            colors: 4,
            handicap: 0,
            peer_id: 0,
            driver: Driver::Local,
            active: true,
            previous_turns: 0,
        }
    }

    /// This Seat with the colour pick `index` made, as Legacy's colour menu
    /// and `c|<index>` read it (`Player::chooseColor`).
    ///
    /// Legacy Rule `colour-pick-handicap`: 0 is 3 colours, 1 is 3 colours
    /// and 12 garbage, 2 is 4 colours, 3 is 5 colours and 4 is 5 colours
    /// and 12 garbage, which drops on the Seat's first turn. Any other
    /// index changes nothing. Only Rooms where
    /// [players choose](ColorCount::PlayersChoose) use it.
    pub fn pick_colors(self, index: i32) -> Self {
        let (colors, handicap) = match index {
            0 => (3, 0),
            1 => (3, 12),
            2 => (4, 0),
            3 => (5, 0),
            4 => (5, 12),
            _ => return self,
        };
        Self {
            colors,
            handicap,
            ..self
        }
    }

    /// An inactive slot: nobody sits here.
    pub fn empty() -> Self {
        Self {
            peer_id: 0,
            driver: Driver::Remote,
            active: false,
            ..Self::local()
        }
    }

    /// A Remote Seat for the peer `peer_id`, with Legacy's defaults.
    pub fn remote(peer_id: u32) -> Self {
        Self {
            peer_id,
            driver: Driver::Remote,
            ..Self::local()
        }
    }

    /// A Replayed Seat recorded by the peer `peer_id`, with Legacy's
    /// defaults.
    pub fn replayed(peer_id: u32) -> Self {
        Self {
            peer_id,
            driver: Driver::Replayed,
            ..Self::local()
        }
    }
}

/// Everything that decides a Match before its first Tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchSetup {
    pub rule_set: RuleSetKind,
    pub options: RoomOptions,
    /// The agreed seed (see [`agreed_seed`]). There is no other source of
    /// randomness.
    pub seed: u32,
    pub seats: Vec<SeatSetup>,
}

/// One Seat's say in the seed: whether it is active, its peer id and the
/// seed it proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedProposal {
    pub active: bool,
    pub peer_id: u32,
    pub seed: u32,
}

/// Legacy Rule `lowest-id-seed`: the Match seed is the proposal of the
/// active Seat with the lowest peer id, except that the scan starts from
/// Seat 0 whether or not it is active, so an inactive Seat 0 with the
/// lowest id still supplies the seed (`Game::resetPlayers`). `None` when
/// there are no Seats.
pub fn agreed_seed(seats: &[SeedProposal]) -> Option<u32> {
    let first = seats.first()?;
    let mut lowest = first.peer_id;
    let mut chosen = first;
    for s in seats {
        if s.active && s.peer_id < lowest {
            lowest = s.peer_id;
            chosen = s;
        }
    }
    Some(chosen.seed)
}

/// A message received for a Remote Seat, as given to [`TickInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Incoming {
    Message(GameMessage),
    Text(String),
}

/// One Tick's input: the Buttons held on each Local Seat, and what arrived
/// for each Remote Seat since the last Tick, in arrival order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickInput {
    held: Vec<Buttons>,
    received: Vec<(usize, Incoming)>,
    left: Vec<usize>,
    gave_up: Vec<usize>,
}

impl TickInput {
    /// No Buttons held anywhere, nothing received.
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

    /// `message` arrived from the peer playing Remote Seat `seat`, or was
    /// recorded for Replayed Seat `seat`.
    pub fn receive(mut self, seat: usize, message: GameMessage) -> Self {
        self.received.push((seat, Incoming::Message(message)));
        self
    }

    /// The game-channel text `text` arrived from the peer playing Remote
    /// Seat `seat` (or was recorded for Replayed Seat `seat`). Text that does not parse is still queued and read the
    /// way Legacy reads it, with a [`Diagnostic`].
    pub fn receive_text(mut self, seat: usize, text: &str) -> Self {
        self.received.push((seat, Incoming::Text(text.to_owned())));
        self
    }

    /// The peer playing Seat `seat` left the Room.
    pub fn leave(mut self, seat: usize) -> Self {
        self.left.push(seat);
        self
    }

    /// The player of Local Seat `seat` gives up: after this Tick's play the
    /// Seat loses, as if it had topped out. Offline only: the client gives
    /// up a solo game when Start is held, as Legacy does.
    pub fn give_up(mut self, seat: usize) -> Self {
        self.gave_up.push(seat);
        self
    }
}

/// Who an outbound message goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    /// Everyone in the Room.
    Room,
    /// Only the peer playing this Seat.
    Peer(usize),
}

/// A game message this client sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    /// The Seat it is about: the Local Seat that sends `p`, `g`, `n`, `l` or
    /// `fo`, or the Remote Seat that `d` or `o` answers.
    pub seat: usize,
    pub to: Recipient,
    pub message: GameMessage,
}

/// A group of puyos popped together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoppedGroup {
    pub color: Color,
    /// `(x, y)` cells.
    pub cells: Vec<(i32, i32)>,
}

/// Something the presentation layer shows or plays, or a [`Diagnostic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Groups popped as link `chain` of a chain.
    Popped {
        seat: usize,
        chain: u32,
        /// The link's points: 10 per puyo popped.
        point: i32,
        /// The link's bonus: chain, colour and group bonuses (1 at least on
        /// the first link). The score grows by `point * bonus`.
        bonus: i32,
        groups: Vec<PoppedGroup>,
    },
    /// A link's attack left the Seat.
    AttackSent {
        seat: usize,
        chain: u32,
        amount: i32,
    },
    /// A link offsets the Seat's garbage, and may counter-attack with what
    /// is left once it lands: its GARBAGE Phase began with garbage on the
    /// Seat's trays or on its way from other Seats (`startGarbage`'s
    /// `DEF > 0`, where Legacy makes the light to the Seat's own tray,
    /// `Player.cpp:1476-1511`).
    Defended { seat: usize, chain: u32 },
    /// The Seat's offset left it more than its garbage, which now flies to
    /// every other Seat (`endGarbage`'s `COUNTER_ATTACK`, where Legacy makes
    /// a light from the Seat's tray to each other Seat's,
    /// `Player.cpp:1687-1711`).
    CounterAttack { seat: usize, amount: i32 },
    /// Garbage fell on the Seat's field.
    GarbageDropped { seat: usize, amount: i32 },
    /// The field was cleared.
    AllClear { seat: usize },
    /// The Seat's fever began: its field turns over to the fever field.
    FeverStarted { seat: usize },
    /// The Seat's fever ended: its normal field is back.
    FeverEnded { seat: usize },
    /// The Seat lost.
    Lost { seat: usize },
    /// Something a peer sent was wrong. Logged, never acted on beyond
    /// Legacy's own handling.
    Diagnostic(Diagnostic),
}

/// A message from a peer that this client could not take at face value.
/// The Match still does what Legacy does with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The Seat the message was for.
    pub seat: usize,
    /// Which message, counting from 0 every message received for the Seat
    /// (see [`SeatView::received_messages`]); `None` when it is about no
    /// single message.
    pub message: Option<u32>,
    pub problem: Problem,
}

/// How far a `g`/`n` [`Problem::Desync`] is from being explained by the
/// round trip to the peer being off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundTripMargin {
    /// Ticks the measured round trip would have to be off for the received
    /// message to be right.
    pub ticks: u32,
    /// For a round trip a spectator measured (each peer's `d` against the
    /// other Seat's drops): how far the Seat's recent round trips spread,
    /// in Ticks, from the shortest to the longest. `None` for a round trip
    /// measured from this client's own drops.
    pub spectator_spread: Option<u32>,
}

/// What was wrong, in a [`Diagnostic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The message disagrees with this client's simulation of the Seat:
    /// `computed` is what this client would have sent in its place. The
    /// received message is applied.
    Desync {
        received: GameMessage,
        computed: GameMessage,
        /// For a `g` or `n` that some change of the measured round trip
        /// to the peer would make right: how far off it would have to be.
        /// Whether garbage was forgiven, and how much of it the peer had
        /// seen come due, hang on when it came due on the peer's client,
        /// which this client only knows to within a round trip. `None` for
        /// anything else.
        round_trip_margin: Option<RoundTripMargin>,
    },
    /// The text is not a valid message. It is queued and read the way
    /// Legacy reads it.
    Malformed { text: String, error: MessageError },
    /// The message breaks the rules (`reason` says how). Legacy's handling
    /// applies, for example puyos placed off the board are dropped.
    Illegal {
        message: GameMessage,
        reason: &'static str,
    },
    /// The Seat waited for `l` and threw this message away unread.
    Discarded,
    /// Not something a Remote Seat in a Match takes (no such Seat, not a
    /// Remote Seat, the peer has left, or not an in-Match message). Ignored.
    Ignored,
}

/// What one Tick produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutput {
    /// Messages for peers, in the order Legacy sends them.
    pub messages: Vec<Outbound>,
    pub events: Vec<Event>,
}

impl TickOutput {
    fn send(&mut self, seat: usize, message: GameMessage) {
        self.messages.push(Outbound {
            seat,
            to: Recipient::Room,
            message,
        });
    }

    fn diagnose(&mut self, seat: usize, message: Option<u32>, problem: Problem) {
        self.events.push(Event::Diagnostic(Diagnostic {
            seat,
            message,
            problem,
        }));
    }
}

/// One game between Seats, from the ready signal until a winner is decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    rules: Rules,
    /// What the Match was set up with; the seed is the one `spectate|`
    /// sends, and a rebuilt Seat takes the one its snapshot carries.
    setup: MatchSetup,
    tick: u32,
    seats: Vec<Seat>,
    /// Legacy `Game::m_stopChaining`, the three-turn confirm stall.
    stop_chaining: bool,
}

impl Match {
    pub fn new(setup: MatchSetup) -> Self {
        let rules = Rules::resolve(setup.rule_set, &setup.options);
        let seats = setup
            .seats
            .iter()
            .map(|s| Seat::new(&rules, setup.seed, s))
            .collect();
        Self {
            rules,
            setup,
            tick: 0,
            seats,
            stop_chaining: false,
        }
    }

    /// Advance the Match by one Tick: what arrived is taken in first, then
    /// every Seat plays in Seat order.
    pub fn tick(&mut self, input: TickInput) -> TickOutput {
        let mut out = TickOutput::default();
        let TickInput {
            held,
            received,
            left,
            gave_up,
        } = input;
        for (seat, incoming) in received {
            seat::receive(&mut self.seats, seat, incoming, &mut out);
        }
        for seat in left {
            seat::leave(&mut self.seats, seat, &mut out);
        }
        for (i, seat) in self.seats.iter_mut().enumerate() {
            seat.controls
                .sample(held.get(i).copied().unwrap_or_default());
        }
        for i in 0..self.seats.len() {
            seat::SeatTick {
                seats: &mut self.seats,
                i,
                rules: &self.rules,
                stop_chaining: &mut self.stop_chaining,
                tick: self.tick,
                out: &mut out,
            }
            .play();
        }
        for seat in gave_up {
            seat::give_up(&mut self.seats, seat, &mut out);
        }
        seat::age(&mut self.seats);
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

    /// The Rule Set the Match is played under.
    pub fn rule_set(&self) -> RuleSetKind {
        self.m.setup.rule_set
    }

    pub fn seat(&self, seat: usize) -> SeatView<'a> {
        SeatView {
            s: &self.m.seats[seat],
            rules: &self.m.rules,
        }
    }
}

/// A read-only look at one Seat.
#[derive(Debug, Clone, Copy)]
pub struct SeatView<'a> {
    s: &'a Seat,
    rules: &'a Rules,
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
    /// 0 up, 1 right, 2 down, 3 left: where the second puyo sits. A
    /// quadruplet's rotation says where its colours go.
    pub rotation: u32,
    /// `(x, y, colour)`, the axis first.
    pub cells: [(i32, i32, Color); 2],
    /// The third and fourth puyos of a triplet, quadruplet or big piece.
    pub more: [Option<(i32, i32, Color)>; 2],
    /// Progress towards the next row down, 0-100.
    pub fall_counter: i32,
    /// Colour 1 (the axis's) and colour 2 as dealt, before the shape lays
    /// them out; a big piece's colour is in `cells`.
    pub colors: (Color, Color),
    /// The rotation animation: -8 after a clockwise turn, 8 after a
    /// counter-clockwise one, one step back to 0 each Tick
    /// (`m_rotateCounter`).
    pub rotate_counter: i32,
    /// The double-tap flip: its timer (`m_flipCounter`), and whether a flip
    /// is turning the piece (`m_flip`).
    pub flip_counter: i32,
    pub flip: bool,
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
        Some(self.piece_view())
    }

    /// The piece as shown on the field (`MovePuyo::m_visible`): from the
    /// first Tick it is steered until it is placed, so a Seat whose MOVE
    /// Phase ends otherwise (a win) keeps showing it where it stopped.
    pub fn shown_piece(&self) -> Option<PieceView> {
        self.s.piece_shown().then(|| self.piece_view())
    }

    fn piece_view(&self) -> PieceView {
        let p = &self.s.piece;
        let cells = p.cells();
        PieceView {
            shape: if p.transpose {
                PieceShape::TripletR
            } else {
                p.shape
            },
            rotation: p.rotation,
            cells: [cells[0], cells[1]],
            more: [cells.get(2).copied(), cells.get(3).copied()],
            fall_counter: p.fall_counter,
            colors: (p.color1, p.color2),
            rotate_counter: p.rotate_counter,
            flip_counter: p.flip_counter,
            flip: p.flip,
        }
    }

    /// The whole board as text: every row from the bottom up, six cells
    /// each ([`PuyoKind::letter`], `.` empty), trailing empty cells
    /// trimmed. The golden traces write boards the same way.
    pub fn board_string(&self) -> String {
        let mut out = String::with_capacity(BOARD_WIDTH * BOARD_HEIGHT);
        for y in 0..BOARD_HEIGHT as i32 {
            for x in 0..BOARD_WIDTH as i32 {
                out.push(self.cell(x, y).map_or('.', |p| p.kind.letter()));
            }
        }
        out.truncate(out.trim_end_matches('.').len());
        out
    }

    /// The coming pieces' colours as letters ([`Color::letter`]), the next
    /// one first.
    pub fn next_string(&self) -> String {
        self.next_pairs()
            .into_iter()
            .flat_map(|(a, b)| [a.letter(), b.letter()])
            .collect()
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

    /// Topped out (or left), whether or not every peer has confirmed it.
    pub fn lost(&self) -> bool {
        matches!(self.s.lose_win, LoseWin::LoseWait | LoseWin::Lost)
    }

    pub fn won(&self) -> bool {
        self.s.lose_win == LoseWin::Win
    }

    /// Garbage on its way to the Seat, on its normal tray.
    pub fn garbage(&self) -> GarbageQueue {
        let t = &self.s.trays[0];
        GarbageQueue {
            incoming: t.cq,
            ready: t.gq,
        }
    }

    /// Garbage on its way to the Seat on its fever tray, which fills while
    /// it is in fever and joins the normal one when the fever ends.
    pub fn fever_garbage(&self) -> GarbageQueue {
        let t = &self.s.trays[1];
        GarbageQueue {
            incoming: t.cq,
            ready: t.gq,
        }
    }

    /// The Seat's fever: always out of fever, with an empty gauge, in Tsu.
    pub fn fever(&self) -> FeverView {
        FeverView {
            active: self.s.fever_mode,
            count: self.s.gauge.count,
            shown: self.s.gauge.shown(),
            seconds: self.s.gauge.seconds,
            chain_length: self.s.fever_chain,
            transition: self.s.transition_timer,
            chains_dropped: self.s.fever_draws,
        }
    }

    /// The shape of the piece dealt at turn `turn` (counting pieces from
    /// 0): the Character's drop pattern, or a doublet where the Rule Set
    /// has none.
    pub fn shape_of_turn(&self, turn: u32) -> PieceShape {
        self.s.shape_at(self.rules, turn)
    }

    /// Ticks the Seat has spent losing, its field falling away
    /// (`m_loseWinTimer` in LOSEDROP); 0 until it loses.
    pub fn lose_timer(&self) -> i32 {
        self.s.lose_win_timer
    }

    /// Messages received for this Seat so far, `d` and `o` included. The
    /// index in a [`Diagnostic`] counts the same way.
    pub fn received_messages(&self) -> u32 {
        self.s.inbox.received
    }

    /// Messages queued for this Remote Seat and not yet used.
    pub fn queued_messages(&self) -> usize {
        self.s.inbox.queue.len()
    }

    /// Rebuilt from a `spectate|` snapshot (see [`Match::rebuild_seat`]),
    /// and not yet sure to show what its peer's client shows. A Seat
    /// catching up raises no Desync.
    pub fn catching_up(&self) -> bool {
        self.s.catching_up()
    }
}

/// A Seat's fever, in the Fever Rule Sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeverView {
    /// In fever: the fever field is in play.
    pub active: bool,
    /// The gauge, 0-7, as offsets have filled it. The fever starts 45
    /// Ticks after it reaches 7.
    pub count: i32,
    /// The gauge as shown: `count`, 45 Ticks late.
    pub shown: i32,
    /// Fever time left, in Ticks.
    pub seconds: i32,
    /// Links of the next fever chain, 3-15.
    pub chain_length: i32,
    /// The field's turn into or out of fever (`m_transitionTimer`): in
    /// PREPAREFEVER it counts 0-150 (the field turns over at 101), in
    /// ENDFEVER 0-100 (back at 51).
    pub transition: i32,
    /// Fever chains dropped so far.
    pub chains_dropped: u32,
}

/// A Seat's garbage tray (Legacy's `cq` and `gq`). `ready` can go below 0
/// when the Seat has offset more than it was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GarbageQueue {
    /// Sent by a chain still going on.
    pub incoming: i32,
    /// Due to drop on the Seat's next turn.
    pub ready: i32,
}
