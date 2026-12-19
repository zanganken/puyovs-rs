//! Legacy's `spectate|` snapshot of one Seat, in both directions: written
//! exactly as Legacy writes it, and read back into a best-effort Seat.

use std::fmt;

use super::fever::FULL;
use super::field::Field;
use super::seat::{ENDLESS_GARBAGE, LoseWin, Seat, Tray, Unknown};
use super::{
    BOARD_HEIGHT, BOARD_WIDTH, Color, Driver, Match, Phase, PuyoKind, RoomOptions, RuleSetKind,
    Rules, SeatSetup,
};
use crate::message::SpectateState;

/// Bounds for a rebuilt Seat's counters, far past anything a real Match
/// reaches, so that no later arithmetic on them can overflow.
const MAX_CHAIN: i32 = 99;
const MAX_GARBAGE: i32 = 1 << 20;
const MAX_MARGIN_TIMER: i32 = 1 << 30;
const MAX_DEALT: u32 = 10_000;

impl Match {
    /// Legacy Rule `spectate-snapshot-format`: the `spectate|` snapshot of
    /// Seat `seat`, which a player sends a peer that joins the Room
    /// (`Game::sendUpdate`). Its text, through
    /// [`GameMessage::Spectate`](crate::message::GameMessage::Spectate), is
    /// Legacy's byte for byte: 15 fields, the normal garbage queue but no
    /// fever one, although Legacy's reader expects 16 (`Player::getUpdate`
    /// reads the predicted chain as the fever garbage queue, the all clear
    /// flag as the predicted chain, and leaves the all clear unset). A board
    /// is one digit per cell from the bottom row up (0 empty, colour + 1,
    /// 6 nuisance) with trailing empty cells trimmed, except that an empty
    /// board keeps all 90. `None` when there is no such Seat.
    pub fn snapshot(&self, seat: usize) -> Option<SpectateState> {
        let s = self.seats.get(seat)?;
        // The field in play is the fever one from halfway through a fever's
        // start to halfway through its end.
        let (normal, fever) = if s.active_tray == Tray::Fever {
            (&s.idle_field, &s.field)
        } else {
            (&s.field, &s.idle_field)
        };
        Some(SpectateState {
            phase: s.phase.legacy_number(),
            field: field_string(normal),
            fever_mode: i32::from(s.fever_mode),
            fever_field: field_string(fever),
            fever_count: s.gauge.count,
            seed: s.seed() as i32,
            fever_rng_called: s.fever_draws as i32,
            turns: s.turns as i32,
            colors: i32::from(s.colors),
            margin_timer: s.margin_timer,
            chain: s.chain as i32,
            current_fever_chain: s.fever_chain,
            normal_garbage_queue: s.trays[Tray::Normal as usize].gq,
            predicted_chain: s.predicted_chain as i32,
            all_clear: i32::from(s.all_clear),
        })
    }
}

/// Where the player's own Seat stands before the first Match of a Room,
/// for its [`pregame_snapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreGame {
    /// No Match has started: the Room waits for a second player, or for
    /// Rematch, or the players pick their characters. A Spectator just
    /// bound to a Seat is here too. `seed` stands for the next-list seed
    /// Legacy's Game draws for itself when it is created, below 100000
    /// (`Game::initGame`), which nobody has agreed on.
    Waiting { seed: u32 },
    /// A Match's colour pick (`Game::resetPlayers` has run, the first
    /// pick or a later one of the Series): `seed` is the agreed seed,
    /// `highlight` the index the colour menu stands on (see
    /// [`SeatSetup::pick_colors`]), and `picked` whether the pick is made.
    ///
    /// The menu sets the Seat's colours from its 24th frame or when the
    /// highlight first moves, whichever comes first
    /// (`Player::chooseColor`). Before that the Seat keeps the colours it
    /// had: `colors_before_menu` is `Some` of them (4 in the first pick,
    /// the previous Match's in a later one), and `None` once the menu has
    /// set them.
    PickingColors {
        seed: u32,
        highlight: i32,
        picked: bool,
        colors_before_menu: Option<u8>,
    },
}

/// Legacy Rule `spectate-snapshot-format`, before the first Match: the
/// `spectate|` snapshot of the player's own Seat (`Game::sendUpdate`),
/// which Legacy sends a peer that joins the Room even when no Match has
/// been played. It is written as [`Match::snapshot`] writes one.
///
/// The Seat is as Legacy's `Player` constructor leaves it: both boards
/// empty, no fever, 0 turns, no chain, the fever chain length at 5, the
/// gauge at the Room's initial count (full in Endless Fever VS), no
/// garbage due (270 in Endless Fever VS) and 4 colours, whatever the Room
/// says: only the Match's start applies the Room's colours. Its Phase is
/// IDLE (-1). In a colour pick it is PICKCOLORS (-2) with empty boards and
/// reset counters, as `Player::reset` leaves a Seat whichever Match comes
/// before; only its colours depend on that (see
/// [`PreGame::PickingColors`]). They follow the menu, and a pick with a
/// handicap adds its 12 garbage once made.
pub fn pregame_snapshot(
    rule_set: RuleSetKind,
    options: &RoomOptions,
    state: PreGame,
) -> SpectateState {
    let rules = Rules::resolve(rule_set, options);
    let (phase, seed, setup) = match state {
        PreGame::Waiting { seed } => (Phase::Idle, seed, SeatSetup::local()),
        PreGame::PickingColors {
            seed,
            highlight,
            picked,
            colors_before_menu,
        } => {
            let setup = SeatSetup::local().pick_colors(highlight);
            let setup = SeatSetup {
                colors: colors_before_menu.unwrap_or(setup.colors),
                ..setup
            };
            let handicap = if picked { setup.handicap } else { 0 };
            (Phase::PickColors, seed, SeatSetup { handicap, ..setup })
        }
    };
    let empty = field_string(&Field::new());
    let garbage = if rules.endless_fever {
        ENDLESS_GARBAGE
    } else {
        0
    };
    SpectateState {
        phase: phase.legacy_number(),
        field: empty.clone(),
        fever_mode: 0,
        fever_field: empty,
        fever_count: if rules.endless_fever {
            FULL
        } else {
            rules.initial_fever_count
        },
        seed: seed as i32,
        fever_rng_called: 0,
        turns: 0,
        colors: i32::from(setup.colors),
        margin_timer: 0,
        chain: 0,
        current_fever_chain: 5,
        normal_garbage_queue: garbage + setup.handicap,
        predicted_chain: 0,
        all_clear: 0,
    }
}

/// Why a snapshot could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotError {
    /// The Match has no such Seat.
    NoSuchSeat,
    /// Only a Remote Seat is rebuilt; this client plays the others.
    NotRemote,
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchSeat => write!(f, "no such Seat"),
            Self::NotRemote => write!(f, "not a Remote Seat"),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl Match {
    /// Rebuilds Remote Seat `seat` from the `spectate|` snapshot its peer
    /// sent, as a Spectator joining a Legacy-only Match does
    /// (`Player::getUpdate`).
    ///
    /// The fields are read in the order Legacy writes them (not the order
    /// its reader expects). The pieces are dealt again from the snapshot's
    /// seed, one pair per turn as the Seat itself deals them. The board and
    /// fever board, fever mode, gauge and fever chain length, the fever
    /// chains drawn so far, turns, margin timer, chain, normal garbage due
    /// and all clear are the snapshot's; in Endless Fever VS the fever
    /// never ends, as for every Seat there. The seed is the rebuilt Seat's
    /// own, for its pieces: the Match's seed does not change. The Seat
    /// resumes where the snapshot leaves it: steering, mid-chain, waiting
    /// for its garbage message, or in fever, waiting for its `fe` or `fc`.
    ///
    /// A snapshot does not hold everything, so the Seat shows as
    /// [catching up](super::SeatView::catching_up), and raises no Desync,
    /// while what it lacks can still matter:
    ///
    /// - the score and the falling piece, until its next `p`;
    /// - the garbage in flight, and the fever garbage tray, until its next
    ///   `g` or `n`;
    /// - in Fever and Fever 15th, the fever time left, until a fever ends;
    /// - in the Fever Rule Sets, how many draws an all clear outside fever
    ///   took from the piece and fever colour streams: its next `p` shows
    ///   whether the dealt piece is right, and if it is not, the Seat stays
    ///   catching up for good;
    /// - where the garbage columns stand (the Tsu bag's Mersenne Twister,
    ///   the Fever cycle), which nothing ever tells: whole rows land the
    ///   same anyway, but from the first drop that is not whole rows the
    ///   board may differ, and the Seat stays catching up for good.
    ///
    /// Out-of-range values are clamped or ignored; no snapshot makes this
    /// panic.
    pub fn rebuild_seat(
        &mut self,
        seat: usize,
        snapshot: &SpectateState,
    ) -> Result<(), SnapshotError> {
        let setup = self
            .setup
            .seats
            .get(seat)
            .ok_or(SnapshotError::NoSuchSeat)?;
        if setup.driver != Driver::Remote {
            return Err(SnapshotError::NotRemote);
        }
        let seed = snapshot.seed as u32;
        let setup = SeatSetup {
            colors: snapshot.colors.clamp(3, 5) as u8,
            ..setup.clone()
        };
        let mut s = Seat::new(&self.rules, seed, &setup);
        let turns = snapshot.turns.max(0) as u32;
        let resume = Resume::from_legacy(snapshot.phase);
        // The pieces already dealt: one per turn, plus the one in hand.
        let dealt = match resume {
            Resume::Steering => turns + 1,
            Resume::Locked => turns.max(1),
            _ => turns,
        };
        // The Fever Rule Sets' Mersenne Twister does not repeat: deal them
        // all, as far as any real Match goes.
        let deals = if self.rules.legacy_rng {
            dealt.min(MAX_DEALT)
        } else {
            cycle(dealt)
        };
        for k in 0..deals {
            s.turns = k;
            s.prepare(&self.rules);
        }
        let (normal, fever) = (
            field_from_string(&snapshot.field),
            field_from_string(&snapshot.fever_field),
        );
        if !self.rules.fever {
            s.field = normal;
        } else if resume == Resume::FeverEnded {
            s.restore_after_fever(normal, fever);
        } else if snapshot.fever_mode != 0 {
            s.restore_fever(normal, fever);
        } else {
            s.field = normal;
            s.idle_field = fever;
        }
        if self.rules.fever {
            s.gauge.set_count(snapshot.fever_count.clamp(0, FULL));
            s.fever_chain = snapshot.current_fever_chain.clamp(0, MAX_CHAIN);
            s.skip_fever_draws(snapshot.fever_rng_called.clamp(0, MAX_DEALT as i32) as u32);
        }
        s.turns = match resume {
            // The piece locked, but its `p` is still to come and counts it.
            Resume::Locked => turns.saturating_sub(1),
            _ => turns,
        };
        s.phase = match resume {
            Resume::As(phase) => phase,
            Resume::Steering | Resume::Locked => Phase::Move,
            Resume::Chain => Phase::FallPuyo,
            Resume::FeverEnded => Phase::WaitGarbage,
            Resume::Lost => {
                s.lose_win = LoseWin::Lost;
                Phase::LoseDrop
            }
            Resume::Won => {
                s.lose_win = LoseWin::Win;
                Phase::WinIdle
            }
        };
        s.margin_timer = snapshot
            .margin_timer
            .clamp(-MAX_MARGIN_TIMER, MAX_MARGIN_TIMER);
        s.chain = snapshot.chain.clamp(0, MAX_CHAIN) as u32;
        s.predicted_chain = snapshot.predicted_chain.clamp(0, MAX_CHAIN) as u32;
        s.all_clear = snapshot.all_clear != 0;
        s.trays[Tray::Normal as usize].gq = snapshot
            .normal_garbage_queue
            .clamp(-MAX_GARBAGE, MAX_GARBAGE);
        s.aim_at(self.seats.iter().map(|o| o.active_tray).collect());
        s.inbox = std::mem::take(&mut self.seats[seat].inbox);
        s.unknown = Unknown {
            placement: true,
            garbage: true,
            fever_time: self.rules.fever
                && !self.rules.endless_fever
                && resume != Resume::FeverEnded,
            garbage_columns: true,
            board: false,
            pieces: self.rules.fever,
            pieces_off: false,
        };
        self.seats[seat] = s;
        Ok(())
    }
}

/// Where a rebuilt Seat picks up, from the Phase its peer was in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resume {
    /// In that Phase, as it is.
    As(Phase),
    /// Steering a piece: its `p` is the next message.
    Steering,
    /// The piece locked but its `p` is not sent yet: steering, as far as a
    /// Remote Seat can tell.
    Locked,
    /// Mid-chain: the board falls and the chain goes on from it.
    Chain,
    /// A fever ending: back on the normal field, its garbage message still
    /// to come.
    FeverEnded,
    Lost,
    Won,
}

impl Resume {
    fn from_legacy(phase: i32) -> Self {
        match phase {
            -2 => Self::As(Phase::PickColors),
            -1 => Self::As(Phase::Idle),
            0 => Self::As(Phase::GetReady),
            10 => Self::Steering,
            20 => Self::Locked,
            21 | 22 | 30 | 32 | 33 | 40 => Self::Chain,
            // `g` or `n` is still to come.
            41 | 45 => Self::As(Phase::WaitGarbage),
            // Garbage already dropped: it falls, then the next piece.
            42 | 43 | 46 => Self::As(Phase::FallGarbage),
            60 | 62 => Self::Lost,
            61 => Self::Won,
            50 => Self::As(Phase::CheckFever),
            // The fever has started: its next chain falls.
            51 | 52 => Self::As(Phase::DropFever),
            // The turn in fever is over: `fe` or `fc` is still to come.
            53 | 55 => Self::As(Phase::CheckEndFeverOnline),
            54 => Self::FeverEnded,
            // PREPARE, and anything Legacy never sends: wait for the next
            // piece.
            _ => Self::As(Phase::Prepare),
        }
    }
}

/// Dealing a pair draws twice from a 256-entry pool, so the coming pieces
/// repeat every 128 pairs once the first two (always 3 colours) are gone.
fn cycle(dealt: u32) -> u32 {
    if dealt < 2 {
        dealt
    } else {
        2 + (dealt - 2) % 128
    }
}

/// `Field::setFieldFromString`: one digit per cell from the bottom row up;
/// 1-5 a colour, 6 nuisance, anything else empty. Each puyo drops to the
/// lowest free cell below it. Cells past the board are ignored.
fn field_from_string(text: &str) -> Field {
    let mut field = Field::new();
    for (i, c) in text.bytes().take(BOARD_WIDTH * BOARD_HEIGHT).enumerate() {
        let kind = match c {
            b'1' => PuyoKind::Color(Color::Red),
            b'2' => PuyoKind::Color(Color::Green),
            b'3' => PuyoKind::Color(Color::Blue),
            b'4' => PuyoKind::Color(Color::Yellow),
            b'5' => PuyoKind::Color(Color::Purple),
            b'6' => PuyoKind::Nuisance,
            _ => continue,
        };
        let (x, y) = ((i % BOARD_WIDTH) as i32, (i / BOARD_WIDTH) as i32);
        field.add(x, y, kind);
    }
    field.drop_puyos();
    field
}

/// `Field::getFieldString`. Its trim looks for the last non-zero digit and
/// keeps everything when it finds none.
fn field_string(field: &Field) -> String {
    let mut out = String::with_capacity(BOARD_WIDTH * BOARD_HEIGHT);
    for y in 0..BOARD_HEIGHT as i32 {
        for x in 0..BOARD_WIDTH as i32 {
            out.push(match field.get(x, y).map(|p| p.kind) {
                None => '0',
                Some(PuyoKind::Color(c)) => char::from(b'1' + c as u8),
                Some(PuyoKind::Nuisance) => '6',
            });
        }
    }
    let kept = out.trim_end_matches('0').len();
    if kept > 0 {
        out.truncate(kept);
    }
    out
}
