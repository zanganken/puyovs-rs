//! One Seat's explicit Phase state machine (`Puyolib/Player.cpp`), and the
//! couplings between Seats within a Tick: garbage sent, offset and dropped,
//! the confirm stall, and losing and winning.
//!
//! The Seat's fields and handlers follow Legacy's `Player` on purpose, so
//! that Conformance stays traceable to Puyolib line by line (the exception
//! recorded in ADR 0003, `docs/adr/0003-clean-simulation-with-explicit-quirks.md`).
//! Handlers that touch other Seats are methods of [`SeatTick`], which holds
//! the whole `&mut [Seat]` and the playing Seat's index, as Legacy's
//! `Player` reaches into `m_currentGame->m_players`.

use std::collections::VecDeque;

use super::fever::{self, ENDLESS_SECONDS, FEVER_SECONDS, FULL, FeverGauge, TIMED_SECONDS};
use super::field::Field;
use super::piece::{Controls, Piece, SPAWN};
use super::rng::{MersenneTwister, NuisanceBag, PieceRng, fever_garbage_column};
use super::rules::{PhaseContext, Rules};
use super::tables::DROP_PATTERNS;
use super::{
    Color, Driver, Event, Incoming, Outbound, Phase, PieceShape, PoppedGroup, Problem, PuyoKind,
    Recipient, RoundTripMargin, SeatSetup, TickOutput,
};
use crate::legacy_float;
use crate::message::{GameMessage, Move, Place};

/// Ticks of the ready-go countdown before the first piece.
const GET_READY_TICKS: i32 = 120;
/// Legacy Rule `garbage-drop-cap`: at most 30 garbage puyos (5 rows) fall
/// in one drop, whatever is queued or announced.
const MAX_DROP: i32 = 30;
/// Garbage on an Endless Fever VS Seat's normal tray at the start.
pub(crate) const ENDLESS_GARBAGE: i32 = 270;
/// A Local Seat stalls while a peer is more than this many drops behind.
const MAX_UNCONFIRMED: i32 = 3;
/// A received `p` margin timer is adopted unless it is more than this far
/// ahead of the Seat's own (`Field::createPuyo`, 20 seconds).
const MARGIN_SLACK: i32 = 20 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoseWin {
    Playing,
    Win,
    /// Lost, waiting for the other Seats to confirm.
    LoseWait,
    Lost,
}

/// Legacy `m_attackState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttackState {
    None,
    Attack,
    Defend,
    CounterDefend,
    CounterAttack,
}

/// Legacy `GarbageCounter`: garbage in flight (`cq`), garbage due (`gq`),
/// and the Seats whose chains still feed `cq`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GarbageCounter {
    pub(crate) cq: i32,
    pub(crate) gq: i32,
    accumulator: Vec<usize>,
}

/// Which of a Seat's two garbage trays: the normal one, or the fever one
/// that fills while it is in fever (`m_normalGarbage`, `m_feverGarbage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tray {
    Normal = 0,
    Fever = 1,
}

/// A message waiting in a Remote Seat's queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Queued {
    Message(GameMessage),
    /// Text that did not parse, read Legacy's way when it reaches the head.
    Garbled(String),
}

/// Legacy Rule `peer-message-queue`: a Remote Seat's messages wait in one
/// FIFO, in arrival order. Each Phase takes only the message it expects from
/// the head, so an unexpected head blocks everything behind it. `d` and `o`
/// skip the queue: they are used the moment they arrive
/// (`Player::addMessage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Inbox {
    pub(crate) queue: VecDeque<(u32, Queued)>,
    /// Every message received, `d` and `o` included.
    pub(crate) received: u32,
}

/// What Legacy makes of the message at the head of the queue: it switches on
/// the first character of the text, and reads numbers with `sscanf("%i")`.
enum Head {
    Move(Option<Move>),
    QuickDrop,
    Place(ScannedPlace),
    Garbage(i32),
    NoGarbage,
    Lose,
    FeverOffset,
    FeverEnd,
    FeverContinue,
    Other,
}

/// The fields of a `p` that could be read: all of them for a valid
/// message, the leading ones for garbled text (`sscanf` stops at the first
/// field it cannot read, and the rest keep the receiver's own values).
struct ScannedPlace {
    values: Vec<i32>,
}

impl Queued {
    fn head(&self) -> Head {
        match self {
            Self::Message(m) => match m {
                GameMessage::Move(m) => Head::Move(Some(m.clone())),
                GameMessage::QuickDrop { .. } => Head::QuickDrop,
                GameMessage::Place(p) => Head::Place(ScannedPlace {
                    values: place_values(p),
                }),
                GameMessage::Garbage { amount } => Head::Garbage(*amount),
                GameMessage::NoGarbage => Head::NoGarbage,
                GameMessage::Lose => Head::Lose,
                GameMessage::FeverOffset => Head::FeverOffset,
                GameMessage::FeverEnd => Head::FeverEnd,
                GameMessage::FeverContinue => Head::FeverContinue,
                _ => Head::Other,
            },
            Self::Garbled(text) => match text.as_bytes().first() {
                Some(b'm') => Head::Move(None),
                Some(b'q') => Head::QuickDrop,
                Some(b'p') => Head::Place(ScannedPlace {
                    values: scan_ints(text, "p", 16),
                }),
                Some(b'g') => Head::Garbage(scan_ints(text, "g", 1).first().copied().unwrap_or(0)),
                Some(b'n') => Head::NoGarbage,
                Some(b'l') => Head::Lose,
                _ => Head::Other,
            },
        }
    }
}

fn place_values(p: &Place) -> Vec<i32> {
    let mut v = vec![p.color1, p.color2, p.color_big];
    for (x, y) in p.positions {
        v.extend([x, y]);
    }
    v.extend([
        p.score_val,
        p.drop_bonus,
        p.margin_timer,
        p.divider,
        p.bonus_eq,
    ]);
    v
}

/// `sscanf(text, "<kind>|%i|%i...")`: the integers read before the first
/// mismatch, at most `max`.
fn scan_ints(text: &str, kind: &str, max: usize) -> Vec<i32> {
    let mut out = Vec::new();
    let Some(mut rest) = text.strip_prefix(kind) else {
        return out;
    };
    while out.len() < max {
        let Some(r) = rest.strip_prefix('|') else {
            break;
        };
        let Some((v, r)) = scan_int(r) else {
            break;
        };
        out.push(v);
        rest = r;
    }
    out
}

/// One `%i`: optional space and sign, then hex after `0x`, octal after a
/// leading `0`, or decimal. Out-of-range values saturate.
fn scan_int(s: &str) -> Option<(i32, &str)> {
    let s = s.trim_start();
    let (neg, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (radix, digits) = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if h.chars().next().is_some_and(|c| c.is_ascii_hexdigit()) {
            (16, h)
        } else {
            (8, s)
        }
    } else if s.starts_with('0') {
        (8, s)
    } else {
        (10, s)
    };
    let len = digits
        .chars()
        .take_while(|c| c.is_digit(radix))
        .map(char::len_utf8)
        .sum::<usize>();
    if len == 0 {
        return None;
    }
    let mut v: i64 = 0;
    for c in digits[..len].chars() {
        v = (v * i64::from(radix) + i64::from(c.to_digit(radix).unwrap_or(0))).min(1 << 40);
    }
    let v = if neg { -v } else { v };
    Some((
        v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        &digits[len..],
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seat {
    driver: Driver,
    /// Legacy `m_active`: the peer is still in the Room.
    active: bool,
    pub(crate) phase: Phase,
    pub(crate) field: Field,
    pub(crate) piece: Piece,
    pub(crate) controls: Controls,
    /// The field not in play: the fever field outside fever, the normal one
    /// in fever (`m_fieldNormal`, `m_fieldFever`).
    pub(crate) idle_field: Field,
    /// Legacy `m_nextList`: colours in pairs, the next piece first.
    pub(crate) next: VecDeque<Color>,
    rng: PieceRng,
    /// The Match seed the piece colours are drawn from.
    seed: u32,
    nuisance: NuisanceBag,
    /// The fever chain type (`m_rngFeverChain`, seeded with seed + peer
    /// id) and colour (`m_rngFeverColor`, seed + peer id + 1) draws.
    fever_rng_chain: MersenneTwister,
    fever_rng_color: MersenneTwister,
    /// Fever chains drawn so far (`m_calledRandomFeverChain`).
    pub(crate) fever_draws: u32,
    /// Garbage puyos dropped so far, for the fixed column cycle
    /// (`m_garbageCycle`).
    garbage_cycle: u32,
    pub(crate) character: u8,
    pub(crate) colors: u8,
    pub(crate) turns: u32,
    ready_go_timer: i32,
    pub(crate) margin_timer: i32,
    target_point: i32,
    /// Legacy `m_scoreVal`, the score shown.
    pub(crate) score: i32,
    /// The score when the current piece appeared, before any `m` moved it.
    score_at_prepare: i32,
    /// Legacy `m_currentScore`, the score not yet turned into attack.
    current_score: i32,
    drop_bonus: i32,
    pub(crate) chain: u32,
    pub(crate) predicted_chain: u32,
    found_chain: bool,
    /// A chain popped since the piece appeared (`m_poppedChain`).
    popped_chain: bool,
    pub(crate) all_clear: bool,
    pub(crate) fever_mode: bool,
    fever_end: bool,
    pub(crate) gauge: FeverGauge,
    /// Links of the next fever chain (`m_currentFeverChainAmount`).
    pub(crate) fever_chain: i32,
    /// The fever start and end animations (`m_transitionTimer`).
    pub(crate) transition_timer: i32,
    /// Ticks from a group's pop to its attack, and the garbage animation,
    /// shorter in fever (`m_chainPopSpeed`, `m_garbageSpeed`,
    /// `m_garbageEndTime`, `m_puyoBounceEnd`).
    pop_speed: i32,
    garbage_speed: i32,
    garbage_end: i32,
    bounce_end: i32,
    create_puyo: bool,
    destroy_timer: i32,
    /// In tenths, like the garbage speed.
    garbage_timer: i32,
    /// Legacy `m_EQ`: the garbage this link's chain sends, before any of
    /// it offsets the Seat's own garbage; while defending, what it takes
    /// off.
    eq: i32,
    /// Legacy `m_bonusEQ`: the next link sends one garbage more (Fever, a
    /// piece placed with garbage on its way).
    bonus_eq: bool,
    /// Legacy `m_divider`: active Seats when the piece was placed, at
    /// least 2; the attack formula divides by it plus one.
    divider: i32,
    attack_state: AttackState,
    has_moved: bool,
    /// `MovePuyo::m_visible`: the piece is drawn. Set on every MOVE Tick,
    /// cleared when it is placed.
    piece_shown: bool,
    forgive_garbage: bool,
    /// The normal and fever garbage trays.
    pub(crate) trays: [GarbageCounter; 2],
    /// The tray garbage falls from and defends: the fever one in fever
    /// (`m_activeGarbage`).
    pub(crate) active_tray: Tray,
    /// Which tray of each Seat this Seat's attacks land in, set on each
    /// chain's first link (`m_targetGarbage`).
    targets: Vec<Tray>,
    /// The last Seat whose attack on this Seat ended (`m_lastAttacker`).
    last_attacker: Option<usize>,
    /// This Remote Seat's drops not yet confirmed with `d`.
    wait_for_confirm: i32,
    /// This Remote Seat's peer latency, as far as it can be seen.
    latency: Latency,
    /// This Remote Seat's peer confirmed a Local Seat's loss with `o`.
    lose_confirm: bool,
    pub(crate) lose_win: LoseWin,
    pub(crate) lose_win_timer: i32,
    pub(crate) inbox: Inbox,
    /// What this Seat, rebuilt from a `spectate|` snapshot, does not know
    /// (all clear for any other Seat).
    pub(crate) unknown: Unknown,
}

/// What a Seat rebuilt from a `spectate|` snapshot does not know, because
/// the snapshot does not hold it (see `Match::rebuild_seat`). The Seat is
/// catching up while any of it can still make what it shows differ from
/// its peer's own client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Unknown {
    /// The score and the falling piece: until its next `p`.
    pub(crate) placement: bool,
    /// The garbage in flight: until its next `g` or `n`.
    pub(crate) garbage: bool,
    /// Fever time left, in the Fever Rule Sets that run it down: until a
    /// fever ends and the time starts over.
    pub(crate) fever_time: bool,
    /// Where the garbage columns stand: the Tsu bag's Mersenne Twister or
    /// the Fever cycle. Never learned, and harmless while every drop is
    /// whole rows, which land the same wherever the columns stand.
    pub(crate) garbage_columns: bool,
    /// A drop that was not whole rows fell with the columns unknown: the
    /// board may differ from the peer's for the rest of the Match.
    pub(crate) board: bool,
    /// In the Fever Rule Sets, an all clear outside fever draws from the
    /// piece stream (and the fever colour stream), and the snapshot does not
    /// count those draws: until the next `p` shows whether the dealt piece
    /// is the peer's.
    pub(crate) pieces: bool,
    /// That `p` had other colours: the piece and fever colour streams are
    /// off for the rest of the Match.
    pub(crate) pieces_off: bool,
}

impl Unknown {
    /// Anything not known that still matters.
    pub(crate) fn any(&self) -> bool {
        self.placement
            || self.garbage
            || self.fever_time
            || self.board
            || self.pieces
            || self.pieces_off
    }
}

impl Seat {
    /// `Player::reset`: field cleared, values initialised, next list drawn,
    /// and Phase GETREADY for an active Seat. An inactive slot stays IDLE.
    pub(crate) fn new(rules: &Rules, seed: u32, setup: &SeatSetup) -> Self {
        let colors = rules.fixed_colors.unwrap_or(setup.colors).clamp(3, 5);
        // Legacy Rule `fever-rng-seeds`: each Seat's own draws (fever chain
        // type and garbage columns, and fever chain colours one higher) are
        // seeded with the Match seed plus its peer id; its piece colours
        // with the Match seed alone, the same for every Seat
        // (`Player::initValues`, `initNextList`).
        let own_seed = seed.wrapping_add(setup.peer_id);
        let mut seat = Self {
            driver: setup.driver,
            active: setup.active,
            phase: if setup.active {
                Phase::GetReady
            } else {
                Phase::Idle
            },
            field: Field::new(),
            idle_field: Field::new(),
            piece: Piece::new(),
            controls: Controls::default(),
            next: VecDeque::new(),
            rng: PieceRng::new(rules.legacy_rng, seed),
            seed,
            nuisance: NuisanceBag::new(own_seed),
            fever_rng_chain: MersenneTwister::new(own_seed),
            fever_rng_color: MersenneTwister::new(own_seed.wrapping_add(1)),
            fever_draws: 0,
            garbage_cycle: 0,
            character: setup.character,
            colors,
            turns: 0,
            ready_go_timer: 0,
            margin_timer: 0,
            target_point: rules.target_point,
            score: 0,
            score_at_prepare: 0,
            current_score: 0,
            drop_bonus: 0,
            chain: 0,
            predicted_chain: 0,
            found_chain: false,
            popped_chain: false,
            all_clear: false,
            fever_mode: false,
            fever_end: false,
            gauge: FeverGauge::new(rules.initial_fever_count),
            fever_chain: 5,
            transition_timer: 0,
            pop_speed: rules.chain_pop_speed,
            garbage_speed: rules.garbage_speed,
            garbage_end: rules.garbage_end,
            bounce_end: rules.bounce_end,
            create_puyo: false,
            destroy_timer: 0,
            garbage_timer: 0,
            eq: 0,
            bonus_eq: false,
            divider: 2,
            attack_state: AttackState::None,
            has_moved: false,
            piece_shown: false,
            forgive_garbage: false,
            trays: Default::default(),
            active_tray: Tray::Normal,
            targets: Vec::new(),
            last_attacker: None,
            wait_for_confirm: 0,
            latency: Latency::default(),
            lose_confirm: false,
            lose_win: LoseWin::Playing,
            lose_win_timer: 0,
            inbox: Inbox::default(),
            unknown: Unknown::default(),
        };
        if rules.endless_fever {
            seat.start_endless_fever();
        }
        if rules.timed_fever {
            seat.start_timed_fever(rules);
        }
        if rules.fixed_colors.is_none() {
            seat.trays[Tray::Normal as usize].gq += setup.handicap.max(0);
        }
        seat.turns = setup.previous_turns;
        seat.init_next_list(rules);
        seat.turns = 0;
        seat
    }

    /// Legacy Rule `endless-fever-vs` (`EndlessFeverVsOnlineRuleSet::onInit`):
    /// a full gauge, so the fever starts right after the get-ready, 99
    /// seconds of fever time that never run down, so it never ends, and
    /// 270 garbage on the normal tray, which stays there while the Seat is
    /// in fever.
    fn start_endless_fever(&mut self) {
        self.gauge.set_count(FULL);
        self.gauge.seconds = ENDLESS_SECONDS;
        self.gauge.endless = true;
        self.trays[Tray::Normal as usize].gq = ENDLESS_GARBAGE;
    }

    /// `EndlessFeverRuleSet::onInit` (offline Endless Fever): a full gauge,
    /// so the fever starts right after the get-ready, and 60 seconds of
    /// fever time, up to 99.
    fn start_timed_fever(&mut self, rules: &Rules) {
        self.gauge.set_count(FULL);
        self.gauge.seconds = TIMED_SECONDS;
        self.gauge.max_seconds = rules.max_fever_seconds;
    }

    /// `initNextList`: two 3-colour pairs, then one of the Seat's colours.
    /// Where the opening may not be four of one colour, the second pair is
    /// drawn again until it is not (`checkAllClearStart`).
    pub(crate) fn init_next_list(&mut self, rules: &Rules) {
        self.rng = PieceRng::new(rules.legacy_rng, self.seed);
        self.next.clear();
        self.add_pair(rules, 3);
        self.add_pair(rules, 3);
        while !rules.all_clear_start
            && self.next.len() == 4
            && self.next.iter().all(|c| *c == self.next[0])
        {
            self.next.pop_back();
            self.next.pop_back();
            self.add_pair(rules, 3);
        }
        self.add_pair(rules, self.colors);
    }

    fn remote(&self) -> bool {
        self.driver == Driver::Remote
    }

    /// Rebuilt from a snapshot and not yet sure to show what its peer's
    /// client shows.
    pub(crate) fn catching_up(&self) -> bool {
        self.unknown.any()
    }

    /// The Match seed this Seat's pieces come from.
    pub(crate) fn seed(&self) -> u32 {
        self.seed
    }

    /// Takes `draws` fever chains' worth from the fever chain type and
    /// colour streams, as `Player::getUpdate` does for a snapshot's
    /// `m_calledRandomFeverChain`.
    pub(crate) fn skip_fever_draws(&mut self, draws: u32) {
        for _ in 0..draws {
            self.fever_rng_chain.next_u32();
            self.fever_rng_color.next_u32();
        }
        self.fever_draws = draws;
    }

    /// The state a fever leaves once it has started (`startFever` past its
    /// transition): the fever field and tray in play, and fever's timings.
    /// `normal` and `fever` are the two fields.
    pub(crate) fn restore_fever(&mut self, normal: Field, fever: Field) {
        self.fever_mode = true;
        self.fever_end = false;
        self.field = fever;
        self.idle_field = normal;
        self.active_tray = Tray::Fever;
        self.transition_timer = 150;
        self.pop_speed = 11;
        self.garbage_speed = 80;
        self.garbage_end = 800;
        self.bounce_end = 40;
    }

    /// The state a fever leaves once it has ended (`endFever` past its
    /// transition): fever time starts over.
    pub(crate) fn restore_after_fever(&mut self, normal: Field, fever: Field) {
        self.fever_mode = false;
        self.field = normal;
        self.idle_field = fever;
        self.active_tray = Tray::Normal;
        self.gauge.seconds = FEVER_SECONDS;
    }

    /// Aims this Seat's attacks at each other Seat's tray in play, as
    /// `Player::getUpdate` does.
    pub(crate) fn aim_at(&mut self, trays: Vec<Tray>) {
        self.targets = trays;
    }

    fn replayed(&self) -> bool {
        self.driver == Driver::Replayed
    }

    /// The Seat is placed by the `p` at the head of its queue.
    fn placed_by_message(&self) -> bool {
        self.driver != Driver::Local
    }

    /// Legacy `m_loseWin == NOWIN && m_active` (`getActivePlayers`).
    fn playing(&self) -> bool {
        self.lose_win == LoseWin::Playing && self.active
    }

    /// Legacy `getGarbageSum`: both trays.
    fn garbage_sum(&self) -> i32 {
        self.trays.iter().map(|t| t.cq + t.gq).sum()
    }

    fn active(&mut self) -> &mut GarbageCounter {
        &mut self.trays[self.active_tray as usize]
    }

    /// The garbage due on the tray in play.
    fn due(&self) -> i32 {
        self.trays[self.active_tray as usize].gq
    }

    /// The tray of Seat `j` this Seat's attacks land in.
    fn target(&self, j: usize) -> Tray {
        self.targets.get(j).copied().unwrap_or(Tray::Normal)
    }

    /// The shape of the piece dealt at turn `turn` (`getFromDropPattern`).
    ///
    /// Legacy Rule `character-drop-pattern`: in the Fever Rule Sets each
    /// Character deals its own repeating cycle of 16 shapes (doublets,
    /// triplets, transposed triplets, quadruplets and big pieces); in Tsu
    /// every piece is a doublet.
    pub(crate) fn shape_at(&self, rules: &Rules, turn: u32) -> PieceShape {
        if !rules.drop_pattern {
            return PieceShape::Doublet;
        }
        let character = usize::from(self.character).min(DROP_PATTERNS.len() - 1);
        DROP_PATTERNS[character][(turn % 16) as usize]
    }

    /// Legacy `getAttackSum`: attack not yet offset by own garbage.
    fn attack_sum(&self) -> i32 {
        (self.eq - self.garbage_sum().max(0)).max(0)
    }

    /// `addNewColorPair`.
    ///
    /// Legacy Rule `fever-piece-rng`: in the Fever Rule Sets each colour is
    /// drawn from the Mersenne Twister, then drawn once more (TGMR) if it
    /// matches any of the first four colours queued, both checked against
    /// the queue as it was before the pair. If the piece this pair makes is
    /// a quadruplet, its second colour is drawn again until it differs from
    /// the first.
    fn add_pair(&mut self, rules: &Rules, colors: u8) {
        let mut c1 = self.rng.next(colors);
        let mut c2 = self.rng.next(colors);
        if rules.legacy_rng {
            c1 = self.tgmr(c1, colors);
            c2 = self.tgmr(c2, colors);
        }
        self.next.push_back(c1);
        while c1 == c2 && self.shape_at(rules, self.turns + 3) == PieceShape::Quadruplet {
            c2 = self.rng.next(colors);
        }
        self.next.push_back(c2);
    }

    /// `Player::TGMR`.
    fn tgmr(&mut self, color: Color, colors: u8) -> Color {
        if self.next.len() >= 4 && self.next.iter().take(4).any(|c| *c == color) {
            self.rng.next(colors)
        } else {
            color
        }
    }

    fn end_phase(&mut self, rules: &Rules) {
        let from = self.phase;
        let next = rules.next_phase(
            from,
            PhaseContext {
                found_chain: self.found_chain,
                remote: self.remote(),
                fever_mode: self.fever_mode,
                fever_end: self.fever_end,
                popped_chain: self.popped_chain,
                all_clear: self.all_clear,
            },
        );
        match (from, next) {
            (_, Phase::CreatePuyo) => self.create_puyo = true,
            (_, Phase::DestroyPuyo) => self.destroy_timer = 1,
            (Phase::CheckEndFever, Phase::DropFever) => self.popped_chain = false,
            (Phase::CheckFever, Phase::DropPuyo) => self.all_clear = false,
            _ => {}
        }
        self.phase = next;
    }

    fn head(&self) -> Option<Head> {
        self.inbox.queue.front().map(|(_, q)| q.head())
    }

    fn pop(&mut self) -> Option<u32> {
        self.inbox.queue.pop_front().map(|(i, _)| i)
    }

    fn get_ready(&mut self, rules: &Rules) {
        if self.ready_go_timer >= GET_READY_TICKS {
            self.controls.release();
            self.end_phase(rules);
            self.ready_go_timer = 0;
            return;
        }
        self.ready_go_timer += 1;
    }

    pub(crate) fn prepare(&mut self, rules: &Rules) {
        let c1 = self.next[0];
        let c2 = self.next[1];
        self.add_pair(rules, self.colors);
        if self.next.len() > 6 {
            self.next.pop_front();
            self.next.pop_front();
        }
        let shape = self.shape_at(rules, self.turns);
        self.piece.prepare(shape, c1, c2);
        if self.remote() {
            self.controls.release();
        }
        self.score_at_prepare = self.score;
        self.end_phase(rules);
        self.popped_chain = false;
        self.create_puyo = false;
        self.forgive_garbage = false;
    }

    /// `MovePuyo::move`. A Local Seat steers with its Buttons. A Remote Seat
    /// shows the head `m`, drops a head `q`, falls on its own, and leaves
    /// MOVE when a `p` reaches the head.
    fn move_piece(
        &mut self,
        seat: usize,
        rules: &Rules,
        seats: usize,
        tick: u32,
        out: &mut TickOutput,
    ) {
        let moving = self.phase == Phase::Move;
        if !self.remote() {
            let moved = self.piece.tick(
                &self.field,
                &mut self.controls,
                moving,
                rules.quick_drop,
                self.colors,
            );
            // A Replayed Seat's recording was made offline, with no `q`.
            if let Some(positions) = moved.quick_dropped
                && self.driver == Driver::Local
            {
                out.send(seat, GameMessage::QuickDrop { positions });
            }
            self.score += moved.drop_points;
            self.drop_bonus += moved.drop_points;
            // A Replayed Seat's piece locks as it did when it was recorded,
            // so it scores no soft drop after that; if the recorded `p` comes
            // first, it ends the turn (`MovePuyo::placePuyos` when replaying).
            let placed = self.replayed() && moving && matches!(self.head(), Some(Head::Place(_)));
            if moved.locked || placed {
                // Legacy Rule `own-piece-turns`: one turn per piece locked.
                self.turns += 1;
                self.end_phase(rules);
            }
            // Rooms of more than 10 send no `m`.
            if self.driver == Driver::Local
                && self.phase == Phase::Move
                && seats <= 10
                && let Some(m) = self
                    .piece
                    .announce(&self.controls, tick, self.score, self.turns)
            {
                out.send(seat, GameMessage::Move(m));
            }
            return;
        }
        if moving && let Some(Head::Move(m)) = self.head() {
            if let Some(m) = m
                && i64::from(m.turns) == i64::from(self.turns)
            {
                self.piece.mirror(&m);
                self.score = m.score_val;
            }
            self.pop();
        }
        if moving && let Some(Head::QuickDrop) = self.head() {
            self.pop();
        }
        self.piece.tick(
            &self.field,
            &mut Controls::default(),
            moving,
            false,
            self.colors,
        );
        if moving && let Some(Head::Place(_)) = self.head() {
            self.turns += 1;
            self.end_phase(rules);
        }
    }

    /// The `p` a Local Seat sends for the piece it is placing.
    ///
    /// Legacy Rule `own-piece-legal-p`: the axis first, then the second
    /// puyo, then two more cells that a doublet leaves at (-10, -10).
    fn placement(&self) -> Place {
        let p = &self.piece;
        Place {
            color1: p.color1 as i32,
            color2: p.color2 as i32,
            color_big: p.color_big as i32,
            positions: p.pos,
            score_val: self.score,
            drop_bonus: self.drop_bonus,
            margin_timer: self.margin_timer,
            divider: self.divider,
            bonus_eq: i32::from(self.bonus_eq),
        }
    }

    fn search_chain(&mut self, seat: usize, rules: &Rules, out: &mut TickOutput) {
        self.field.clear_hidden_rows();
        if self.chain == 0 {
            self.predicted_chain = self.field.predict_chain(rules.puyo_to_clear);
        }
        let groups = self.field.pop_groups(rules.puyo_to_clear);
        self.found_chain = !groups.is_empty();
        if self.found_chain {
            self.popped_chain = true;
        }

        let mut point = 0;
        let mut link_bonus = 0;
        let mut colors = [false; 5];
        for (color, cells) in &groups {
            colors[*color as usize] = true;
            point += 10 * cells.len() as i32;
            link_bonus += rules.link_bonus(cells.len());
        }
        if self.found_chain {
            self.chain += 1;
        } else {
            self.bonus_eq = false;
        }
        let distinct = colors.iter().filter(|c| **c).count();
        let mut bonus = rules.chain_bonus(self.chain, self.character, self.fever_mode)
            + rules.color_bonus(distinct)
            + link_bonus;
        if self.chain == 1 && bonus == 0 {
            bonus = 1;
        }
        if self.chain > 0 {
            self.score += point * bonus;
            self.current_score += point * bonus;
            if rules.add_drop_bonus {
                self.current_score += self.drop_bonus_once();
            }
        }
        // The Fever Rule Sets pay an all clear later, from `CHECKFEVER` or
        // `CHECKENDFEVER`.
        if self.chain > 0 && self.all_clear && rules.all_clear_pays_with_chain {
            self.current_score += self.all_clear_bonus();
        }
        if self.found_chain {
            out.events.push(Event::Popped {
                seat,
                chain: self.chain,
                point,
                bonus,
                groups: groups
                    .into_iter()
                    .map(|(color, cells)| PoppedGroup { color, cells })
                    .collect(),
            });
        }
        self.end_phase(rules);
    }

    /// Legacy Rule `drop-bonus`: soft drop points join the attack of the
    /// next chain, capped at 300, and only its first search uses them.
    fn drop_bonus_once(&mut self) -> i32 {
        let bonus = self.drop_bonus.min(300);
        self.drop_bonus = 0;
        bonus
    }

    /// Legacy Rule `all-clear-draw`: in Tsu an all clear pays 30 garbage
    /// (30 times the target point) with the first link of the next chain
    /// (`TsuOnlineRuleSet::onAllClearPop`), and draws nothing from the piece
    /// stream, so the coming pieces are the same as without it. The Fever
    /// Rule Sets draw from it instead: an all clear outside fever drops a
    /// 4-link fever chain whose type is drawn from the piece stream, so
    /// every piece after it is one draw later ([`Seat::check_fever`]).
    fn all_clear_bonus(&mut self) -> i32 {
        self.all_clear = false;
        30 * self.target_point
    }

    /// A group pops 24 Ticks after it is found, 10 in fever
    /// (`m_chainPopSpeed`, see [`Seat::start_fever`]).
    ///
    /// Legacy Rule `attack-formula`: a link of at least the required chain
    /// sends `units * 3 / (divider + 1)` garbage (times the fever power in
    /// fever), where `units` is the score so far over the target point and
    /// the divider is the number of active Seats when the piece was placed,
    /// at least 2 (2 for a Seat alone). The score left below a unit carries
    /// over; a shorter link throws it away. A bonus EQ (Fever) adds one.
    fn destroy_puyos(&mut self, seats: usize, rules: &Rules) {
        self.destroy_timer += 1;
        if self.destroy_timer != self.pop_speed {
            return;
        }
        if self.chain as i32 >= rules.required_chain {
            let div = if seats > 1 { self.divider.max(2) } else { 2 };
            let units = self.current_score / self.target_point;
            let power = if self.fever_mode {
                rules.fever_power
            } else {
                100
            };
            self.eq = legacy_float::attack(units, div, power);
            self.current_score -= self.target_point * units;
            if self.bonus_eq {
                self.eq += 1;
                self.bonus_eq = false;
            }
        } else {
            self.current_score = 0;
        }
        self.end_phase(rules);
    }

    /// `Field::dropGarbage`: up to 30 of `amount` fall, in columns from
    /// the bag (Tsu) or the fixed cycle (Fever). The tray in play loses
    /// what fell, so it can go below 0 for a Remote Seat that drops more
    /// than this client expected.
    fn drop_garbage(
        &mut self,
        seat: usize,
        rules: &Rules,
        amount: i32,
        out: &mut TickOutput,
    ) -> i32 {
        let dropped = amount.min(MAX_DROP);
        self.nuisance.reset();
        for i in 0..dropped {
            let x = if rules.legacy_rng {
                fever_garbage_column(self.garbage_cycle)
            } else {
                self.nuisance.next()
            };
            self.field
                .drop_garbage_puyo(x, i / super::BOARD_WIDTH as i32);
            self.garbage_cycle = self.garbage_cycle.wrapping_add(1);
        }
        if self.unknown.garbage_columns && dropped % super::BOARD_WIDTH as i32 != 0 {
            self.unknown.board = true;
        }
        self.active().gq -= dropped;
        out.events.push(Event::GarbageDropped {
            seat,
            amount: dropped,
        });
        dropped
    }

    /// `setLose` under `TsuOnlineRuleSet::onLose`: a Local Seat waits for
    /// its peers to confirm, a Remote Seat has simply lost.
    fn set_lose(&mut self, seat: usize, out: &mut TickOutput) {
        self.lose_win = if self.remote() {
            LoseWin::Lost
        } else {
            LoseWin::LoseWait
        };
        self.phase = Phase::LoseDrop;
        out.events.push(Event::Lost { seat });
    }
}

/// What this client can tell of a Remote Seat's peer latency, to judge its
/// messages the way its own client saw the Match.
///
/// The peer sees this client's Seats about half a round trip late, and its
/// messages reach here about half a round trip after it sent them. So
/// garbage that came due here less than one round trip before its `p`
/// arrived had not come due on the peer's client when it placed, and Legacy
/// forgives it (`Field::createPuyo`). The round trip is measured from each
/// drop played here (a Local Seat's `g` or `n`; for a spectator watching two
/// Remote Seats, the other Seat's) to the peer's `d` for it. A `d` that
/// arrives before its drop is played here (a spectator hears the two peers
/// with different delays) counts as a negative round trip. Only the desync
/// check reads this: the peer's own `g` or `n` still decides what drops.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Latency {
    /// Ticks since each drop not yet confirmed with `d` was played, oldest
    /// first.
    unconfirmed: VecDeque<u32>,
    /// Ticks since each `d` that arrived before the drop it confirms.
    early: VecDeque<u32>,
    /// The last round trip measured, in Ticks.
    round_trip: Option<i32>,
    /// The last [`SPREAD_WINDOW`] round trips, while they are measured the
    /// spectator's way; empty otherwise.
    spectator_round_trips: VecDeque<i32>,
    /// Ticks since the Seat's garbage last came due from none.
    since_due: Option<u32>,
    /// When the Seat's `p` arrived: the round trip less the Ticks since its
    /// garbage came due from none. Positive: the peer had not seen it come
    /// due, so Legacy forgave it. Cleared by `fo` and by the drop.
    slack_at_place: Option<i32>,
    /// Ticks since each amount of the Seat's garbage came due, and how
    /// much, over the last [`RECENT_DUE_TICKS`].
    recent_due: VecDeque<(u32, i32)>,
}

/// How long [`Latency`] remembers garbage coming due: far longer than any
/// round trip.
const RECENT_DUE_TICKS: u32 = 600;

/// How many recent round trips a spectator's spread is taken over. A
/// spectator measures one per drop of the other Seat, about one per turn,
/// and each spans two network paths, so they jump by several Ticks from one
/// turn to the next. Five turns (a few seconds of play) show that jitter
/// while still following a connection that gets better or worse; a longer
/// window would keep one old spike in the spread for longer.
const SPREAD_WINDOW: usize = 5;

impl Latency {
    /// A drop the peer will confirm was played here.
    fn sent(&mut self) {
        if let Some(age) = self.early.pop_front() {
            self.measured(-ticks(age), true);
        } else {
            self.unconfirmed.push_back(0);
        }
    }

    /// The peer's `d`. `every_drop_played`: every drop it can confirm is
    /// played here too, so a `d` with none waiting confirms one to come.
    fn confirmed(&mut self, every_drop_played: bool) {
        if let Some(age) = self.unconfirmed.pop_front() {
            self.measured(ticks(age), every_drop_played);
        } else if every_drop_played {
            self.early.push_back(0);
        }
    }

    fn measured(&mut self, rtt: i32, by_spectator: bool) {
        self.round_trip = Some(rtt);
        if by_spectator {
            self.spectator_round_trips.push_back(rtt);
            if self.spectator_round_trips.len() > SPREAD_WINDOW {
                self.spectator_round_trips.pop_front();
            }
        } else {
            self.spectator_round_trips.clear();
        }
    }

    /// From the shortest to the longest recent spectator round trip.
    fn spectator_spread(&self) -> Option<u32> {
        let rtts = &self.spectator_round_trips;
        let (min, max) = (rtts.iter().min()?, rtts.iter().max()?);
        Some(max.abs_diff(*min))
    }

    fn came_due(&mut self, amount: i32) {
        if amount > 0 {
            self.recent_due.push_back((0, amount));
        }
    }

    fn came_due_from_none(&mut self) {
        self.since_due = Some(0);
    }

    /// Garbage that came due less than `rtt` Ticks ago, too recently for
    /// the peer to have seen it.
    fn unseen_amount(&self, rtt: i32) -> i32 {
        self.recent_due
            .iter()
            .filter(|(age, _)| ticks(*age) < rtt)
            .map(|(_, amount)| amount)
            .sum()
    }

    /// The Seat's `p` arrived.
    fn placed(&mut self) {
        self.slack_at_place = match (self.since_due, self.round_trip) {
            (Some(age), Some(rtt)) => Some(rtt.saturating_sub(ticks(age))),
            _ => None,
        };
    }

    /// `fo`, or the drop: nothing forgiven any more.
    fn offset(&mut self) {
        self.slack_at_place = None;
    }

    /// The `g` or `n` the peer should have sent with `due` garbage due here
    /// (`forgiven` by Legacy's own rule), had the round trip been `shift`
    /// Ticks longer.
    fn expected_drop(&self, due: i32, forgiven: bool, shift: i32) -> GameMessage {
        let unseen_at_place = self
            .slack_at_place
            .is_some_and(|slack| slack.saturating_add(shift) > 0);
        let seen = match self.round_trip {
            Some(rtt) => due - self.unseen_amount(rtt.saturating_add(shift)),
            None => due,
        };
        if seen > 0 && !forgiven && !unseen_at_place {
            GameMessage::Garbage {
                amount: seen.min(MAX_DROP),
            }
        } else {
            GameMessage::NoGarbage
        }
    }

    /// By how many Ticks the round trip would have to be off for the peer
    /// to have been right to send `received`, if any change of it would do.
    fn margin(&self, due: i32, forgiven: bool, received: &GameMessage) -> Option<RoundTripMargin> {
        self.round_trip?;
        let ticks_off = (1..=RECENT_DUE_TICKS).find(|&k| {
            let k = ticks(k);
            [k, -k]
                .iter()
                .any(|&shift| self.expected_drop(due, forgiven, shift) == *received)
        })?;
        Some(RoundTripMargin {
            ticks: ticks_off,
            spectator_spread: self.spectator_spread(),
        })
    }

    /// One Tick passed.
    fn age(&mut self) {
        for (a, _) in &mut self.recent_due {
            *a = a.saturating_add(1);
        }
        while self
            .recent_due
            .front()
            .is_some_and(|(a, _)| *a > RECENT_DUE_TICKS)
        {
            self.recent_due.pop_front();
        }
        for a in self
            .unconfirmed
            .iter_mut()
            .chain(&mut self.early)
            .chain(&mut self.since_due)
        {
            *a = a.saturating_add(1);
        }
    }
}

fn ticks(age: u32) -> i32 {
    i32::try_from(age).unwrap_or(i32::MAX)
}

/// This client watches two Remote Seats and nothing else, so each peer's
/// `d` confirms the other Seat's drops, which are played here too.
fn spectating_two(seats: &[Seat]) -> bool {
    seats.iter().filter(|s| s.active).count() == 2 && seats.iter().all(|s| !s.active || s.remote())
}

/// One Tick passed for every Seat.
pub(crate) fn age(seats: &mut [Seat]) {
    for s in seats {
        s.latency.age();
    }
}

/// Takes in one message that arrived for Seat `seat`.
pub(crate) fn receive(seats: &mut [Seat], seat: usize, incoming: Incoming, out: &mut TickOutput) {
    let every_drop_played = spectating_two(seats);
    let Some(s) = seats
        .get_mut(seat)
        .filter(|s| s.placed_by_message() && s.active)
    else {
        out.diagnose(seat, None, Problem::Ignored);
        return;
    };
    let index = s.inbox.received;
    s.inbox.received += 1;
    let message = match incoming {
        Incoming::Message(m) => m,
        Incoming::Text(text) => match GameMessage::parse(&text) {
            Ok(m) => m,
            Err(error) => {
                out.diagnose(
                    seat,
                    Some(index),
                    Problem::Malformed {
                        text: text.clone(),
                        error,
                    },
                );
                s.inbox.queue.push_back((index, Queued::Garbled(text)));
                return;
            }
        },
    };
    match message {
        GameMessage::Ack => {
            s.wait_for_confirm -= 1;
            s.latency.confirmed(every_drop_played);
        }
        GameMessage::LoseAck => s.lose_confirm = true,
        GameMessage::Select { .. }
        | GameMessage::Choice { .. }
        | GameMessage::Rematch { .. }
        | GameMessage::Update { .. }
        | GameMessage::Spectate(_) => out.diagnose(seat, Some(index), Problem::Ignored),
        m => s.inbox.queue.push_back((index, Queued::Message(m))),
    }
}

/// `Player::unbindPlayer`: the peer left. A Seat still playing loses, its
/// queue is cleared, and nobody waits on its confirmations any more (Legacy
/// leaves its unconfirmed count standing; that is not kept).
pub(crate) fn leave(seats: &mut [Seat], seat: usize, out: &mut TickOutput) {
    let Some(s) = seats.get_mut(seat).filter(|s| s.remote() && s.active) else {
        out.diagnose(seat, None, Problem::Ignored);
        return;
    };
    s.active = false;
    s.inbox.queue.clear();
    s.wait_for_confirm = 0;
    s.latency = Latency::default();
    if s.lose_win == LoseWin::Playing && s.phase != Phase::Idle {
        // A Seat that leaves has lost, with nothing to confirm.
        s.lose_win = LoseWin::Lost;
        s.phase = Phase::LoseDrop;
        out.events.push(Event::Lost { seat });
    }
}

/// The player of Local Seat `seat` gives up: it loses now, as a top-out
/// would make it (Legacy `Game::playGame`: Start in a solo game calls
/// `setLose` after the Tick's play). Anything else is left alone.
pub(crate) fn give_up(seats: &mut [Seat], seat: usize, out: &mut TickOutput) {
    let Some(s) = seats.get_mut(seat) else {
        return;
    };
    if s.driver == Driver::Local
        && s.active
        && s.lose_win == LoseWin::Playing
        && s.phase != Phase::Idle
    {
        s.set_lose(seat, out);
    }
}

/// One Seat's go within a Tick, `Player::play` and the handlers it calls:
/// every Seat, as `Player` reaches into `m_currentGame->m_players`, the
/// index of the Seat playing, and what the Match shares for the Tick.
pub(super) struct SeatTick<'a> {
    pub(super) seats: &'a mut [Seat],
    /// The Seat playing.
    pub(super) i: usize,
    pub(super) rules: &'a Rules,
    /// `Game::m_stopChaining`: the confirm stall holds every Seat's garbage
    /// animation.
    pub(super) stop_chaining: &'a mut bool,
    pub(super) tick: u32,
    pub(super) out: &'a mut TickOutput,
}

impl SeatTick<'_> {
    /// Legacy Rule `phase-tick-order`: `Player::play`. Every handler whose
    /// Phase is current runs, in Legacy's code order, so a Phase ended by an
    /// earlier handler can run its own handler in the same Tick, while one
    /// whose handler comes earlier in the order waits for the next Tick.
    pub(super) fn play(mut self) {
        let (i, rules) = (self.i, self.rules);
        let n = self.seats.len();
        let s = &mut self.seats[i];
        // `processMessage`: a head `fo` is taken whatever the Phase.
        if s.remote() && matches!(s.head(), Some(Head::FeverOffset)) {
            s.latency.offset();
            s.pop();
            self.on_offset();
        }
        let s = &mut self.seats[i];
        // `playLightEffect`, then `playFever`: the gauge catches up, and fever
        // time runs out while the Seat plays on and no stall holds the Match.
        s.gauge.update();
        if s.fever_mode {
            if s.gauge.seconds > 0
                && !s.gauge.endless
                && s.lose_win == LoseWin::Playing
                && !*self.stop_chaining
            {
                s.gauge.seconds -= 1;
            }
            s.gauge.update();
        }
        if !matches!(s.phase, Phase::PickColors | Phase::Idle) {
            s.margin_timer += 1;
        }
        if s.phase == Phase::GetReady {
            s.get_ready(rules);
        }
        if s.phase == Phase::Prepare {
            s.prepare(rules);
        }
        s.move_piece(i, rules, n, self.tick, self.out);
        if s.phase == Phase::Move {
            s.has_moved = true;
            s.piece_shown = true;
        }
        if s.phase == Phase::CreatePuyo {
            self.create_puyo();
            let s = &mut self.seats[i];
            s.chain = 0;
            s.predicted_chain = 0;
            if rules.margin_time >= 0 {
                s.target_point = rules.target_at(s.margin_timer);
            }
        }
        let s = &mut self.seats[i];
        if s.phase == Phase::DropPuyo {
            s.field.drop_puyos();
            s.end_phase(rules);
        }
        s.field.fall(rules.delayed_fall);
        s.field.bounce(s.bounce_end, rules.bounce_speed);
        if matches!(s.phase, Phase::FallPuyo | Phase::FallGarbage) && s.field.is_settled() {
            s.end_phase(rules);
        }
        if s.phase == Phase::SearchChain {
            s.search_chain(i, rules, self.out);
        }
        if s.phase == Phase::DestroyPuyo {
            s.destroy_puyos(n, rules);
        }
        if self.seats[i].phase == Phase::Garbage && !*self.stop_chaining {
            self.garbage_phase();
        }
        if self.seats[i].attack_state == AttackState::CounterAttack {
            self.counter_garbage();
        }
        if self.seats[i].phase == Phase::CheckAllClear {
            check_winner(self.seats, i);
            let s = &mut self.seats[i];
            if s.field.count() == 0 {
                s.all_clear = true;
                self.out.events.push(Event::AllClear { seat: i });
            }
            s.end_phase(rules);
        }
        if self.seats[i].phase == Phase::DropGarbage {
            self.drop_garbage_local();
        }
        if self.seats[i].phase == Phase::CheckLoser {
            self.seats[i].check_loser(i, rules, true, self.out);
        }
        if self.seats[i].phase == Phase::WaitGarbage {
            self.wait_garbage();
        }
        if self.seats[i].phase == Phase::WaitConfirmGarbage {
            self.confirm_garbage();
        }
        if self.seats[i].phase == Phase::CheckFever {
            self.seats[i].check_fever(i, rules, self.out);
        }
        if self.seats[i].phase == Phase::PrepareFever {
            self.seats[i].start_fever(rules);
        }
        if self.seats[i].phase == Phase::DropFever {
            self.seats[i].drop_fever_chain(rules);
        }
        if self.seats[i].phase == Phase::CheckEndFever {
            self.seats[i].check_end_fever(i, rules, self.out);
        }
        if self.seats[i].phase == Phase::EndFever {
            self.end_fever();
        }
        if self.seats[i].phase == Phase::CheckEndFeverOnline {
            self.seats[i].check_end_fever_online(i, rules, self.out);
        }
        if self.seats[i].phase == Phase::LoseDrop {
            self.lose_game();
        }
        if self.seats[i].phase == Phase::WaitLose {
            self.wait_lose();
        }
        let s = &mut self.seats[i];
        if s.lose_win == LoseWin::Win {
            s.phase = Phase::Idle;
        }
    }
}

impl SeatTick<'_> {
    /// `Field::createPuyo`. A Local Seat sends its `p` once the rotation
    /// animation has finished; a Remote Seat takes the `p` at the head of its
    /// queue. Either way the piece goes on the field.
    ///
    /// Legacy Rule `forgive-garbage`: a Seat that places a piece outside fever
    /// with no garbage due is forgiven the turn's drop, so garbage that comes
    /// due during its chain waits for its next turn.
    fn create_puyo(&mut self) {
        let (i, rules) = (self.i, self.rules);
        let active = self.seats.iter().filter(|s| s.playing()).count() as i32;
        let s = &mut self.seats[i];
        if !s.create_puyo {
            return;
        }
        let cells = if s.placed_by_message() {
            let Some(Head::Place(scanned)) = s.head() else {
                return;
            };
            s.divider = active.max(2);
            s.award_bonus_eq(rules);
            let index = s.pop().expect("head");
            receive_placement(s, i, index, &scanned, self.out)
        } else {
            if s.piece.rotate_counter != 0 || s.piece.flip_counter != 0 {
                return;
            }
            s.divider = active.max(2);
            s.award_bonus_eq(rules);
            self.out.send(i, GameMessage::Place(s.placement()));
            s.piece
                .cells()
                .into_iter()
                .map(|(x, y, c)| (x, y, Some(c)))
                .collect()
        };
        s.piece_shown = false;
        for (x, y, color) in cells {
            if let Some(color) = color {
                s.field.add(x, y, PuyoKind::Color(color));
            }
        }
        // Garbage due falls on this turn, except outside fever with none due.
        if !s.fever_mode && s.due() <= 0 {
            s.forgive_garbage = true;
        }
        if s.remote() {
            s.latency.placed();
        }
        s.end_phase(rules);
    }
}

impl Seat {
    pub(super) fn piece_shown(&self) -> bool {
        self.piece_shown
    }

    /// In Fever, a Local Seat placing a piece with garbage on its way
    /// earns one more garbage on its next link (`m_bonusEq`). A Remote
    /// Seat's comes in its `p`.
    fn award_bonus_eq(&mut self, rules: &Rules) {
        if rules.bonus_eq && !self.remote() && self.garbage_sum() > 0 {
            self.bonus_eq = true;
        }
    }
}

/// A Remote Seat adopts a `p`: the colours, cells, score, drop bonus,
/// divider and bonus flag are the peer's, and its margin timer too unless it
/// is more than 20 seconds ahead. Returns the cells to place; a colour that
/// is not a puyo colour places nothing there.
fn receive_placement(
    s: &mut Seat,
    seat: usize,
    index: u32,
    scanned: &ScannedPlace,
    out: &mut TickOutput,
) -> Vec<(i32, i32, Option<Color>)> {
    // `sscanf` overwrites only what it reads: the rest keeps the Seat's own
    // piece and values, and the margin timer and bonus flag read as 0.
    let own = s.placement();
    let mut v = place_values(&own);
    v[13] = 0;
    v[15] = 0;
    for (slot, value) in v.iter_mut().zip(&scanned.values) {
        *slot = *value;
    }
    let received = Place {
        color1: v[0],
        color2: v[1],
        color_big: v[2],
        positions: [(v[3], v[4]), (v[5], v[6]), (v[7], v[8]), (v[9], v[10])],
        score_val: v[11],
        drop_bonus: v[12],
        margin_timer: v[13],
        divider: v[14],
        bonus_eq: v[15],
    };

    // What this client expected: its own piece, and its own score plus the
    // soft drop points the peer reports for this turn.
    // A Replayed Seat soft-dropped its own piece from the recorded Buttons.
    let score_val = if s.replayed() {
        own.score_val
    } else {
        s.score_at_prepare + (received.drop_bonus - s.drop_bonus)
    };
    let computed = Place {
        score_val,
        ..own.clone()
    };
    let computed = Place {
        score_val: if s.unknown.placement {
            received.score_val
        } else {
            computed.score_val
        },
        positions: received.positions,
        drop_bonus: received.drop_bonus,
        margin_timer: received.margin_timer,
        divider: received.divider,
        bonus_eq: received.bonus_eq,
        ..computed
    };
    // A Seat catching up is only roughly right: nothing to compare yet.
    let catching_up = s.catching_up();
    if s.unknown.pieces {
        s.unknown.pieces = false;
        // The dealt colours; a big piece's own colour is the player's pick.
        s.unknown.pieces_off =
            (received.color1, received.color2) != (computed.color1, computed.color2);
    }
    if computed != received && !catching_up {
        out.diagnose(
            seat,
            Some(index),
            Problem::Desync {
                received: GameMessage::Place(received.clone()),
                computed: GameMessage::Place(computed),
                round_trip_margin: None,
            },
        );
    }

    s.score = received.score_val;
    s.unknown.placement = false;
    s.drop_bonus = received.drop_bonus;
    s.divider = received.divider;
    if s.margin_timer.saturating_add(MARGIN_SLACK) >= received.margin_timer {
        s.margin_timer = received.margin_timer;
    }
    if received.bonus_eq != 0 {
        s.bonus_eq = true;
    }

    let color = |c: i32| match c {
        0 => Some(Color::Red),
        1 => Some(Color::Green),
        2 => Some(Color::Blue),
        3 => Some(Color::Yellow),
        4 => Some(Color::Purple),
        _ => None,
    };
    // The shape, and which colour goes where, are this client's own: the
    // drop pattern, and the rotation of the last `m`.
    let cells = s.piece.layout(
        received.positions,
        color(received.color1),
        color(received.color2),
        color(received.color_big),
    );
    let mut legal = cells.iter().all(|&(x, y, c)| {
        c.is_some()
            && (0..super::BOARD_WIDTH as i32).contains(&x)
            && (0..super::BOARD_HEIGHT as i32).contains(&y)
            && !s.field.is_puyo(x, y)
    });
    if s.piece.shape == PieceShape::Doublet {
        legal &= cells[0].0.abs_diff(cells[1].0) + cells[0].1.abs_diff(cells[1].1) == 1;
    }
    if !legal {
        out.diagnose(
            seat,
            Some(index),
            Problem::Illegal {
                message: GameMessage::Place(received),
                reason: "the piece is not on free cells of the board in puyo colours",
            },
        );
    }
    cells
}

impl SeatTick<'_> {
    /// `Player::startGarbage`: on a link's first garbage Tick, decide whether
    /// it attacks, offsets, or offsets and counters, from the Seat's own garbage
    /// plus every other Seat's attack still in flight (DEF). A chain's first
    /// link picks, for every other Seat, the tray its attacks land in: the one
    /// that Seat has in play.
    fn start_garbage(&mut self) {
        let i = self.i;
        let seats = &mut *self.seats;
        seats[i].garbage_timer = 0;
        let total_eq: i32 = seats
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, s)| s.attack_sum())
            .sum();
        if seats[i].chain == 1 {
            let trays: Vec<Tray> = seats.iter().map(|s| s.active_tray).collect();
            seats[i].targets = trays;
        }
        let s = &mut seats[i];
        let def = s.garbage_sum() + total_eq;
        if def <= 0 && s.eq > 0 {
            s.attack_state = AttackState::Attack;
            for j in 0..seats.len() {
                if j == i {
                    continue;
                }
                let s = &mut seats[i];
                let due = s.trays[0].gq + s.trays[1].gq;
                if due < 0 {
                    s.eq -= due;
                    s.trays[0].gq = 0;
                    s.trays[1].gq = 0;
                }
                let tray = s.target(j);
                add_attacker(&mut seats[j].trays[tray as usize], i);
            }
            let s = &seats[i];
            self.out.events.push(Event::AttackSent {
                seat: i,
                chain: s.chain,
                amount: s.eq,
            });
        } else if def > 0 {
            self.out.events.push(Event::Defended {
                seat: i,
                chain: s.chain,
            });
            if def - s.eq >= 0 {
                s.attack_state = AttackState::Defend;
                for j in 0..seats.len() {
                    if j != i {
                        let tray = seats[i].target(j);
                        remove_attacker(&mut seats[j], tray, i);
                        check_any_attacker(seats, j, tray);
                    }
                }
            } else {
                s.attack_state = AttackState::CounterDefend;
            }
        } else {
            s.attack_state = AttackState::None;
        }
    }
}

fn add_attacker(target: &mut GarbageCounter, attacker: usize) {
    if !target.accumulator.contains(&attacker) {
        target.accumulator.push(attacker);
    }
}

/// `Player::removeAttacker`: the attacker no longer feeds the tray, and is
/// the Seat's last attacker.
fn remove_attacker(target: &mut Seat, tray: Tray, attacker: usize) {
    let acc = &mut target.trays[tray as usize].accumulator;
    if let Some(k) = acc.iter().position(|&a| a == attacker) {
        acc.remove(k);
        target.last_attacker = Some(attacker);
    }
}

/// `Player::checkAnyAttacker`: attackers that lost or left stop counting;
/// once no chain still feeds Seat `j`'s tray, what is in flight is due.
///
/// Legacy Rule `attacker-deregistration`: an attacker stops feeding a
/// tray with the link that reaches the chain length it predicted when its
/// piece landed, so its garbage stays in flight until then.
fn check_any_attacker(seats: &mut [Seat], j: usize, tray: Tray) {
    let gone: Vec<usize> = seats[j].trays[tray as usize]
        .accumulator
        .iter()
        .copied()
        .filter(|&a| !seats[a].playing())
        .collect();
    for a in gone.into_iter().rev() {
        remove_attacker(&mut seats[j], tray, a);
    }
    let g = &mut seats[j].trays[tray as usize];
    if g.accumulator.is_empty() {
        let was_due = g.gq > 0;
        let added = g.cq;
        g.gq += g.cq;
        g.cq = 0;
        let now_due = g.gq > 0;
        seats[j].latency.came_due(added);
        if !was_due && now_due {
            seats[j].latency.came_due_from_none();
        }
    }
}

impl SeatTick<'_> {
    /// `onOffset`, when a Seat's defence takes garbage off its tray. Online
    /// Tsu takes back the turn's forgiveness; offline Tsu does nothing
    /// (`RuleSet.cpp:171`, `:1200-1203`). Legacy Rule `fever-offset`: in the
    /// Fever Rule Sets the Seat is forgiven its garbage this turn and earns a
    /// point of fever gauge; in Fever its last attacker, out of fever, also
    /// gets a second more fever time (up to 30).
    fn on_offset(&mut self) {
        let (seats, rules) = (&mut *self.seats, self.rules);
        let s = &mut seats[self.i];
        if !rules.offset_fills_gauge {
            if rules.offset_revokes_forgiveness {
                s.forgive_garbage = false;
            }
            return;
        }
        s.forgive_garbage = true;
        s.gauge.add_count();
        if rules.offset_rewards_attacker
            && let Some(a) = s.last_attacker
            && !seats[a].fever_mode
            && seats[a].gauge.below_thirty()
        {
            seats[a].gauge.add_time(60);
        }
    }
}

impl SeatTick<'_> {
    /// `Player::garbagePhase`: the garbage animation of a link, 21 Ticks (11
    /// in fever). Skipped entirely while the confirm stall holds.
    fn garbage_phase(&mut self) {
        let i = self.i;
        if self.seats[i].garbage_timer == 0 {
            self.seats[i].has_moved = false;
            self.start_garbage();
        }
        let s = &mut self.seats[i];
        s.garbage_timer += s.garbage_speed;
        if s.garbage_timer > s.garbage_end {
            self.end_garbage();
            let s = &mut self.seats[i];
            s.garbage_timer = 0;
            s.end_phase(self.rules);
        }
    }
}

impl SeatTick<'_> {
    /// `Player::counterGarbage`: a counter-attack's own animation, which runs
    /// whatever the Phase, after the GARBAGE Phase's handler.
    ///
    /// Legacy Rule `counter-attack-timing`: the counter takes its first step
    /// in the Tick its link's GARBAGE Phase ends, so it lands on the other
    /// Seats 20 Ticks later (10 in fever), not 21. That Tick is the only one it
    /// shares with a GARBAGE Phase: the next link pops 24 Ticks (10 in fever)
    /// after a fall, so the counter has always landed by then.
    fn counter_garbage(&mut self) {
        let s = &mut self.seats[self.i];
        s.garbage_timer += s.garbage_speed;
        if s.garbage_timer > s.garbage_end {
            self.end_garbage();
            self.seats[self.i].garbage_timer = 0;
        }
    }
}

impl Seat {
    /// The defence part of `endGarbage`: the tray in play loses `eq`; a
    /// fever tray that goes below 0 pushes the rest through the normal
    /// one, which never goes below 0 itself.
    fn defend(&mut self) {
        let eq = self.eq;
        self.active().gq -= eq;
        let [normal, fever] = &mut self.trays;
        if self.active_tray == Tray::Fever && normal.gq > 0 && fever.gq < 0 {
            normal.gq += fever.gq;
            fever.gq = 0;
            if normal.gq < 0 {
                fever.gq += normal.gq;
                normal.gq = 0;
            }
        }
    }

    fn clear_trays(&mut self) {
        for t in &mut self.trays {
            t.gq = 0;
            t.cq = 0;
        }
    }
}

impl SeatTick<'_> {
    /// `Player::endGarbage`: the attack lands in every other Seat's garbage in
    /// flight, or the defence takes the attack off the Seat's own garbage and
    /// may turn into a counter-attack.
    fn end_garbage(&mut self) {
        let (i, rules) = (self.i, self.rules);
        let s = &mut self.seats[i];
        if matches!(
            s.attack_state,
            AttackState::Attack | AttackState::CounterAttack
        ) && s.garbage_sum() > 0
            && (s.trays[0].gq > 0 || s.trays[1].gq > 0)
        {
            // Garbage arrived during the attack after all: defend first.
            s.defend();
            if s.garbage_sum() >= 0 {
                s.eq = 0;
                s.attack_state = AttackState::None;
            } else {
                s.eq = -s.garbage_sum();
                s.clear_trays();
            }
        }

        if matches!(
            self.seats[i].attack_state,
            AttackState::Attack | AttackState::CounterAttack
        ) {
            let seats = &mut *self.seats;
            let s = &seats[i];
            let (eq, finished) = (
                s.eq,
                s.chain == s.predicted_chain
                    || (s.attack_state == AttackState::CounterAttack && s.has_moved),
            );
            for j in 0..seats.len() {
                if j == i {
                    continue;
                }
                let tray = seats[i].target(j);
                seats[j].trays[tray as usize].cq += eq;
                if finished {
                    remove_attacker(&mut seats[j], tray, i);
                    check_any_attacker(seats, j, tray);
                }
            }
            // `onAttack`: in Fever 15th a Seat out of fever earns a second of
            // fever time (up to 30) with every attack.
            let s = &mut seats[i];
            if rules.attack_adds_fever_time && !s.fever_mode && s.gauge.below_thirty() {
                s.gauge.add_time(60);
            }
            s.attack_state = AttackState::None;
        }

        let s = &mut self.seats[i];
        if matches!(
            s.attack_state,
            AttackState::Defend | AttackState::CounterDefend
        ) {
            s.defend();
            s.attack_state = AttackState::CounterDefend;
            if !s.remote() {
                self.on_offset();
                // `fo` for the peers.
                self.out.send(i, GameMessage::FeverOffset);
            }
        }

        let seats = &mut *self.seats;
        if seats[i].attack_state == AttackState::CounterDefend {
            let total_eq: i32 = seats
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, s)| s.attack_sum())
                .sum();
            let s = &mut seats[i];
            if s.garbage_sum() + total_eq >= 0 {
                s.attack_state = AttackState::None;
            } else {
                s.attack_state = AttackState::CounterAttack;
                for j in 0..seats.len() {
                    if j == i {
                        continue;
                    }
                    let s = &mut seats[i];
                    if s.garbage_sum() < 0 {
                        s.eq = -s.garbage_sum();
                        s.clear_trays();
                    }
                    let tray = s.target(j);
                    add_attacker(&mut seats[j].trays[tray as usize], i);
                }
                self.out.events.push(Event::CounterAttack {
                    seat: i,
                    amount: seats[i].eq,
                });
            }
        }

        let s = &mut seats[i];
        if s.attack_state != AttackState::CounterAttack {
            s.eq = 0;
        }
    }
}

impl SeatTick<'_> {
    /// `Field::dropGarbage` for a Local Seat: the garbage due falls unless the
    /// Seat is forgiven this turn, and the peers hear `g` or `n`. Each Remote
    /// Seat still playing must then confirm the drop with `d`.
    fn drop_garbage_local(&mut self) {
        let (i, rules, out) = (self.i, self.rules, &mut *self.out);
        let s = &mut self.seats[i];
        let due = s.due();
        if due > 0 && !s.forgive_garbage {
            let dropped = s.drop_garbage(i, rules, due, out);
            out.send(i, GameMessage::Garbage { amount: dropped });
        } else {
            out.send(i, GameMessage::NoGarbage);
        }
        s.forgive_garbage = false;
        s.end_phase(rules);
        for (j, other) in self.seats.iter_mut().enumerate() {
            if j != i && other.active && other.remote() {
                other.wait_for_confirm += 1;
                other.latency.sent();
            }
        }
    }
}

impl SeatTick<'_> {
    /// `Player::waitGarbage`: a Remote Seat drops what its `g` says (`n` drops
    /// nothing), answers `d`, and moves on.
    fn wait_garbage(&mut self) {
        let (i, rules, out) = (self.i, self.rules, &mut *self.out);
        let s = &mut self.seats[i];
        let computed = s.latency.expected_drop(s.due(), s.forgive_garbage, 0);
        let mut receive = false;
        let check = |s: &mut Seat, received: GameMessage, out: &mut TickOutput| {
            let index = s.pop().expect("head");
            if received != computed && !s.catching_up() {
                let round_trip_margin = s.latency.margin(s.due(), s.forgive_garbage, &received);
                out.diagnose(
                    i,
                    Some(index),
                    Problem::Desync {
                        received,
                        computed: computed.clone(),
                        round_trip_margin,
                    },
                );
            }
        };
        if let Some(Head::NoGarbage) = s.head() {
            check(s, GameMessage::NoGarbage, out);
            receive = true;
        }
        if let Some(Head::Garbage(amount)) = s.head() {
            check(s, GameMessage::Garbage { amount }, out);
            if amount > 0 {
                s.drop_garbage(i, rules, amount, out);
            }
            receive = true;
        }
        if receive {
            s.unknown.garbage = false;
            s.forgive_garbage = false;
            s.latency.offset();
            out.send(i, GameMessage::Ack);
            s.end_phase(rules);
            if spectating_two(self.seats) {
                for (j, other) in self.seats.iter_mut().enumerate() {
                    if j != i && other.active {
                        other.latency.sent();
                    }
                }
            }
        }
    }
}

impl SeatTick<'_> {
    /// Legacy Rule `three-turn-confirm-stall`: a Local Seat ends its turn only
    /// while no Remote Seat is more than three drops behind. Until then every
    /// Seat's garbage animation stands still (`Game::m_stopChaining`).
    fn confirm_garbage(&mut self) {
        let i = self.i;
        let behind = self
            .seats
            .iter()
            .enumerate()
            .any(|(j, s)| j != i && s.wait_for_confirm > MAX_UNCONFIRMED);
        *self.stop_chaining = behind;
        if !behind {
            self.seats[i].end_phase(self.rules);
        }
    }
}

impl Seat {
    /// Legacy Rule `lose-check` (`Player::checkLoser`): a piece left in the
    /// spawn cell loses, or in the Fever Rule Sets the cell right of it
    /// too. A Local Seat says so
    /// with `l`; a Remote Seat waits for its peer's `l`.
    fn check_loser(&mut self, i: usize, rules: &Rules, end_phase: bool, out: &mut TickOutput) {
        let lose = self.field.is_puyo(SPAWN.0, SPAWN.1)
            || (rules.double_spawn && self.field.is_puyo(SPAWN.0 + 1, SPAWN.1));
        if !lose {
            if end_phase {
                self.end_phase(rules);
            }
        } else if self.remote() {
            self.phase = Phase::WaitLose;
        } else {
            self.set_lose(i, out);
            out.send(i, GameMessage::Lose);
        }
    }
}

impl SeatTick<'_> {
    /// `Player::waitLose`: one message a Tick is thrown away until `l` comes,
    /// which is answered with `o` to that peer alone.
    fn wait_lose(&mut self) {
        let (i, out) = (self.i, &mut *self.out);
        let s = &mut self.seats[i];
        let Some(head) = s.head() else {
            return;
        };
        let index = s.pop().expect("head");
        if let Head::Lose = head {
            s.set_lose(i, out);
            out.messages.push(Outbound {
                seat: i,
                to: Recipient::Peer(i),
                message: GameMessage::LoseAck,
            });
        } else {
            out.diagnose(i, Some(index), Problem::Discarded);
        }
    }
}

/// Seats in the middle of a chain don't check whether they won yet.
fn chaining(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::CreatePuyo
            | Phase::DropPuyo
            | Phase::FallPuyo
            | Phase::SearchChain
            | Phase::DestroyPuyo
            | Phase::Garbage
    )
}

impl SeatTick<'_> {
    /// `Player::loseGame`: the others check whether they won, and a Local
    /// Seat's loss becomes final once every other active Remote Seat confirmed
    /// it (at once offline, where there is none).
    fn lose_game(&mut self) {
        let (seats, i) = (&mut *self.seats, self.i);
        let others_check = |seats: &mut [Seat]| {
            for j in 0..seats.len() {
                if j != i && !chaining(seats[j].phase) {
                    check_winner(seats, j);
                }
            }
        };
        if seats[i].lose_win_timer == 0 {
            others_check(seats);
        }
        seats[i].lose_win_timer += 1;
        if seats[i].lose_win == LoseWin::LoseWait {
            // Only a Remote Seat's peer confirms. Offline every Seat is
            // Local (the player's and the CPUs'), so a loss is final at
            // once, as in Legacy's offline rule sets (`RuleSet::onLose`).
            let peers = seats
                .iter()
                .enumerate()
                .filter(|(j, s)| *j != i && s.active && s.remote());
            let unconfirmed = peers.filter(|(_, s)| !s.lose_confirm).count();
            if unconfirmed == 0 {
                seats[i].lose_win = LoseWin::Lost;
                others_check(seats);
            }
        }
    }
}

/// `Player::checkWinner`: the last active Seat not lost wins.
///
/// Legacy Rule `win-check`: a loss counts once it is final, a Local Seat's
/// when every other active Remote Seat has confirmed its `l` with `o` (at
/// once when there is none, offline), a Remote
/// Seat's as its `l` is taken. A Seat checks at its own CHECKALLCLEAR, and
/// whenever a loser's LOSEDROP handler runs (in the Tick after the loss, and
/// as it becomes final) unless the Seat is chaining. Winning puts the Seat in
/// WIN_IDLE, and its next own Tick makes it idle: a winner that plays before
/// the loser in the Tick order shows WIN_IDLE for one Tick.
fn check_winner(seats: &mut [Seat], j: usize) {
    let active = seats.iter().filter(|s| s.active).count();
    let losers = seats
        .iter()
        .enumerate()
        .filter(|(k, s)| *k != j && s.lose_win == LoseWin::Lost && s.active)
        .count();
    let s = &seats[j];
    let wins = s.lose_win == LoseWin::Playing && losers + 1 == active && losers != 0 && s.active;
    let alone = active == 1 && seats.len() > 1 && s.active;
    if wins || alone {
        let s = &mut seats[j];
        s.lose_win = LoseWin::Win;
        s.phase = Phase::WinIdle;
    }
}

impl Seat {
    /// A fever chain of `links` links, its type drawn from `type_rng` and
    /// its colours turned by a draw from the fever colour stream.
    ///
    /// Legacy Rule `fever-chain-type-collapse`: the type is drawn like a
    /// puyo colour (`getRandom` returns a `Piece`), so of Fever 15th's 12
    /// types a draw of 5 or more comes out as type 0: type 0 is drawn 8
    /// times in 12, types 1-4 once in 12 each, and types 5-11 never.
    fn draw_fever_chain(&mut self, rules: &Rules, from_pieces: bool, links: i32) -> String {
        let kind = if from_pieces {
            match &mut self.rng {
                PieceRng::Legacy(mt) => mt.color(rules.fever_chain_types),
                PieceRng::Classic(c) => c.next(4),
            }
        } else {
            self.fever_rng_chain.color(rules.fever_chain_types)
        };
        let offset = self.fever_rng_color.color(u32::from(self.colors));
        fever::fever_chain(kind as u32, self.colors, links, offset as u32)
    }

    /// `Player::checkFever`, after each turn outside fever. A full gauge
    /// starts the fever once it shows full, 45 Ticks after the last offset
    /// (an all clear meanwhile adds 2 links to the first fever chain and 5
    /// seconds).
    ///
    /// The Fever half of `all-clear-draw` (see [`Seat::all_clear_bonus`]):
    /// an all clear with the gauge not full drops a 4-link fever chain on the field, its type
    /// drawn from the piece stream (so every piece after it is one draw
    /// later) and its colours from the fever colour stream, and adds 5
    /// seconds of fever time; the Seat is forgiven its garbage this turn.
    fn check_fever(&mut self, i: usize, rules: &Rules, out: &mut TickOutput) {
        if self.gauge.count == FULL && !self.fever_mode {
            self.transition_timer = 0;
            self.idle_field.clear();
            if self.all_clear {
                self.all_clear = false;
                self.fever_chain += 2;
                if self.gauge.below_max() {
                    self.gauge.add_time(5 * 60);
                }
            }
        }
        if self.gauge.count == FULL && self.gauge.full() {
            self.fever_mode = true;
            self.fever_end = false;
            out.events.push(Event::FeverStarted { seat: i });
            self.end_phase(rules);
        } else if self.gauge.count != FULL {
            if self.all_clear {
                let chain = self.draw_fever_chain(rules, true, 4);
                self.field.drop_field(&chain);
                self.forgive_garbage = true;
                if self.gauge.below_max() {
                    self.gauge.add_time(5 * 60);
                }
            }
            self.end_phase(rules);
        }
    }

    /// `Player::startFever`: the field turns over to the fever field
    /// halfway through, with the fever garbage tray.
    ///
    /// Legacy Rule `fever-timings`: then fever's faster timings apply until
    /// the fever ends: a group pops 10 Ticks after it is found instead of
    /// 24, and its garbage animation takes 11 Ticks instead of 21.
    fn start_fever(&mut self, rules: &Rules) {
        if (50..150).contains(&self.transition_timer) {
            self.transition_timer += 3;
        }
        if self.transition_timer < 50 {
            self.transition_timer += 2;
        }
        if self.transition_timer > 150 {
            self.popped_chain = false;
            self.forgive_garbage = true;
            self.transition_timer = 150;
            self.pop_speed = 11;
            self.garbage_speed = 80;
            self.garbage_end = 800;
            self.bounce_end = 40;
            self.end_phase(rules);
        }
        if self.transition_timer == 101 {
            std::mem::swap(&mut self.field, &mut self.idle_field);
            self.active_tray = Tray::Fever;
        }
    }

    /// `Player::dropFeverChain`: the next fever chain falls onto the fever
    /// field, and no garbage falls this turn.
    fn drop_fever_chain(&mut self, rules: &Rules) {
        let chain = self.draw_fever_chain(rules, false, self.fever_chain);
        self.field.drop_field(&chain);
        self.fever_draws += 1;
        self.forgive_garbage = true;
        self.end_phase(rules);
    }

    /// `Player::checkEndFever`, after each turn in fever. A Local Seat whose
    /// fever time is up ends the fever and says `fe`, otherwise `fc`; a
    /// Remote Seat has heard which.
    ///
    /// Legacy Rule `fever-chain-length`: after a popped chain, the next
    /// fever chain is one link longer than the chain popped if that reached
    /// its length, the same if it fell one short, and one shorter (two if it
    /// fell more than two short) otherwise, within 3-15 links; a chain of 3
    /// or more adds 0.5 seconds per link past 2 while under 30 seconds. The
    /// field is then cleared.
    fn check_end_fever(&mut self, i: usize, rules: &Rules, out: &mut TickOutput) {
        if self.gauge.seconds == 0 && self.fever_mode && !self.remote() {
            self.fever_end = true;
            self.transition_timer = 0;
            if self.driver == Driver::Local {
                out.send(i, GameMessage::FeverEnd);
            }
            if rules.fever_death {
                self.check_loser(i, rules, false, out);
            }
        }
        if !self.fever_end && self.driver == Driver::Local {
            out.send(i, GameMessage::FeverContinue);
        }
        if self.popped_chain {
            let predicted = self.predicted_chain as i32;
            if predicted >= self.fever_chain {
                self.fever_chain = predicted + 1;
            } else if predicted != self.fever_chain - 1 {
                self.fever_chain -= if self.fever_chain - predicted > 2 {
                    2
                } else {
                    1
                };
            }
            if predicted > 2 && self.gauge.seconds != 0 && self.gauge.below_max() {
                self.gauge.add_time((predicted - 2) * 30);
            }
            if self.all_clear {
                self.all_clear = false;
                self.fever_chain += 2;
                if self.gauge.below_thirty() && self.gauge.seconds != 0 {
                    self.gauge.add_time(5 * 60);
                }
            }
            self.fever_chain = self.fever_chain.clamp(3, 15);
            if !self.fever_end {
                self.field.clear();
            }
        }
        // `EndlessFeverRuleSet::endPhase`: offline Endless Fever ends in a
        // loss when the time is up, unless the fever field already lost.
        if rules.timed_fever && self.gauge.seconds == 0 {
            if self.lose_win == LoseWin::Playing {
                self.set_lose(i, out);
            }
            return;
        }
        self.end_phase(rules);
    }

    /// `Player::checkEndFeverOnline`.
    ///
    /// Legacy Rule `fever-end-messages`: after each turn in fever a Remote
    /// Seat waits for its peer's `fe` (the fever ends) or `fc` (it goes on)
    /// at the head of its queue, and only then checks the fever chain as a
    /// Local Seat does, a Tick later. The message is checked against the
    /// Seat's own fever time, and applied either way.
    fn check_end_fever_online(&mut self, i: usize, rules: &Rules, out: &mut TickOutput) {
        let received = match self.head() {
            Some(Head::FeverEnd) => GameMessage::FeverEnd,
            Some(Head::FeverContinue) => GameMessage::FeverContinue,
            _ => return,
        };
        let index = self.pop().expect("head");
        let computed = if self.gauge.seconds == 0 {
            GameMessage::FeverEnd
        } else {
            GameMessage::FeverContinue
        };
        if received != computed && !self.catching_up() {
            out.diagnose(
                i,
                Some(index),
                Problem::Desync {
                    received: received.clone(),
                    computed,
                    round_trip_margin: None,
                },
            );
        }
        if received == GameMessage::FeverEnd {
            self.fever_end = true;
            self.transition_timer = 0;
            if rules.fever_death {
                self.check_loser(i, rules, false, out);
            }
        }
        self.end_phase(rules);
    }
}

impl SeatTick<'_> {
    /// `Player::endFever`: the field turns back to the normal one halfway
    /// through. The fever tray's garbage joins the normal tray, and every
    /// other Seat's attacks land there again. The gauge and fever time start
    /// over.
    fn end_fever(&mut self) {
        let (i, rules) = (self.i, self.rules);
        let s = &mut self.seats[i];
        if s.transition_timer < 100 {
            s.transition_timer += 3;
        } else {
            s.transition_timer = 100;
            s.pop_speed = rules.chain_pop_speed;
            s.garbage_speed = rules.garbage_speed;
            s.garbage_end = rules.garbage_end;
            s.bounce_end = rules.bounce_end;
            s.end_phase(rules);
        }
        if s.transition_timer != 51 {
            return;
        }
        s.fever_mode = false;
        std::mem::swap(&mut s.field, &mut s.idle_field);
        s.active_tray = Tray::Normal;
        let fever = std::mem::take(&mut s.trays[Tray::Fever as usize]);
        let normal = &mut s.trays[Tray::Normal as usize];
        normal.cq += fever.cq;
        normal.gq += fever.gq;
        normal.accumulator.extend(fever.accumulator);
        s.gauge.seconds = FEVER_SECONDS;
        s.unknown.fever_time = false;
        s.gauge.set_count(rules.initial_fever_count);
        self.out.events.push(Event::FeverEnded { seat: i });
        for (j, other) in self.seats.iter_mut().enumerate() {
            if j != i && other.targets.len() > i {
                other.targets[i] = Tray::Normal;
            }
        }
    }
}
