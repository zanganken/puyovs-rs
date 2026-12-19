//! One Seat's explicit Phase state machine (`Puyolib/Player.cpp`), and the
//! couplings between Seats within a Tick: garbage sent, offset and dropped,
//! the confirm stall, and losing and winning.
//!
//! Handlers that touch other Seats take the whole `&mut [Seat]` and an
//! index, as Legacy's `Player` reaches into `m_currentGame->m_players`.

use std::collections::VecDeque;

use super::field::Field;
use super::piece::{Controls, Piece, SPAWN};
use super::rng::{ClassicPuyoRng, NuisanceBag};
use super::rules::Rules;
use super::{
    Color, Driver, Event, Incoming, Outbound, Phase, PoppedGroup, Problem, PuyoKind, Recipient,
    RoundTripMargin, SeatSetup, TickOutput,
};
use crate::legacy_float;
use crate::message::{GameMessage, Move, Place};

/// Ticks of the ready-go countdown before the first piece.
const GET_READY_TICKS: i32 = 120;
/// Legacy Rule `garbage-drop-cap`: at most 30 garbage puyos (5 rows) fall
/// in one drop, whatever is queued or announced.
const MAX_DROP: i32 = 30;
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
    /// Legacy `m_nextList`: colours in pairs, the next piece first.
    pub(crate) next: VecDeque<Color>,
    rng: ClassicPuyoRng,
    nuisance: NuisanceBag,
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
    pub(crate) all_clear: bool,
    create_puyo: bool,
    destroy_timer: i32,
    /// In tenths, like the garbage speed.
    garbage_timer: i32,
    eq: i32,
    bonus_eq: bool,
    divider: i32,
    attack_state: AttackState,
    has_moved: bool,
    forgive_garbage: bool,
    pub(crate) garbage: GarbageCounter,
    /// This Remote Seat's drops not yet confirmed with `d`.
    wait_for_confirm: i32,
    /// This Remote Seat's peer latency, as far as it can be seen.
    latency: Latency,
    /// This Remote Seat's peer confirmed a Local Seat's loss with `o`.
    lose_confirm: bool,
    pub(crate) lose_win: LoseWin,
    lose_win_timer: i32,
    pub(crate) inbox: Inbox,
    /// Rebuilt from a `spectate|` snapshot and not yet confirmed by the
    /// Seat's next placement or garbage message.
    pub(crate) catching_up: bool,
    /// Rebuilt from a snapshot, which has no score, and no `p` has given
    /// one since.
    pub(crate) score_unknown: bool,
}

impl Seat {
    /// `Player::reset`: field cleared, values initialised, next list drawn,
    /// and Phase GETREADY for an active Seat. An inactive slot stays IDLE.
    pub(crate) fn new(rules: &Rules, seed: u32, setup: &SeatSetup) -> Self {
        let colors = rules.fixed_colors.unwrap_or(setup.colors).clamp(3, 5);
        let mut seat = Self {
            driver: setup.driver,
            active: setup.active,
            phase: if setup.active {
                Phase::GetReady
            } else {
                Phase::Idle
            },
            field: Field::new(),
            piece: Piece::new(),
            controls: Controls::default(),
            next: VecDeque::new(),
            rng: ClassicPuyoRng::new(seed),
            nuisance: NuisanceBag::new(seed.wrapping_add(setup.peer_id)),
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
            all_clear: false,
            create_puyo: false,
            destroy_timer: 0,
            garbage_timer: 0,
            eq: 0,
            bonus_eq: false,
            divider: 2,
            attack_state: AttackState::None,
            has_moved: false,
            forgive_garbage: false,
            garbage: GarbageCounter::default(),
            wait_for_confirm: 0,
            latency: Latency::default(),
            lose_confirm: false,
            lose_win: LoseWin::Playing,
            lose_win_timer: 0,
            inbox: Inbox::default(),
            catching_up: false,
            score_unknown: false,
        };
        if rules.fixed_colors.is_none() {
            seat.garbage.gq = setup.handicap.max(0);
        }
        // `initNextList`: two 3-colour pairs, then one of the Seat's colours.
        seat.add_pair(3);
        seat.add_pair(3);
        seat.add_pair(colors);
        seat
    }

    fn remote(&self) -> bool {
        self.driver == Driver::Remote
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

    /// Legacy `getGarbageSum` (one garbage tray until the Fever Rule Sets).
    fn garbage_sum(&self) -> i32 {
        self.garbage.cq + self.garbage.gq
    }

    /// Legacy `getAttackSum`: attack not yet offset by own garbage.
    fn attack_sum(&self) -> i32 {
        (self.eq - self.garbage_sum().max(0)).max(0)
    }

    fn add_pair(&mut self, colors: u8) {
        let c1 = self.rng.next(colors);
        let c2 = self.rng.next(colors);
        self.next.push_back(c1);
        self.next.push_back(c2);
    }

    fn end_phase(&mut self, rules: &Rules) {
        let next = rules.next_phase(self.phase, self.found_chain, self.remote());
        match next {
            Phase::CreatePuyo => self.create_puyo = true,
            Phase::DestroyPuyo => self.destroy_timer = 1,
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
        self.add_pair(self.colors);
        if self.next.len() > 6 {
            self.next.pop_front();
            self.next.pop_front();
        }
        self.piece.prepare(c1, c2);
        if self.remote() {
            self.controls.release();
        }
        self.score_at_prepare = self.score;
        self.end_phase(rules);
        self.create_puyo = false;
        self.forgive_garbage = false;
    }

    /// `MovePuyo::move`. A Local Seat steers with its Buttons. A Remote Seat
    /// shows the head `m`, drops a head `q`, falls on its own, and leaves
    /// MOVE when a `p` reaches the head.
    fn move_piece(&mut self, seat: usize, rules: &Rules, out: &mut TickOutput) {
        let moving = self.phase == Phase::Move;
        if !self.remote() {
            let moved = self
                .piece
                .tick(&self.field, &mut self.controls, moving, rules.quick_drop);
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
        self.piece
            .tick(&self.field, &mut Controls::default(), moving, false);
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
        let mut bonus = rules.chain_bonus(self.chain) + rules.color_bonus(distinct) + link_bonus;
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
        if self.chain > 0 && self.all_clear {
            self.current_score += self.all_clear_bonus();
        }
        if self.found_chain {
            out.events.push(Event::Popped {
                seat,
                chain: self.chain,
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
    /// stream, so the coming pieces are the same as without it.
    fn all_clear_bonus(&mut self) -> i32 {
        self.all_clear = false;
        30 * self.target_point
    }

    fn destroy_puyos(&mut self, seats: usize, rules: &Rules) {
        self.destroy_timer += 1;
        if self.destroy_timer != rules.chain_pop_speed {
            return;
        }
        if self.chain as i32 >= rules.required_chain {
            let div = if seats > 1 { self.divider.max(2) } else { 2 };
            let units = self.current_score / self.target_point;
            self.eq = legacy_float::attack(units, div);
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
    /// the bag. `ready` loses what fell, so it can go below 0 for a Remote
    /// Seat that drops more than this client expected.
    fn drop_garbage(&mut self, seat: usize, amount: i32, out: &mut TickOutput) -> i32 {
        let dropped = amount.min(MAX_DROP);
        self.nuisance.reset();
        for i in 0..dropped {
            let x = self.nuisance.next();
            self.field
                .drop_garbage_puyo(x, i / super::BOARD_WIDTH as i32);
        }
        self.garbage.gq -= dropped;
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

/// Legacy Rule `phase-tick-order`: `Player::play`. Every handler whose
/// Phase is current runs, in Legacy's code order, so a Phase ended by an
/// earlier handler can run its own handler in the same Tick, while one
/// whose handler comes earlier in the order waits for the next Tick.
pub(crate) fn play(
    seats: &mut [Seat],
    i: usize,
    rules: &Rules,
    stop_chaining: &mut bool,
    out: &mut TickOutput,
) {
    let n = seats.len();
    let s = &mut seats[i];
    // `processMessage`: a head `fo` is taken whatever the Phase.
    if s.remote() && matches!(s.head(), Some(Head::FeverOffset)) {
        // `TsuOnlineRuleSet::onOffset`.
        s.forgive_garbage = false;
        s.latency.offset();
        s.pop();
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
    s.move_piece(i, rules, out);
    if s.phase == Phase::Move {
        s.has_moved = true;
    }
    if s.phase == Phase::CreatePuyo {
        create_puyo(seats, i, rules, out);
        let s = &mut seats[i];
        s.chain = 0;
        s.predicted_chain = 0;
        if rules.margin_time >= 0 {
            s.target_point = rules.target_at(s.margin_timer);
        }
    }
    let s = &mut seats[i];
    if s.phase == Phase::DropPuyo {
        s.field.drop_puyos();
        s.end_phase(rules);
    }
    s.field.fall(rules.delayed_fall);
    s.field.bounce(rules.bounce_end, rules.bounce_speed);
    if matches!(s.phase, Phase::FallPuyo | Phase::FallGarbage) && s.field.is_settled() {
        s.end_phase(rules);
    }
    if s.phase == Phase::SearchChain {
        s.search_chain(i, rules, out);
    }
    if s.phase == Phase::DestroyPuyo {
        s.destroy_puyos(n, rules);
    }
    if seats[i].phase == Phase::Garbage && !*stop_chaining {
        garbage_phase(seats, i, rules, out);
    }
    if seats[i].attack_state == AttackState::CounterAttack {
        counter_garbage(seats, i, rules, out);
    }
    if seats[i].phase == Phase::CheckAllClear {
        check_winner(seats, i);
        let s = &mut seats[i];
        if s.field.count() == 0 {
            s.all_clear = true;
            out.events.push(Event::AllClear { seat: i });
        }
        s.end_phase(rules);
    }
    if seats[i].phase == Phase::DropGarbage {
        drop_garbage_local(seats, i, rules, out);
    }
    if seats[i].phase == Phase::CheckLoser {
        check_loser(seats, i, rules, out);
    }
    if seats[i].phase == Phase::WaitGarbage {
        wait_garbage(seats, i, rules, out);
    }
    if seats[i].phase == Phase::WaitConfirmGarbage {
        confirm_garbage(seats, i, rules, stop_chaining);
    }
    if seats[i].phase == Phase::LoseDrop {
        lose_game(seats, i);
    }
    if seats[i].phase == Phase::WaitLose {
        wait_lose(seats, i, out);
    }
    let s = &mut seats[i];
    if s.lose_win == LoseWin::Win {
        s.phase = Phase::Idle;
    }
}

/// `Field::createPuyo`. A Local Seat sends its `p` once the rotation
/// animation has finished; a Remote Seat takes the `p` at the head of its
/// queue. Either way the piece goes on the field.
fn create_puyo(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    let active = seats.iter().filter(|s| s.playing()).count() as i32;
    let s = &mut seats[i];
    if !s.create_puyo {
        return;
    }
    let cells = if s.placed_by_message() {
        let Some(Head::Place(scanned)) = s.head() else {
            return;
        };
        s.divider = active.max(2);
        let index = s.pop().expect("head");
        let cells = receive_placement(s, i, index, &scanned, out);
        s.catching_up = false;
        cells
    } else {
        if s.piece.rotate_counter != 0 || s.piece.flip_counter != 0 {
            return;
        }
        s.divider = active.max(2);
        out.send(i, GameMessage::Place(s.placement()));
        s.piece.cells().map(|((x, y), c)| (x, y, Some(c))).to_vec()
    };
    for (x, y, color) in cells {
        if let Some(color) = color {
            s.field.add(x, y, PuyoKind::Color(color));
        }
    }
    if s.garbage.gq <= 0 {
        s.forgive_garbage = true;
    }
    if s.remote() {
        s.latency.placed();
    }
    s.end_phase(rules);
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
        score_val: if s.score_unknown {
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
    if computed != received && !s.catching_up {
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
    s.score_unknown = false;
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
    let cells = vec![
        (
            received.positions[0].0,
            received.positions[0].1,
            color(received.color1),
        ),
        (
            received.positions[1].0,
            received.positions[1].1,
            color(received.color2),
        ),
    ];
    let legal = cells.iter().all(|&(x, y, c)| {
        c.is_some()
            && (0..super::BOARD_WIDTH as i32).contains(&x)
            && (0..super::BOARD_HEIGHT as i32).contains(&y)
            && !s.field.is_puyo(x, y)
    }) && cells[0].0.abs_diff(cells[1].0) + cells[0].1.abs_diff(cells[1].1) == 1;
    if !legal {
        out.diagnose(
            seat,
            Some(index),
            Problem::Illegal {
                message: GameMessage::Place(received),
                reason: "the pair is not two adjacent free cells on the board in puyo colours",
            },
        );
    }
    cells
}

/// `Player::startGarbage`: on a link's first garbage Tick, decide whether
/// it attacks, offsets, or offsets and counters, from the Seat's own garbage
/// plus every other Seat's attack still in flight (DEF).
fn start_garbage(seats: &mut [Seat], i: usize, out: &mut TickOutput) {
    seats[i].garbage_timer = 0;
    let total_eq: i32 = seats
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, s)| s.attack_sum())
        .sum();
    let s = &mut seats[i];
    let def = s.garbage_sum() + total_eq;
    if def <= 0 && s.eq > 0 {
        s.attack_state = AttackState::Attack;
        for j in 0..seats.len() {
            if j == i {
                continue;
            }
            let s = &mut seats[i];
            if s.garbage.gq < 0 {
                s.eq -= s.garbage.gq;
                s.garbage.gq = 0;
            }
            add_attacker(&mut seats[j].garbage, i);
        }
        let s = &seats[i];
        out.events.push(Event::AttackSent {
            seat: i,
            chain: s.chain,
            amount: s.eq,
        });
    } else if def > 0 {
        if def - s.eq >= 0 {
            s.attack_state = AttackState::Defend;
            for j in 0..seats.len() {
                if j != i {
                    remove_attacker(&mut seats[j].garbage, i);
                    check_any_attacker(seats, j);
                }
            }
        } else {
            s.attack_state = AttackState::CounterDefend;
        }
    } else {
        s.attack_state = AttackState::None;
    }
}

fn add_attacker(target: &mut GarbageCounter, attacker: usize) {
    if !target.accumulator.contains(&attacker) {
        target.accumulator.push(attacker);
    }
}

fn remove_attacker(target: &mut GarbageCounter, attacker: usize) {
    target.accumulator.retain(|&a| a != attacker);
}

/// `Player::checkAnyAttacker`: attackers that lost or left stop counting;
/// once no chain still feeds Seat `j`'s garbage, what is in flight is due.
fn check_any_attacker(seats: &mut [Seat], j: usize) {
    let gone: Vec<usize> = seats[j]
        .garbage
        .accumulator
        .iter()
        .copied()
        .filter(|&a| !seats[a].playing())
        .collect();
    let g = &mut seats[j].garbage;
    for a in gone {
        remove_attacker(g, a);
    }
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

/// `Player::garbagePhase`: the garbage animation of a link, 21 Ticks in
/// Tsu. Skipped entirely while the confirm stall holds.
fn garbage_phase(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    if seats[i].garbage_timer == 0 {
        seats[i].has_moved = false;
        start_garbage(seats, i, out);
    }
    seats[i].garbage_timer += rules.garbage_speed;
    if seats[i].garbage_timer > rules.garbage_end {
        end_garbage(seats, i, out);
        let s = &mut seats[i];
        s.garbage_timer = 0;
        s.end_phase(rules);
    }
}

/// `Player::counterGarbage`: a counter-attack's own animation, run outside
/// the GARBAGE Phase (and, as in Legacy, on top of it when both run).
fn counter_garbage(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    seats[i].garbage_timer += rules.garbage_speed;
    if seats[i].garbage_timer > rules.garbage_end {
        end_garbage(seats, i, out);
        seats[i].garbage_timer = 0;
    }
}

/// `Player::endGarbage`: the attack lands in every other Seat's garbage in
/// flight, or the defence takes the attack off the Seat's own garbage and
/// may turn into a counter-attack.
fn end_garbage(seats: &mut [Seat], i: usize, out: &mut TickOutput) {
    let s = &mut seats[i];
    if matches!(
        s.attack_state,
        AttackState::Attack | AttackState::CounterAttack
    ) && s.garbage_sum() > 0
        && s.garbage.gq > 0
    {
        // Garbage arrived during the attack after all: defend first.
        s.garbage.gq -= s.eq;
        if s.garbage_sum() >= 0 {
            s.eq = 0;
            s.attack_state = AttackState::None;
        } else {
            s.eq = -s.garbage_sum();
            s.garbage.gq = 0;
            s.garbage.cq = 0;
        }
    }

    if matches!(
        seats[i].attack_state,
        AttackState::Attack | AttackState::CounterAttack
    ) {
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
            seats[j].garbage.cq += eq;
            if finished {
                remove_attacker(&mut seats[j].garbage, i);
                check_any_attacker(seats, j);
            }
        }
        seats[i].attack_state = AttackState::None;
    }

    let s = &mut seats[i];
    if matches!(
        s.attack_state,
        AttackState::Defend | AttackState::CounterDefend
    ) {
        s.garbage.gq -= s.eq;
        if !s.remote() {
            // `TsuOnlineRuleSet::onOffset`, and `fo` for the peers.
            s.forgive_garbage = false;
            out.send(i, GameMessage::FeverOffset);
        }
        s.attack_state = AttackState::CounterDefend;
    }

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
                    s.garbage.gq = 0;
                    s.garbage.cq = 0;
                }
                add_attacker(&mut seats[j].garbage, i);
            }
        }
    }

    let s = &mut seats[i];
    if s.attack_state != AttackState::CounterAttack {
        s.eq = 0;
    }
}

/// `Field::dropGarbage` for a Local Seat: the garbage due falls unless the
/// Seat is forgiven this turn, and the peers hear `g` or `n`. Each Remote
/// Seat still playing must then confirm the drop with `d`.
fn drop_garbage_local(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    let s = &mut seats[i];
    let due = s.garbage.gq;
    if due > 0 && !s.forgive_garbage {
        let dropped = s.drop_garbage(i, due, out);
        out.send(i, GameMessage::Garbage { amount: dropped });
    } else {
        out.send(i, GameMessage::NoGarbage);
    }
    s.forgive_garbage = false;
    s.end_phase(rules);
    for (j, other) in seats.iter_mut().enumerate() {
        if j != i && other.active && other.remote() {
            other.wait_for_confirm += 1;
            other.latency.sent();
        }
    }
}

/// `Player::waitGarbage`: a Remote Seat drops what its `g` says (`n` drops
/// nothing), answers `d`, and moves on.
fn wait_garbage(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    let s = &mut seats[i];
    let computed = s.latency.expected_drop(s.garbage.gq, s.forgive_garbage, 0);
    let mut receive = false;
    let check = |s: &mut Seat, received: GameMessage, out: &mut TickOutput| {
        let index = s.pop().expect("head");
        if received != computed && !s.catching_up {
            let round_trip_margin = s.latency.margin(s.garbage.gq, s.forgive_garbage, &received);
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
            s.drop_garbage(i, amount, out);
        }
        receive = true;
    }
    if receive {
        s.catching_up = false;
        s.forgive_garbage = false;
        s.latency.offset();
        out.send(i, GameMessage::Ack);
        s.end_phase(rules);
        if spectating_two(seats) {
            for (j, other) in seats.iter_mut().enumerate() {
                if j != i && other.active {
                    other.latency.sent();
                }
            }
        }
    }
}

/// Legacy Rule `three-turn-confirm-stall`: a Local Seat ends its turn only
/// while no Remote Seat is more than three drops behind. Until then every
/// Seat's garbage animation stands still (`Game::m_stopChaining`).
fn confirm_garbage(seats: &mut [Seat], i: usize, rules: &Rules, stop_chaining: &mut bool) {
    let behind = seats
        .iter()
        .enumerate()
        .any(|(j, s)| j != i && s.wait_for_confirm > MAX_UNCONFIRMED);
    *stop_chaining = behind;
    if !behind {
        seats[i].end_phase(rules);
    }
}

/// `Player::checkLoser`: a piece left in the spawn cell loses. A Local Seat
/// says so with `l`; a Remote Seat waits for its peer's `l`.
fn check_loser(seats: &mut [Seat], i: usize, rules: &Rules, out: &mut TickOutput) {
    let s = &mut seats[i];
    if !s.field.is_puyo(SPAWN.0, SPAWN.1) {
        s.end_phase(rules);
    } else if s.remote() {
        s.phase = Phase::WaitLose;
    } else {
        s.set_lose(i, out);
        out.send(i, GameMessage::Lose);
    }
}

/// `Player::waitLose`: one message a Tick is thrown away until `l` comes,
/// which is answered with `o` to that peer alone.
fn wait_lose(seats: &mut [Seat], i: usize, out: &mut TickOutput) {
    let s = &mut seats[i];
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

/// `Player::loseGame`: the others check whether they won, and a Local
/// Seat's loss becomes final once every other active Seat confirmed it.
fn lose_game(seats: &mut [Seat], i: usize) {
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
        let active = seats.iter().filter(|s| s.active).count();
        let confirmed = seats
            .iter()
            .enumerate()
            .filter(|(j, s)| *j != i && s.active && s.lose_confirm)
            .count();
        if confirmed + 1 == active {
            seats[i].lose_win = LoseWin::Lost;
            others_check(seats);
        }
    }
}

/// `Player::checkWinner`: the last active Seat not lost wins.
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
