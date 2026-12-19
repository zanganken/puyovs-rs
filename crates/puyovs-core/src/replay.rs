//! The `ReplayPlayer`: plays a recorded [`Replay`] through a [`Match`],
//! feeding each recorded message and Button edge at the Tick it was
//! recorded, and seeks by re-simulating from a cached [`Match`] clone.
//!
//! A Seat played on another client is a Remote Seat. The Seat of the player
//! who recorded the replay is a Replayed Seat, steered by its Button edges
//! and placed by its own recorded `p`.

use std::collections::BTreeMap;
use std::fmt;

use crate::game::{
    Buttons, ColourCount, Driver, Match, MatchSetup, MatchView, RoomOptions, RuleSetKind, Rules,
    SeatSetup, TickInput, TickOutput,
};
use crate::message::GameMessage;
use crate::rvs::{ControllerEdge, PlayerRecord, Replay};

/// Ticks between cached `Match` clones.
const CACHE_EVERY: u32 = 600;

/// Legacy's `RecordState::REPLAYING` feed skips the fever colour menu.
pub(crate) fn fed(message: &GameMessage) -> bool {
    !matches!(
        message,
        GameMessage::SpiceSelect { .. } | GameMessage::ColourSelect { .. }
    )
}

/// What the `ReplayPlayer` cannot play yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsupported {
    /// A Rule Set other than online Tsu, Fever and Fever 15th (the `.rvs`
    /// rules number).
    RuleSet(i32),
    /// A Seat played by a CPU.
    Seat(usize),
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuleSet(r) => write!(f, "rule set {r} is not supported yet"),
            Self::Seat(s) => write!(f, "seat {} is not a human or online seat", s + 1),
        }
    }
}

impl std::error::Error for Unsupported {}

/// The `.rvs` rules numbers of Legacy's online Rule Sets.
const TSU_ONLINE: i32 = 5;
const FEVER_ONLINE: i32 = 6;
const FEVER15_ONLINE: i32 = 7;
const ENDLESSFEVERVS_ONLINE: i32 = 8;
/// The `.rvs` player type of the recording player's own Seat.
const HUMAN: u8 = 0;
/// The `.rvs` player type of a Seat played on another client.
const ONLINE: u8 = 2;

/// The `MatchSetup` a replay was played with.
pub fn setup(replay: &Replay) -> Result<MatchSetup, Unsupported> {
    let r = &replay.rules;
    let rule_set = match r.rule_set {
        TSU_ONLINE => RuleSetKind::Tsu,
        FEVER_ONLINE => RuleSetKind::Fever,
        FEVER15_ONLINE => RuleSetKind::Fever15,
        ENDLESSFEVERVS_ONLINE => RuleSetKind::EndlessFeverVs,
        other => return Err(Unsupported::RuleSet(other)),
    };
    let seats = replay
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if p.active == 0 {
                return Ok(SeatSetup::empty());
            }
            let driver = match p.player_type {
                HUMAN => Driver::Replayed,
                ONLINE => Driver::Remote,
                _ => return Err(Unsupported::Seat(i)),
            };
            let seat = SeatSetup {
                character: p.character,
                colors: p.colors,
                handicap: 0,
                peer_id: p.online_id as u32,
                driver,
                active: true,
                previous_turns: 0,
            };
            // The colour pick is made before the first Tick; Legacy's
            // replay feed skips the `c|` it was recorded with, so it is
            // read here instead.
            Ok(match picked_colours(p) {
                Some(index) => seat.pick_colours(index),
                None => seat,
            })
        })
        .collect::<Result<_, _>>()?;
    let mut setup = MatchSetup {
        rule_set,
        options: RoomOptions {
            target_point: r.target_point,
            margin_time: r.margin_time,
            required_chain: r.required_chain,
            puyo_to_clear: r.puyo_to_clear,
            quick_drop: r.quick_drop != 0,
            // The header has no colours option: each Seat's own colours
            // stand.
            colour_count: ColourCount::PlayersChoose,
            fever_power: r.fever_power,
            initial_fever_count: r.initial_fever_count,
        },
        seed: replay.seed,
        seats,
    };
    // Only a drop pattern makes the opening depend on the turn count.
    if Rules::resolve(rule_set, &setup.options).drop_pattern {
        infer_previous_turns(&mut setup, replay);
    }
    Ok(setup)
}

/// Each Seat's turn count from the previous Match of the Series, which a
/// replay does not hold but which deals its opening pieces (Legacy Rule
/// `stale-opening-turns`): the first count from 0 to 15 (only its
/// remainder by 16 matters) whose opening pairs are the colours of the
/// Seat's first recorded placements. 0 when none fits.
fn infer_previous_turns(setup: &mut MatchSetup, replay: &Replay) {
    for (i, p) in replay.players.iter().enumerate() {
        let recorded: Vec<(i32, i32)> = p
            .messages
            .iter()
            .filter_map(|m| match &m.message {
                GameMessage::Place(p) => Some((p.color1, p.color2)),
                _ => None,
            })
            .take(3)
            .collect();
        if recorded.is_empty() || !setup.seats[i].active {
            continue;
        }
        let fits = |turns: u32| {
            let mut trial = setup.clone();
            trial.seats[i].previous_turns = turns;
            let m = Match::new(trial);
            let dealt = m.view().seat(i).next_pairs();
            recorded
                .iter()
                .zip(dealt)
                .all(|(&(c1, c2), (d1, d2))| c1 == d1 as i32 && c2 == d2 as i32)
        };
        if let Some(turns) = (0..16).find(|&t| fits(t)) {
            setup.seats[i].previous_turns = turns;
        }
    }
}

/// The last colour pick recorded for a Seat played on another client.
fn picked_colours(p: &PlayerRecord) -> Option<i32> {
    p.messages.iter().rev().find_map(|m| match m.message {
        GameMessage::ColourSelect { index } => Some(index),
        _ => None,
    })
}

/// Plays a replay one Tick at a time, and seeks.
#[derive(Debug, Clone)]
pub struct ReplayPlayer {
    current: Match,
    /// Messages by the Tick they were received, in recorded order.
    messages: BTreeMap<u32, Vec<(usize, GameMessage)>>,
    /// Per Seat, the Buttons held from each Tick where they change.
    held: Vec<BTreeMap<u32, Buttons>>,
    /// `cache[k]` is the Match at Tick `k * CACHE_EVERY`.
    cache: Vec<Match>,
}

impl ReplayPlayer {
    pub fn new(replay: &Replay) -> Result<Self, Unsupported> {
        let current = Match::new(setup(replay)?);
        let mut messages: BTreeMap<u32, Vec<(usize, GameMessage)>> = BTreeMap::new();
        for (seat, p) in replay.players.iter().enumerate() {
            for m in p.messages.iter().filter(|m| fed(&m.message)) {
                let tick = m.tick.max(0) as u32;
                messages
                    .entry(tick)
                    .or_default()
                    .push((seat, m.message.clone()));
            }
        }
        // Legacy feeds Seat by Seat within a Tick.
        for list in messages.values_mut() {
            list.sort_by_key(|(seat, _)| *seat);
        }
        let held = replay.players.iter().map(|p| held(&p.edges)).collect();
        Ok(Self {
            cache: vec![current.clone()],
            current,
            messages,
            held,
        })
    }

    /// The Match as it stands.
    pub fn current(&self) -> &Match {
        &self.current
    }

    pub fn view(&self) -> MatchView<'_> {
        self.current.view()
    }

    /// Plays one Tick, with the messages recorded for it.
    pub fn tick(&mut self) -> TickOutput {
        let t = self.current.view().tick();
        let mut input = TickInput::new();
        for (seat, changes) in self.held.iter().enumerate() {
            if let Some((_, &buttons)) = changes.range(..=t).next_back() {
                input = input.hold(seat, buttons);
            }
        }
        for (seat, m) in self.messages.get(&t).into_iter().flatten() {
            input = input.receive(*seat, m.clone());
        }
        let out = self.current.tick(input);
        let t = self.current.view().tick();
        if t.is_multiple_of(CACHE_EVERY) && self.cache.len() as u32 == t / CACHE_EVERY {
            self.cache.push(self.current.clone());
        }
        out
    }

    /// Moves to Tick `tick`, back from the nearest cached clone or forward
    /// by playing.
    pub fn seek(&mut self, tick: u32) {
        if tick < self.current.view().tick() {
            let k = ((tick / CACHE_EVERY) as usize).min(self.cache.len() - 1);
            self.current = self.cache[k].clone();
        }
        while self.current.view().tick() < tick {
            self.tick();
        }
    }
}

/// The Buttons held from each Tick where a recorded edge changes them.
/// Codes pair up as press and release of Up, Down, Left, Right, A and B
/// (`Controller::record`); an unknown code changes nothing.
fn held(edges: &[ControllerEdge]) -> BTreeMap<u32, Buttons> {
    const BUTTONS: [Buttons; 6] = [
        Buttons::UP,
        Buttons::DOWN,
        Buttons::LEFT,
        Buttons::RIGHT,
        Buttons::A,
        Buttons::B,
    ];
    let mut held = Buttons::NONE;
    let mut changes = BTreeMap::new();
    for e in edges {
        let Some(&button) = BUTTONS.get(usize::from(e.code / 2)) else {
            continue;
        };
        held = if e.code % 2 == 0 {
            held | button
        } else {
            held.without(button)
        };
        changes.insert(e.tick.max(0) as u32, held);
    }
    changes
}
