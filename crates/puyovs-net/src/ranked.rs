//! The ranked queue, as one ranked game window of the Legacy Client runs it
//! (`GameManager::createGame` / `rankedMatchmessageReceived` /
//! `gameDestroyed`, `Game::rankedMatch`).
//!
//! Entering sends `new|31|<0 Tsu, 1 Fever>`; while no Room is found the
//! queue asks again with `find|<rules>` every 15 s. On `match|…` both
//! players open the Room the server named and play a Series there, first
//! to the server's win count; the [`Room`](crate::Room) tells the server of
//! each Rematch (`accept`) and of this client's losses (`score`). On `end`
//! the Room closes, and 5 s later the player presses Start to ask for the
//! next Match. Leaving sends `quit`, which forfeits a Series in progress.
//!
//! Like the Room it is a plain state machine: feed it every handle
//! [`Event`], call [`RankedQueue::tick`] once per Tick, send its
//! [`Command`]s and read its [`RankedEvent`]s.

use crate::friendly::RoomRules;
use crate::handle::{Command, Event, RankedMatch, RankedReply, RankedRules};
use crate::room::RoomConfig;
use puyovs_core::game::RuleSetKind;

/// Ticks between requests for an opponent. Legacy means to ask every 5 s
/// after the first 15 s, but sets the timer back to 15 s in the same Tick
/// (`Game::rankedMatch`), so it asks every 15 s.
const FIND_INTERVAL: u32 = 15 * 60;
/// Ticks from `end` until Start can ask for the next Match.
const SERIES_OVER_TIME: u32 = 5 * 60;

/// Who queues, and what for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedConfig {
    pub rules: RankedRules,
    /// This client's server-assigned id ([`Event::LoggedIn`]).
    pub me: u32,
    /// This client's nickname, for the Room's description.
    pub name: String,
    /// The Character Slot to play.
    pub character: u8,
}

/// Where the queue stands (Legacy's `m_rankedState`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RankedState {
    /// In the queue, waiting for an opponent.
    Searching,
    /// Playing a Series in `channel`.
    Playing { channel: String },
    /// The Series ended; Start can be pressed shortly.
    SeriesOver,
    /// Waiting for Start to ask for the next Match.
    WaitingForStart,
    /// Out of the queue.
    Left,
}

/// Something the app shows about the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RankedEvent {
    /// No opponent yet ("Please wait while the server finds you an
    /// opponent...").
    Waiting,
    /// An opponent was found: open `room` (a [`Room`](crate::Room) with
    /// [`Room::new`](crate::Room::new)).
    Matched {
        opponent: RankedMatch,
        room: RoomConfig,
    },
    /// The server ended the Series.
    SeriesEnded,
    /// Press Start to find a new opponent.
    PressStart,
    /// This client's new rating.
    Rating { rating: String, deviation: String },
}

/// One player's ranked session.
#[derive(Debug)]
pub struct RankedQueue {
    config: RankedConfig,
    state: RankedState,
    timer: u32,
    commands: Vec<Command>,
    events: Vec<RankedEvent>,
}

impl RankedQueue {
    /// Enters the queue: the request is the first command.
    pub fn new(config: RankedConfig) -> Self {
        let commands = vec![Command::EnterRankedQueue(config.rules)];
        Self {
            config,
            state: RankedState::Searching,
            timer: FIND_INTERVAL,
            commands,
            events: Vec::new(),
        }
    }

    pub fn state(&self) -> RankedState {
        self.state.clone()
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn take_events(&mut self) -> Vec<RankedEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn handle(&mut self, event: &Event) {
        if self.state == RankedState::Left {
            return;
        }
        match event {
            Event::Ranked(RankedReply::Waiting) => self.events.push(RankedEvent::Waiting),
            Event::Ranked(RankedReply::Matched(found)) => self.matched(found),
            Event::Ranked(RankedReply::SeriesEnded) => {
                self.state = RankedState::SeriesOver;
                self.timer = SERIES_OVER_TIME;
                self.events.push(RankedEvent::SeriesEnded);
            }
            Event::Ranked(RankedReply::Rating { rating, deviation }) => {
                self.events.push(RankedEvent::Rating {
                    rating: rating.clone(),
                    deviation: deviation.clone(),
                });
            }
            Event::Disconnected { .. } => self.state = RankedState::Left,
            _ => {}
        }
    }

    fn matched(&mut self, found: &RankedMatch) {
        let rule_set = match self.config.rules {
            RankedRules::Tsu => RuleSetKind::Tsu,
            RankedRules::Fever => RuleSetKind::Fever,
        };
        let room = RoomConfig {
            description: format!("{} vs {}", self.config.name, found.opponent),
            character: self.config.character,
            ..RoomRules::new(rule_set, 2).room_config(
                found.channel.clone(),
                (found.first_to > 0).then_some(found.first_to),
                self.config.me,
            )
        };
        self.state = RankedState::Playing {
            channel: found.channel.clone(),
        };
        self.events.push(RankedEvent::Matched {
            opponent: found.clone(),
            room,
        });
    }

    /// One Tick.
    pub fn tick(&mut self) {
        self.timer = self.timer.saturating_sub(1);
        if self.timer > 0 {
            return;
        }
        match self.state {
            RankedState::Searching => {
                self.commands
                    .push(Command::FindRankedMatch(self.config.rules));
                self.timer = FIND_INTERVAL;
            }
            RankedState::SeriesOver => {
                self.state = RankedState::WaitingForStart;
                self.events.push(RankedEvent::PressStart);
            }
            _ => {}
        }
    }

    /// Start, pressed while waiting for it: asks for the next Match.
    /// Returns false, doing nothing, at any other time.
    pub fn start(&mut self) -> bool {
        if self.state != RankedState::WaitingForStart {
            return false;
        }
        self.commands
            .push(Command::EnterRankedQueue(self.config.rules));
        self.state = RankedState::Searching;
        self.timer = FIND_INTERVAL;
        true
    }

    /// Leaves the queue (`quit`). Leave the Room too: a Series in progress
    /// is lost.
    pub fn leave(&mut self) {
        if self.state == RankedState::Left {
            return;
        }
        self.commands.push(Command::RankedQuit);
        self.state = RankedState::Left;
    }
}
