//! The Room: one Series of Matches in a server channel, as the Legacy Client
//! plays it (`Client/gamemanager.cpp`, `Puyolib/Game.cpp`, `Puyolib/Menu.cpp`,
//! the online parts of `Puyolib/Player.cpp`).
//!
//! A [`Room`] is a plain state machine with no thread of its own. The app
//! feeds it every [`Event`] from the [`NetHandle`](crate::NetHandle), calls
//! [`Room::tick`] once per Tick with the Buttons the Local Seat's player
//! holds, and sends the [`Command`]s it hands back. The Room binds Seats from
//! status bytes, exchanges `select`/`choice`/`rematch`/`update`/`spectate`,
//! agrees the seed, runs the colour pick, builds each Match's [`MatchSetup`],
//! owns the [`Match`] and carries its [`GameMessage`]s, and keeps the Series
//! win counts.
//!
//! Game messages go to and from the Match as they are: the Room adds no gate
//! of its own (the core already leaves `m` out in Rooms of more than 10
//! Seats, and treats peers' `m` and `q` as cosmetic).

use std::collections::VecDeque;
use std::hash::BuildHasher;

use puyovs_core::game::{
    Buttons, ColorCount, Match, MatchSetup, PreGame, Recipient, RoomOptions, RuleSetKind,
    SeatSetup, SeedProposal, TickInput, TickOutput, agreed_seed, pregame_snapshot,
};
use puyovs_core::message::{GameMessage, SpectateState};

use crate::friendly::{RoomRules, room_description};
use crate::handle::{Command, Event, RankedReply};
use crate::packet::ChannelPeer;
use crate::subchannel::channel::GAME;
use crate::version::ChannelKind;

/// Channel status bytes (`PVS_Channel`): 0 joined, 1 player, 2 Spectator.
const STATUS_WAITING: u8 = 0;
const STATUS_PLAYER: u8 = 1;
const STATUS_SPECTATOR: u8 = 2;

/// Ticks between the end of a Match and the menu between points
/// (`Game::checkEnd`, `m_timerEndMatch == 120`).
const END_MATCH_DELAY: u32 = 120;
/// The countdown before Rematch presses itself in Rooms of more than two
/// Seats (`Game::playGame`, `m_choiceTimer = 30 * 60`).
const CHOICE_TIME: i32 = 30 * 60;
/// The same countdown in a ranked Room, which runs whenever two players
/// are seated (`m_choiceTimer = 5 * 60`).
const RANKED_CHOICE_TIME: i32 = 5 * 60;
/// The colour pick's countdown (`m_colorTimer = 10 * 60`); the pick made
/// by itself when it reaches 1.
const COLOR_TIME: u32 = 10 * 60;
/// Ticks from the last colour pick to the Match's start: the picked menu
/// fades from `m_colorMenuTimer = -50` to `-2` (`Player::chooseColor`).
const COLOR_FADE: u32 = 48;
/// Frames of a colour pick before its menu sets the colours by itself
/// (`m_colorMenuTimer == 25`, the oracle's 24th `playGame`).
const MENU_FRAMES: u32 = 24;
/// The colour menu's highlighted entry before any move (`m_spiceSelect`).
const DEFAULT_COLOR_PICK: i32 = 2;
/// `getRandom(1000000)`: seeds are proposed below this.
const SEED_RANGE: u64 = 1_000_000;
/// `getRandom(100000)`: the next-list seed Legacy's Game draws for itself
/// when it is created (`Game::initGame`).
const PREGAME_SEED_RANGE: u64 = 100_000;

/// How to set up a [`Room`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomConfig {
    /// The channel's full wire name (see [`ChannelKind`](crate::version::ChannelKind)).
    pub channel: String,
    /// The channel description used if this client creates the channel.
    pub description: String,
    pub rule_set: RuleSetKind,
    pub options: RoomOptions,
    /// How many Seats the Room has (`Nplayers`).
    pub seats: usize,
    /// Join as a Spectator rather than take a Seat.
    pub spectate: bool,
    /// The Character Slot this client plays until it chooses another.
    pub character: u8,
    /// The win count that ends the Series, if any.
    pub first_to: Option<u32>,
    /// This client's server-assigned id ([`Event::LoggedIn`]).
    pub me: u32,
}

impl RoomConfig {
    /// The rules a challenge or the Room's description carries.
    pub fn rules(&self) -> RoomRules {
        RoomRules {
            rule_set: self.rule_set,
            seats: self.seats,
            options: self.options,
        }
    }

    /// A ranked Room (`PVST…`/`PVSF…`) this client plays in.
    fn ranked(&self) -> bool {
        !self.spectate
            && matches!(
                ChannelKind::of(&self.channel),
                Some((ChannelKind::RankedTsu | ChannelKind::RankedFever, _))
            )
    }
}

/// Where the Room stands, after Legacy's `GameStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomState {
    /// The create-or-join request is out.
    Joining,
    /// In the Room, but Rematch can't be pressed until someone else presses
    /// it (`WAITING`). A Spectator waits here for the first Match.
    Waiting,
    /// Between Matches: Rematch can be pressed (`IDLE`).
    Idle,
    /// Rematch pressed; waiting for every active Seat to press it. A
    /// Spectator waits here for the next Match (`REMATCHING`).
    Rematching,
    /// Every active Seat picks its colours before the Match starts (Legacy
    /// `Phase::PICKCOLORS`). Only in a Room whose rules ask for it (`colors:0`
    /// or a `colors` outside 3-5); the default Room and `colors:3`-`5` fix
    /// the count and go straight to the Match.
    PickingColors,
    /// A Match is on (`PLAYING`, or `SPECTATING` for a Spectator); it stays
    /// on display after its result until the next state.
    Playing,
    /// This client is out of the Room.
    Closed(CloseReason),
}

/// Why a Room closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// [`Room::leave`].
    Left,
    /// Every Seat was taken: "Room is full."
    RoomFull,
    /// The server refused the join.
    JoinDenied,
    /// The server connection was lost; a Match in progress is lost.
    ServerLost,
    /// The server ended the ranked Series (`end`); this client left the
    /// Room.
    SeriesEnded,
}

/// Something the app shows about the Room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomEvent {
    /// `name` (this client, at Seat 0, or a peer) took Seat `seat`.
    Seated {
        seat: usize,
        name: String,
    },
    /// The player at Seat `seat` left the Room.
    Unseated {
        seat: usize,
        name: String,
    },
    /// Seat `seat` moved its character cursor (`chosen: false`) or chose a
    /// character.
    CharacterChanged {
        seat: usize,
        character: u8,
        chosen: bool,
    },
    /// Seat `seat` pressed Rematch.
    RematchPressed {
        seat: usize,
    },
    /// The colour pick began.
    PickingColors,
    /// A Match began; see [`Room::current_match`].
    MatchStarted,
    /// Seat `seat` won the Match. `counted` is false when it won only
    /// because every other player left, which earns no win.
    MatchWon {
        seat: usize,
        counted: bool,
    },
    /// Every Seat's result is in.
    MatchOver,
    /// The menu between points is up (Rematch, Select Character, Quit).
    BetweenPoints,
    /// Seat `seat` reached the Series' win count.
    SeriesWon {
        seat: usize,
    },
    /// The server connection was lost during a Match, so this client lost
    /// it.
    MatchLost,
    Closed(CloseReason),
}

/// A member of the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Member {
    id: u32,
    name: String,
    status: u8,
}

/// One of the Room's Seats, between and during Matches (Legacy's per-player
/// online state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomSeat {
    peer: Option<(u32, String)>,
    active: bool,
    prepare_active: bool,
    rematch: bool,
    wins: u32,
    proposed_seed: u32,
    character: u8,
    choosing_character: bool,
    color_highlight: i32,
    color_pick: Option<i32>,
    /// The highlight has moved in this pick, which sets the colours at once
    /// (`Player::chooseColor`).
    menu_moved: bool,
    /// Plays in the current Match and hasn't left it.
    in_match: bool,
    /// Game messages waiting for the next Match (Legacy `m_messages`).
    pending: VecDeque<String>,
}

impl RoomSeat {
    fn new(character: u8) -> Self {
        Self {
            peer: None,
            active: false,
            prepare_active: false,
            rematch: false,
            wins: 0,
            proposed_seed: 0,
            character,
            choosing_character: false,
            color_highlight: DEFAULT_COLOR_PICK,
            color_pick: None,
            menu_moved: false,
            in_match: false,
            pending: VecDeque::new(),
        }
    }

    /// `Player::bindPlayer`.
    fn bind(&mut self, id: u32, name: &str, active: bool) {
        self.peer = Some((id, name.to_owned()));
        self.active = active;
        self.pending.clear();
        self.wins = 0;
    }

    /// `Player::unbindPlayer`.
    fn unbind(&mut self) {
        self.peer = None;
        self.active = false;
        self.prepare_active = false;
        self.rematch = false;
        self.in_match = false;
        self.pending.clear();
    }

    /// The peer id of whoever sits here.
    pub fn peer_id(&self) -> Option<u32> {
        self.peer.as_ref().map(|(id, _)| *id)
    }

    /// The name of whoever sits here.
    pub fn name(&self) -> Option<&str> {
        self.peer.as_ref().map(|(_, name)| name.as_str())
    }

    /// Takes part in Matches (Legacy `m_active`).
    pub fn active(&self) -> bool {
        self.active
    }

    /// Has pressed Rematch for the next Match.
    pub fn rematch(&self) -> bool {
        self.rematch
    }

    /// Matches won in this Series.
    pub fn wins(&self) -> u32 {
        self.wins
    }

    /// The Character Slot.
    pub fn character(&self) -> u8 {
        self.character
    }

    /// Moving a character cursor, not yet chosen.
    pub fn choosing_character(&self) -> bool {
        self.choosing_character
    }

    /// The colour pick made for the coming Match, if any yet.
    pub fn color_pick(&self) -> Option<i32> {
        self.color_pick
    }
}

/// One Series of Matches in one channel.
#[derive(Debug)]
pub struct Room {
    config: RoomConfig,
    state: RoomState,
    members: Vec<Member>,
    seats: Vec<RoomSeat>,
    commands: Vec<Command>,
    events: Vec<RoomEvent>,
    setup: Option<MatchSetup>,
    game: Option<Match>,
    /// Messages for the Match, taken in at the next Tick.
    inbox: Vec<(usize, String)>,
    /// Seats whose player left during the Match, told to it at the next
    /// Tick.
    leaves: Vec<usize>,
    /// Seats whose win is already counted this Match.
    won: Vec<bool>,
    match_over: bool,
    end_timer: u32,
    choice_timer: i32,
    color_timer: u32,
    /// Ticks since the last colour pick.
    since_pick: u32,
    /// Ticks of the current colour pick.
    pick_frames: u32,
    series_winner: Option<usize>,
    /// This client's loss in the current Match is reported to the ranked
    /// queue.
    loss_reported: bool,
    /// What the `spectate|` snapshot sends as the seed until a Match's
    /// seed is agreed.
    pregame_seed: u32,
}

impl Room {
    /// A Room for `config`. The create-or-join request is the first
    /// command.
    pub fn new(config: RoomConfig) -> Self {
        let seats = (0..config.seats.max(1))
            .map(|_| RoomSeat::new(config.character))
            .collect();
        let choice_timer = if config.ranked() {
            RANKED_CHOICE_TIME
        } else {
            CHOICE_TIME
        };
        let commands = vec![Command::CreateChannel {
            channel: config.channel.clone(),
            description: config.description.clone(),
            status: STATUS_WAITING,
            lock: false,
            autodestroy: true,
        }];
        Self {
            config,
            state: RoomState::Joining,
            members: Vec::new(),
            seats,
            commands,
            events: Vec::new(),
            setup: None,
            game: None,
            inbox: Vec::new(),
            leaves: Vec::new(),
            won: Vec::new(),
            match_over: false,
            end_timer: 0,
            choice_timer,
            color_timer: COLOR_TIME,
            since_pick: 0,
            pick_frames: 0,
            series_winner: None,
            loss_reported: false,
            pregame_seed: random_below(PREGAME_SEED_RANGE),
        }
    }

    pub fn state(&self) -> RoomState {
        self.state
    }

    pub fn channel(&self) -> &str {
        &self.config.channel
    }

    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }

    pub fn seat(&self, seat: usize) -> &RoomSeat {
        &self.seats[seat]
    }

    /// This client's Seat: 0 once it plays, `None` for a Spectator.
    pub fn local_seat(&self) -> Option<usize> {
        (!self.config.spectate && self.seats[0].peer_id() == Some(self.config.me)).then_some(0)
    }

    /// The Match on now, or the last one, kept on display between points.
    pub fn current_match(&self) -> Option<&Match> {
        self.game.as_ref()
    }

    /// What the current (or last) Match was set up with.
    pub fn match_setup(&self) -> Option<&MatchSetup> {
        self.setup.as_ref()
    }

    /// The Seat that won the Series, once one has.
    pub fn series_winner(&self) -> Option<usize> {
        self.series_winner
    }

    /// Ticks left before Rematch presses itself, while counting down.
    pub fn choice_timer(&self) -> Option<u32> {
        (self.state == RoomState::Idle && self.choice_timer > 0).then_some(self.choice_timer as u32)
    }

    /// The commands to send, oldest first.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// What happened since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<RoomEvent> {
        std::mem::take(&mut self.events)
    }

    fn closed(&self) -> bool {
        matches!(self.state, RoomState::Closed(_))
    }

    fn close(&mut self, reason: CloseReason) {
        self.state = RoomState::Closed(reason);
        self.events.push(RoomEvent::Closed(reason));
    }

    fn in_progress(&self) -> bool {
        self.state == RoomState::Playing && !self.match_over
    }

    fn send_room(&mut self, message: &GameMessage) {
        self.commands.push(Command::SendChannel {
            channel: self.config.channel.clone(),
            subchannel: GAME,
            text: message.to_text(),
        });
    }

    fn send_peer(&mut self, peer: u32, message: &GameMessage) {
        self.commands.push(Command::SendPeer {
            channel: self.config.channel.clone(),
            peer,
            subchannel: GAME,
            text: message.to_text(),
        });
    }

    fn change_status(&mut self, status: u8) {
        self.commands.push(Command::ChangeStatus {
            channel: self.config.channel.clone(),
            status,
        });
    }

    fn change_description(&mut self, description: String) {
        self.commands.push(Command::ChangeDescription {
            channel: self.config.channel.clone(),
            description,
        });
    }

    fn bound_players(&self) -> usize {
        self.seats.iter().filter(|s| s.peer.is_some()).count()
    }

    /// `Game::sendDescription`: a seated player keeps a friendly Room's
    /// description (rules, Seats taken, each player's wins) up to date for
    /// the Rooms list. Ranked Rooms keep the server's.
    fn send_description(&mut self) {
        if self.config.ranked() || self.local_seat().is_none() {
            return;
        }
        let scores: Vec<(String, u32)> = self
            .seats
            .iter()
            .filter_map(|s| s.name().map(|n| (n.to_owned(), s.wins)))
            .collect();
        let description = room_description(
            &self.config.rules(),
            self.config.first_to,
            &self.config.channel,
            &scores,
        );
        self.change_description(description);
    }

    /// `Game::checkLowestId`, which despite its name is true for the
    /// highest peer id among the active Seats.
    fn highest_active_id(&self) -> bool {
        let Some(me) = self.seats[0].peer_id() else {
            return false;
        };
        !self.seats[1..]
            .iter()
            .any(|s| s.active && s.peer_id().is_some_and(|id| id > me))
    }

    /// The first Seat a player can be bound to: Seat 0 is this client's own
    /// unless it spectates.
    fn first_seat(&self) -> usize {
        usize::from(!self.config.spectate)
    }

    fn seat_of(&self, peer: u32) -> Option<usize> {
        // Legacy searches from the last Seat down.
        (0..self.seats.len())
            .rev()
            .find(|&i| self.seats[i].peer_id() == Some(peer))
    }

    fn bind_free_seat(&mut self, id: u32, name: &str, active: bool) {
        if self.seat_of(id).is_some() {
            return;
        }
        let first = self.first_seat();
        if let Some(seat) = (first..self.seats.len()).find(|&i| self.seats[i].peer.is_none()) {
            self.seats[seat].bind(id, name, active);
            self.events.push(RoomEvent::Seated {
                seat,
                name: name.to_owned(),
            });
        }
    }

    /// Takes in one event from the net handle. Events for other channels
    /// are ignored.
    pub fn handle(&mut self, event: &Event) {
        if self.closed() {
            return;
        }
        let ours = |channel: &String| *channel == self.config.channel;
        match event {
            Event::ChannelJoined { channel, peers, .. }
                if ours(channel) && self.state == RoomState::Joining =>
            {
                self.joined(peers);
            }
            Event::JoinDenied if self.state == RoomState::Joining => {
                self.close(CloseReason::JoinDenied);
            }
            Event::PeerJoined { channel, peer } if ours(channel) => self.peer_joined(peer),
            Event::PeerLeft { channel, id, .. } if ours(channel) => self.peer_left(*id),
            Event::StatusChanged {
                channel,
                id,
                status,
                ..
            } if ours(channel) => self.status_changed(*id, *status),
            Event::ChannelMessage {
                channel,
                from,
                subchannel: GAME,
                text,
            } if ours(channel) => self.channel_message(*from, text),
            Event::PeerMessage {
                channel,
                from,
                subchannel: GAME,
                text,
            } if ours(channel) => self.peer_message(*from, text),
            Event::Disconnected { .. } => self.server_lost(),
            Event::Ranked(RankedReply::SeriesEnded) if self.config.ranked() => {
                // `rankedMatchmessageReceived`: leave the Room at once.
                self.commands.push(Command::LeaveChannel {
                    channel: self.config.channel.clone(),
                });
                self.close(CloseReason::SeriesEnded);
            }
            _ => {}
        }
    }

    /// `GameManager::channelJoined`.
    fn joined(&mut self, peers: &[ChannelPeer]) {
        self.members = peers
            .iter()
            .map(|p| Member {
                id: p.id,
                name: p.name.clone(),
                status: p.status,
            })
            .collect();
        self.state = RoomState::Waiting;
        if self.config.spectate {
            self.change_status(STATUS_SPECTATOR);
        } else {
            let count = peers
                .iter()
                .filter(|p| matches!(p.status, STATUS_WAITING | STATUS_PLAYER))
                .count();
            if count == 1 {
                // First in the Room: able to press Rematch.
                self.state = RoomState::Idle;
            }
            if count <= self.seats.len() {
                self.change_status(STATUS_PLAYER);
            } else {
                self.change_status(STATUS_SPECTATOR);
                self.commands.push(Command::LeaveChannel {
                    channel: self.config.channel.clone(),
                });
                self.close(CloseReason::RoomFull);
                return;
            }
        }
        for p in peers {
            if p.status == STATUS_PLAYER {
                self.bind_free_seat(p.id, &p.name, true);
            }
        }
    }

    /// `GameManager::peerJoinedChannel`: a player sends the newcomer its
    /// `update` and its `spectate|` snapshot.
    fn peer_joined(&mut self, peer: &ChannelPeer) {
        self.members.retain(|m| m.id != peer.id);
        self.members.push(Member {
            id: peer.id,
            name: peer.name.clone(),
            status: peer.status,
        });
        let Some(me) = self.local_seat() else {
            return;
        };
        let rematching = self.state == RoomState::Rematching;
        let seat = &self.seats[me];
        let update = GameMessage::Update {
            character: i32::from(seat.character),
            rematching,
            seed: rematching.then_some(seat.proposed_seed as i32),
            wins: seat.wins as i32,
        };
        self.send_peer(peer.id, &update);
        // Before the first Match too, as Legacy does. In a colour pick the
        // Seat has been reset, whatever Match came before; between points
        // it is still as the last Match left it.
        let snapshot = match &self.game {
            Some(_) if self.state == RoomState::PickingColors && self.seats[me].in_match => {
                Some(self.pregame_snapshot())
            }
            Some(m) => m.snapshot(me),
            None => Some(self.pregame_snapshot()),
        };
        if let Some(snapshot) = snapshot {
            self.send_peer(peer.id, &GameMessage::Spectate(Box::new(snapshot)));
        }
    }

    /// This client's `spectate|` snapshot before the first Match, or in any
    /// colour pick: `Game::resetPlayers` has agreed the seed and the menu
    /// sets the colours; until then the Seat is as Legacy creates it.
    fn pregame_snapshot(&self) -> SpectateState {
        let me = &self.seats[0];
        let state = if self.state != RoomState::PickingColors {
            PreGame::Waiting {
                seed: self.pregame_seed,
            }
        } else if me.in_match {
            PreGame::PickingColors {
                seed: self.match_seed(),
                highlight: me.color_highlight,
                picked: me.color_pick.is_some(),
                colors_before_menu: self.colors_before_menu(),
            }
        } else {
            // Reset as well, but left out of the pick (`Player::reset`).
            PreGame::Waiting {
                seed: self.match_seed(),
            }
        };
        pregame_snapshot(self.config.rule_set, &self.config.options, state)
    }

    /// The colours this client's Seat has until the menu sets them: its
    /// previous Match's, 4 before the first. The menu sets them from its
    /// 24th frame, when the highlight moves or when a pick is made.
    fn colors_before_menu(&self) -> Option<u8> {
        let me = &self.seats[0];
        if self.pick_frames >= MENU_FRAMES || me.menu_moved || me.color_pick.is_some() {
            return None;
        }
        Some(
            self.setup
                .as_ref()
                .and_then(|m| m.seats.first())
                .map_or(SeatSetup::local().colors, |s| s.colors),
        )
    }

    /// The seed the next Match is played with (`Game::resetPlayers`).
    fn match_seed(&self) -> u32 {
        let proposals: Vec<SeedProposal> = self
            .seats
            .iter()
            .map(|s| SeedProposal {
                active: s.active,
                peer_id: s.peer_id().unwrap_or(0),
                seed: s.proposed_seed,
            })
            .collect();
        agreed_seed(&proposals).unwrap_or(0)
    }

    /// `GameManager::peerPartedChannel` and `Player::unbindPlayer`: a
    /// player who leaves loses the Match in progress, and nothing waits on
    /// them any more.
    fn peer_left(&mut self, id: u32) {
        let Some(index) = self.members.iter().position(|m| m.id == id) else {
            return;
        };
        let member = self.members.remove(index);
        if member.status != STATUS_PLAYER {
            return;
        }
        let Some(seat) = self.seat_of(id) else {
            return;
        };
        if self.seats[seat].in_match && self.in_progress() {
            self.leaves.push(seat);
        }
        self.inbox.retain(|(s, _)| *s != seat);
        self.seats[seat].unbind();
        self.events.push(RoomEvent::Unseated {
            seat,
            name: member.name,
        });
        self.send_description();
    }

    /// `GameManager::peerStatusReceived`.
    fn status_changed(&mut self, id: u32, status: u8) {
        let Some(member) = self.members.iter_mut().find(|m| m.id == id) else {
            return;
        };
        member.status = status;
        let name = member.name.clone();
        if id == self.config.me {
            if status == STATUS_PLAYER && !self.config.spectate && self.seats[0].peer.is_none() {
                self.seats[0].bind(id, &name, true);
                self.events.push(RoomEvent::Seated { seat: 0, name });
                let character = self.seats[0].character;
                self.send_room(&GameMessage::Choice {
                    character: i32::from(character),
                });
                // Not in Legacy, whose Room shows in the list only from
                // the first Rematch: a Room just created is listed at once.
                self.send_description();
            }
        } else if status == STATUS_PLAYER {
            self.bind_free_seat(id, &name, false);
        }
    }

    /// Room traffic on the game subchannel (`channelMessageReceived`).
    fn channel_message(&mut self, from: u32, text: &str) {
        let Some(seat) = self.seat_of(from) else {
            return;
        };
        match text.split('|').next().unwrap_or_default() {
            "select" | "choice" => self.character_message(seat, text),
            "rematch" => {
                if let Ok(GameMessage::Rematch {
                    seed,
                    wins,
                    peer_ids,
                }) = GameMessage::parse(text)
                {
                    self.rematch_received(seat, seed, wins, &peer_ids);
                }
            }
            _ => self.game_message(seat, text),
        }
    }

    /// Traffic for this client alone (`peerChannelMessageReceived`).
    fn peer_message(&mut self, from: u32, text: &str) {
        let Some(seat) = self.seat_of(from) else {
            return;
        };
        match text.split('|').next().unwrap_or_default() {
            "choice" => self.character_message(seat, text),
            "update" => {
                if let Ok(GameMessage::Update {
                    character,
                    rematching,
                    seed,
                    wins,
                }) = GameMessage::parse(text)
                {
                    let s = &mut self.seats[seat];
                    s.character = character_slot(character);
                    if let Some(seed) = seed {
                        s.proposed_seed = seed as u32;
                    }
                    if rematching {
                        s.rematch = true;
                    }
                    s.wins = wins.max(0) as u32;
                }
            }
            "spectate" => {
                if let (Ok(GameMessage::Spectate(snapshot)), Some(game)) =
                    (GameMessage::parse(text), self.game.as_mut())
                {
                    // Only a Remote Seat of a Match on display can be rebuilt.
                    let _ = game.rebuild_seat(seat, &snapshot);
                }
            }
            _ => self.game_message(seat, text),
        }
    }

    fn character_message(&mut self, seat: usize, text: &str) {
        let (character, chosen) = match GameMessage::parse(text) {
            Ok(GameMessage::Select { character }) => (character, false),
            Ok(GameMessage::Choice { character }) => (character, true),
            _ => return,
        };
        let character = character_slot(character);
        let s = &mut self.seats[seat];
        s.character = character;
        s.choosing_character = !chosen;
        self.events.push(RoomEvent::CharacterChanged {
            seat,
            character,
            chosen,
        });
    }

    fn rematch_received(&mut self, seat: usize, seed: i32, wins: i32, peer_ids: &[i32]) {
        if !self.in_progress() && self.state != RoomState::PickingColors {
            if self.config.spectate {
                self.state = RoomState::Rematching;
            } else if self.state == RoomState::Waiting {
                self.state = RoomState::Idle;
            }
        }
        let s = &mut self.seats[seat];
        s.rematch = true;
        s.pending.clear();
        s.proposed_seed = seed as u32;
        s.wins = wins.max(0) as u32;
        for &id in peer_ids {
            if let Some(s) = self
                .seats
                .iter_mut()
                .find(|s| s.peer_id() == Some(id as u32) && !s.active)
            {
                s.prepare_active = true;
            }
        }
        self.events.push(RoomEvent::RematchPressed { seat });
    }

    /// A message for the Seat's Match: taken in at the next Tick while the
    /// Seat plays in a Match in progress, otherwise kept for the next one.
    fn game_message(&mut self, seat: usize, text: &str) {
        if self.in_progress() && self.seats[seat].in_match {
            self.inbox.push((seat, text.to_owned()));
        } else {
            self.seats[seat].pending.push_back(text.to_owned());
        }
    }

    /// The server is gone: so is the Room, and a Match in progress is lost.
    fn server_lost(&mut self) {
        if self.in_progress() || self.state == RoomState::PickingColors {
            self.events.push(RoomEvent::MatchLost);
        }
        self.members.clear();
        self.close(CloseReason::ServerLost);
    }

    /// Moves this client's character cursor (`select|`).
    pub fn select_character(&mut self, character: u8) {
        if let Some(me) = self.local_seat() {
            self.seats[me].character = character;
            self.seats[me].choosing_character = true;
            self.send_room(&GameMessage::Select {
                character: i32::from(character),
            });
        }
    }

    /// Chooses this client's character (`choice|`).
    pub fn choose_character(&mut self, character: u8) {
        if let Some(me) = self.local_seat() {
            self.seats[me].character = character;
            self.seats[me].choosing_character = false;
            self.send_room(&GameMessage::Choice {
                character: i32::from(character),
            });
        }
    }

    /// Whether Rematch can be pressed now (`Menu::play`: not while
    /// waiting, nor with fewer than two players, nor once the Series is
    /// won).
    pub fn can_rematch(&self) -> bool {
        self.local_seat().is_some()
            && self.state == RoomState::Idle
            && self.seats.iter().filter(|s| s.peer.is_some()).count() >= 2
            && self.series_winner.is_none()
    }

    /// Whether Quit can be chosen between points: not in a ranked Room
    /// while the opponent is seated (`Menu::play`). Leaving anyway forfeits.
    pub fn can_quit(&self) -> bool {
        !(self.config.ranked() && self.bound_players() > 1)
    }

    /// Presses Rematch: every seated player becomes active, a seed is
    /// proposed and `rematch|<seed>|<wins>|<ids>` goes to the Room. Returns
    /// false, doing nothing, when Rematch can't be pressed.
    pub fn rematch(&mut self) -> bool {
        if !self.can_rematch() {
            return false;
        }
        let mut peer_ids = Vec::new();
        for s in &mut self.seats {
            if let Some(id) = s.peer_id() {
                s.active = true;
                peer_ids.push(id as i32);
            }
        }
        let seed = propose_seed();
        let me = &mut self.seats[0];
        me.proposed_seed = seed;
        me.rematch = true;
        let wins = me.wins as i32;
        self.send_room(&GameMessage::Rematch {
            seed: seed as i32,
            wins,
            peer_ids,
        });
        // `Menu::play` tells the ranked queue in every Room; the server
        // only counts it in a ranked one.
        self.commands.push(Command::RankedAccept);
        self.state = RoomState::Rematching;
        self.events.push(RoomEvent::RematchPressed { seat: 0 });
        self.send_description();
        true
    }

    /// Moves this client's colour highlight (`s|<index>`).
    pub fn highlight_colors(&mut self, index: i32) {
        if self.picking_locally() {
            self.seats[0].menu_moved |= index != self.seats[0].color_highlight;
            self.seats[0].color_highlight = index;
            self.send_room(&GameMessage::SpiceSelect { index });
        }
    }

    /// Makes this client's colour pick (`c|<index>`; see
    /// [`SeatSetup::pick_colors`]).
    pub fn pick_colors(&mut self, index: i32) {
        if self.picking_locally() {
            self.seats[0].color_highlight = index;
            self.seats[0].color_pick = Some(index);
            self.since_pick = 0;
            self.send_room(&GameMessage::ColorSelect { index });
        }
    }

    fn picking_locally(&self) -> bool {
        self.state == RoomState::PickingColors
            && self.local_seat().is_some()
            && self.seats[0].in_match
            && self.seats[0].color_pick.is_none()
    }

    /// Leaves the Room.
    pub fn leave(&mut self) {
        if self.closed() {
            return;
        }
        // `~GameWidgetGL`: the last player out takes the Room off the list
        // (Legacy also does it for a Spectator, hiding a Room still played).
        if self.local_seat().is_some() && self.bound_players() < 2 {
            self.change_description(String::new());
        }
        self.commands.push(Command::LeaveChannel {
            channel: self.config.channel.clone(),
        });
        self.close(CloseReason::Left);
    }

    /// One Tick: `held` are the Buttons on this client's Seat. Returns what
    /// the Match produced this Tick (its messages are already on their
    /// way), or nothing when no Match ticked.
    pub fn tick(&mut self, held: Buttons) -> TickOutput {
        if self.closed() || self.state == RoomState::Joining {
            return TickOutput::default();
        }
        // Players named in a rematch become active between Matches.
        if !matches!(self.state, RoomState::Playing | RoomState::PickingColors) {
            for s in &mut self.seats {
                if s.prepare_active {
                    s.active = true;
                    s.prepare_active = false;
                }
            }
        }
        match self.state {
            RoomState::Idle => self.choice_countdown(),
            RoomState::Rematching => self.check_start(),
            RoomState::PickingColors => self.color_pick_tick(),
            _ => {}
        }
        if self.state == RoomState::Playing {
            return self.match_tick(held);
        }
        TickOutput::default()
    }

    /// `Game::playGame`'s choice timer: in Rooms of more than two Seats,
    /// Rematch presses itself after 30 s between points.
    fn choice_countdown(&mut self) {
        if self.config.spectate {
            return;
        }
        if self.choice_timer > 0 {
            self.choice_timer -= 1;
        }
        let active = self.seats.iter().filter(|s| s.active).count();
        if self.config.ranked() {
            // Ranked: counting starts as soon as the opponent is seated.
            if self.choice_timer < 0 && self.bound_players() > 1 {
                self.choice_timer = RANKED_CHOICE_TIME;
            }
        } else {
            if active <= 1 || self.seats.len() == 2 {
                self.choice_timer = -1;
            }
            if self.choice_timer < 0 && active > 1 && self.seats.len() > 2 {
                self.choice_timer = CHOICE_TIME;
            }
        }
        if self.choice_timer == 0 {
            self.rematch();
        }
    }

    /// A Match starts once every active Seat has pressed Rematch.
    fn check_start(&mut self) {
        let rematching = self.seats.iter().filter(|s| s.rematch).count();
        let active = self.seats.iter().filter(|s| s.active).count();
        if active == rematching && rematching > 1 {
            for s in &mut self.seats {
                s.rematch = false;
            }
            self.start();
        } else if rematching == 0 && active == 0 {
            self.state = RoomState::Idle;
        }
    }

    /// `Game::resetPlayers`, up to the colour pick.
    fn start(&mut self) {
        for s in &mut self.seats {
            s.in_match = s.active && s.peer.is_some();
            s.color_pick = None;
            s.menu_moved = false;
        }
        self.pick_frames = 0;
        let fixed = matches!(self.config.options.color_count, ColorCount::Fixed(3..=5));
        if fixed {
            self.begin_match();
        } else {
            self.state = RoomState::PickingColors;
            self.color_timer = COLOR_TIME;
            self.since_pick = 0;
            self.events.push(RoomEvent::PickingColors);
        }
    }

    /// The colour pick: peers' `s|`/`c|` at the head of their queues, the
    /// pick made by itself when time runs out, and the Match once every
    /// Seat has picked and the menus have faded.
    fn color_pick_tick(&mut self) {
        self.since_pick = self.since_pick.saturating_add(1);
        self.pick_frames = self.pick_frames.saturating_add(1);
        let local = self.local_seat();
        for i in 0..self.seats.len() {
            if Some(i) == local || !self.seats[i].in_match || self.seats[i].color_pick.is_some() {
                continue;
            }
            let s = &mut self.seats[i];
            while let Some(head) = s.pending.front() {
                match GameMessage::parse(head) {
                    Ok(GameMessage::SpiceSelect { index }) => {
                        s.color_highlight = index;
                        s.pending.pop_front();
                    }
                    Ok(GameMessage::ColorSelect { index }) => {
                        s.color_highlight = index;
                        s.color_pick = Some(index);
                        s.pending.pop_front();
                        self.since_pick = 0;
                        break;
                    }
                    _ if head.starts_with('c') => {
                        // `sscanf("c|%i")` failed: the highlight stands.
                        s.color_pick = Some(s.color_highlight);
                        s.pending.pop_front();
                        self.since_pick = 0;
                        break;
                    }
                    _ => break,
                }
            }
        }
        if self.picking_locally() {
            self.color_timer = self.color_timer.saturating_sub(1);
            if self.color_timer <= 1 {
                let index = self.seats[0].color_highlight;
                self.pick_colors(index);
            }
        }
        let all_picked = self
            .seats
            .iter()
            .all(|s| !s.in_match || s.color_pick.is_some());
        if all_picked && self.since_pick >= COLOR_FADE {
            self.begin_match();
        }
    }

    /// Builds the Match from the Room's Seats and starts it.
    fn begin_match(&mut self) {
        let seed = self.match_seed();
        let local = self.local_seat();
        let seats = self
            .seats
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let Some(id) = s.peer_id().filter(|_| s.in_match) else {
                    return SeatSetup::empty();
                };
                let base = if Some(i) == local {
                    SeatSetup {
                        peer_id: id,
                        ..SeatSetup::local()
                    }
                } else {
                    SeatSetup::remote(id)
                };
                let base = SeatSetup {
                    character: s.character,
                    previous_turns: self
                        .game
                        .as_ref()
                        .filter(|m| i < m.view().seat_count())
                        .map_or(0, |m| m.view().seat(i).turns()),
                    ..base
                };
                match s.color_pick {
                    Some(index) => base.pick_colors(index),
                    None => base,
                }
            })
            .collect();
        let setup = MatchSetup {
            rule_set: self.config.rule_set,
            options: self.config.options,
            seed,
            seats,
        };
        self.game = Some(Match::new(setup.clone()));
        self.setup = Some(setup);
        self.state = RoomState::Playing;
        self.match_over = false;
        self.end_timer = 0;
        self.won = vec![false; self.seats.len()];
        self.loss_reported = false;
        self.leaves.clear();
        self.inbox.clear();
        for (i, s) in self.seats.iter_mut().enumerate() {
            if s.in_match {
                self.inbox.extend(s.pending.drain(..).map(|t| (i, t)));
            }
        }
        self.events.push(RoomEvent::MatchStarted);
    }

    fn match_tick(&mut self, held: Buttons) -> TickOutput {
        let local = self.local_seat();
        let Some(game) = self.game.as_mut() else {
            return TickOutput::default();
        };
        let mut input = TickInput::new();
        if let Some(me) = local {
            input = input.hold(me, held);
        }
        for (seat, text) in self.inbox.drain(..) {
            input = input.receive_text(seat, &text);
        }
        for seat in self.leaves.drain(..) {
            input = input.leave(seat);
        }
        let out = game.tick(input);
        for message in &out.messages {
            match message.to {
                Recipient::Room => self.send_room(&message.message),
                Recipient::Peer(seat) => {
                    if let Some(peer) = self.seats.get(seat).and_then(RoomSeat::peer_id) {
                        self.send_peer(peer, &message.message);
                    }
                }
            }
        }
        if !self.match_over {
            self.check_results();
        } else {
            self.end_timer += 1;
            if self.end_timer >= END_MATCH_DELAY && !self.config.spectate {
                self.between_points();
            }
        }
        out
    }

    /// `Player::checkWinner` and `Game::checkEnd`: a win counts only
    /// against a player still in the Room who lost.
    fn check_results(&mut self) {
        if let Some(me) = self.local_seat()
            && self.config.ranked()
            && !self.loss_reported
            && self.game.as_ref().is_some_and(|g| g.view().seat(me).lost())
        {
            // `Player::loseGame`: the loser reports the point.
            self.loss_reported = true;
            self.commands.push(Command::RankedScore);
        }
        let Some(game) = self.game.as_ref() else {
            return;
        };
        let view = game.view();
        let in_match: Vec<bool> = self.seats.iter().map(|s| s.in_match).collect();
        let started: Vec<bool> = self
            .setup
            .as_ref()
            .map(|setup| setup.seats.iter().map(|s| s.active).collect())
            .unwrap_or_default();
        for i in 0..self.seats.len() {
            if self.won[i] || !started.get(i).copied().unwrap_or(false) || !view.seat(i).won() {
                continue;
            }
            self.won[i] = true;
            let counted =
                (0..self.seats.len()).any(|j| j != i && in_match[j] && view.seat(j).lost());
            if counted {
                self.seats[i].wins += 1;
            }
            self.events.push(RoomEvent::MatchWon { seat: i, counted });
            if counted
                && self.series_winner.is_none()
                && self
                    .config
                    .first_to
                    .is_some_and(|n| self.seats[i].wins >= n)
            {
                self.series_winner = Some(i);
                self.events.push(RoomEvent::SeriesWon { seat: i });
                if self.config.ranked() {
                    // `Player::prepareDisconnect`.
                    self.commands.push(Command::ChangeDescription {
                        channel: self.config.channel.clone(),
                        description: String::new(),
                    });
                }
            }
        }
        let over = (0..self.seats.len())
            .filter(|&i| started.get(i).copied().unwrap_or(false))
            .all(|i| view.seat(i).won() || view.seat(i).lost());
        if over {
            self.match_over = true;
            self.events.push(RoomEvent::MatchOver);
            if self.config.spectate {
                // A Spectator just waits for the next Match.
                self.state = RoomState::Rematching;
            }
        }
    }

    /// The menu between points: Rematch can be pressed again.
    fn between_points(&mut self) {
        self.state = RoomState::Idle;
        self.choice_timer = if self.config.ranked() {
            RANKED_CHOICE_TIME
        } else {
            CHOICE_TIME
        };
        self.color_timer = COLOR_TIME;
        self.events.push(RoomEvent::BetweenPoints);
        if self.highest_active_id() {
            self.send_description();
        }
    }
}

/// A Character Slot from the wire, 0-23; anything else is read as 0.
fn character_slot(character: i32) -> u8 {
    u8::try_from(character)
        .ok()
        .filter(|c| *c < 24)
        .unwrap_or(0)
}

/// A seed proposal in `0..1_000_000`, like Legacy's `getRandom(1000000)`.
/// Only the lowest peer id's proposal is used, so any source will do.
fn propose_seed() -> u32 {
    random_below(SEED_RANGE)
}

/// A number in `0..range`, from no particular source.
fn random_below(range: u64) -> u32 {
    let n = std::collections::hash_map::RandomState::new().hash_one(std::time::Instant::now());
    (n % range) as u32
}
