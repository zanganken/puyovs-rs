//! Challenges in a chatroom, as `Client/chatroomform.cpp` runs them.
//!
//! A challenge is a message to one peer on subchannel `CHALLENGE`:
//! `<room>|<rules string>`, where `<room>` is a new friendly Room's name
//! (see [`new_friendly_room`]). The peer answers on `CHALLENGE_RESPONSE`
//! with `accept` or `reject`; `cancel` (from the challenger) and
//! `autoreject` (from a busy peer) travel on `CHALLENGE`. A peer whose
//! status byte in the chatroom is 1 turns every challenge away.
//!
//! Once enough players have accepted, the challenger announces the Match
//! to the chatroom (`roomName:<room>|namep1:..|namep2:..|<rules>`, unless
//! the Room has a password) so others can watch it.
//!
//! [`Challenges`] is a plain state machine like [`Room`](crate::Room): feed
//! it every handle [`Event`], send its [`Command`]s, read its
//! [`ChallengeEvent`]s. [`ChallengeEvent::Play`] says when to open the Room.

use crate::friendly::{RoomRules, first_to_field, new_friendly_room, parse_first_to};
use crate::handle::{Command, Event};
use crate::room::RoomConfig;
use crate::subchannel::channel::{CHALLENGE, CHALLENGE_RESPONSE};

/// The chatroom status byte that means "turn challenges away".
const STATUS_AUTO_REJECT: u8 = 1;

/// A challenge: where to play, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    /// The friendly Room's full wire name.
    pub room: String,
    pub rules: RoomRules,
    /// The win count that ends the Series (Rust Clients only: a Legacy
    /// challenger never sends one).
    pub first_to: Option<u32>,
}

impl Challenge {
    /// `<room>|<rules>[|firstTo:<n>]`.
    pub fn to_wire(&self) -> String {
        let mut text = format!("{}|{}", self.room, self.rules.to_wire());
        if let Some(field) = first_to_field(self.first_to) {
            text.push('|');
            text.push_str(&field);
        }
        text
    }

    /// Reads a challenge: the first `|` field is the Room.
    pub fn parse(text: &str) -> Self {
        Self {
            room: text.split('|').next().unwrap_or_default().to_owned(),
            rules: RoomRules::parse(text),
            first_to: parse_first_to(text),
        }
    }

    /// A [`RoomConfig`] to take a Seat in the challenge's Room.
    pub fn room_config(&self, me: u32) -> RoomConfig {
        self.rules.room_config(self.room.clone(), self.first_to, me)
    }

    fn locked(&self) -> bool {
        self.room.split(':').nth(1).is_some_and(|h| !h.is_empty())
    }
}

/// Something the app shows about challenges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChallengeEvent {
    /// Peer `from` challenges this client: answer with
    /// [`Challenges::accept`] or [`Challenges::decline`].
    Challenged {
        from: u32,
        challenge: Challenge,
    },
    /// The challenger took its challenge back.
    Cancelled {
        by: u32,
    },
    /// The challenged peer accepted. With Seats left to fill, another peer
    /// can be challenged, or the Match started now.
    Accepted {
        by: u32,
    },
    Declined {
        by: u32,
    },
    /// The challenged peer was busy or turns challenges away.
    AutoRejected {
        by: u32,
    },
    /// This client turned a challenge from `from` away by itself.
    TurnedAway {
        from: u32,
    },
    /// The peer at the other end of the pending challenge left the
    /// chatroom; the challenge is off.
    PeerLeft {
        id: u32,
    },
    /// Open this Room now.
    Play(RoomConfig),
    /// A Match from a challenge is starting in the chatroom; it can be
    /// watched (`getInvitation`).
    MatchStarting {
        challenge: Challenge,
        /// The challenger and the challenged player.
        players: [String; 2],
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Idle,
    /// This client challenged: `target` is the peer still to answer, if
    /// any; `accepted` those who did.
    Challenging {
        challenge: Challenge,
        target: Option<u32>,
        accepted: Vec<u32>,
        room_open: bool,
    },
    /// Peer `from` challenged this client.
    Challenged {
        from: u32,
        challenge: Challenge,
    },
}

#[derive(Debug, Clone)]
struct Member {
    id: u32,
    name: String,
    status: u8,
}

/// The challenges of one chatroom (the lobby).
#[derive(Debug)]
pub struct Challenges {
    channel: String,
    me: u32,
    name: String,
    auto_reject: bool,
    members: Vec<Member>,
    state: State,
    commands: Vec<Command>,
    events: Vec<ChallengeEvent>,
}

impl Challenges {
    /// Challenges in `channel` (a full wire name), as this client (`me`,
    /// named `name`), which must have joined it or be joining it.
    pub fn new(channel: String, me: u32, name: String) -> Self {
        Self {
            channel,
            me,
            name,
            auto_reject: false,
            members: Vec::new(),
            state: State::Idle,
            commands: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn take_events(&mut self) -> Vec<ChallengeEvent> {
        std::mem::take(&mut self.events)
    }

    /// The challenge waiting for this client's answer, and who sent it.
    pub fn incoming(&self) -> Option<(u32, &Challenge)> {
        match &self.state {
            State::Challenged { from, challenge } => Some((*from, challenge)),
            _ => None,
        }
    }

    /// The challenge this client sent and the peer still to answer it.
    pub fn outgoing(&self) -> Option<(Option<u32>, &Challenge)> {
        match &self.state {
            State::Challenging {
                challenge, target, ..
            } => Some((*target, challenge)),
            _ => None,
        }
    }

    pub fn auto_reject(&self) -> bool {
        self.auto_reject
    }

    /// Turns challenges away by themselves, or not (the chatroom status
    /// byte, which also stops others offering a challenge).
    pub fn set_auto_reject(&mut self, on: bool) {
        self.auto_reject = on;
        self.commands.push(Command::ChangeStatus {
            channel: self.channel.clone(),
            status: if on { STATUS_AUTO_REJECT } else { 0 },
        });
    }

    /// Whether `peer` can be challenged now (`updateChallengeButton`):
    /// another member not turning challenges away, while this client
    /// neither turns them away, has one to answer, nor waits for an answer.
    pub fn can_challenge(&self, peer: u32) -> bool {
        let free = match &self.state {
            State::Idle => true,
            State::Challenging { target, .. } => target.is_none(),
            State::Challenged { .. } => false,
        };
        free && !self.auto_reject
            && peer != self.me
            && self
                .members
                .iter()
                .any(|m| m.id == peer && m.status != STATUS_AUTO_REJECT)
    }

    /// Challenges `peer` (`on_ChallengeButton_clicked`). The first
    /// challenge names a new Room, with `password` if given; later ones,
    /// to fill a Room of more than two Seats, invite to the same Room.
    /// Returns false, doing nothing, when `peer` can't be challenged.
    pub fn challenge(
        &mut self,
        peer: u32,
        rules: RoomRules,
        first_to: Option<u32>,
        password: Option<&str>,
    ) -> bool {
        if !self.can_challenge(peer) {
            return false;
        }
        if self.state == State::Idle {
            self.state = State::Challenging {
                challenge: Challenge {
                    room: new_friendly_room(&self.name, self.me, password),
                    rules,
                    first_to,
                },
                target: None,
                accepted: Vec::new(),
                room_open: false,
            };
        }
        let State::Challenging {
            challenge,
            target,
            accepted,
            room_open,
        } = &mut self.state
        else {
            return false;
        };
        *target = Some(peer);
        let text = challenge.to_wire();
        // Rooms of more than two Seats open at the first challenge.
        let open = challenge.rules.seats > 2 && accepted.is_empty() && !*room_open;
        if open {
            *room_open = true;
        }
        let config = open.then(|| challenge.room_config(self.me));
        self.send_peer(peer, CHALLENGE, text);
        if let Some(config) = config {
            self.events.push(ChallengeEvent::Play(config));
        }
        true
    }

    /// Takes back the challenge waiting for an answer. With nobody having
    /// accepted yet, the whole challenge is off.
    pub fn cancel(&mut self) {
        let State::Challenging {
            target, accepted, ..
        } = &mut self.state
        else {
            return;
        };
        let Some(peer) = target.take() else {
            return;
        };
        let nobody = accepted.is_empty();
        self.send_peer(peer, CHALLENGE, "cancel".into());
        if nobody {
            self.state = State::Idle;
        }
    }

    /// Starts the Match with the players who accepted so far, without
    /// waiting for more (a Room of more than two Seats).
    pub fn start_now(&mut self) {
        if let State::Challenging {
            target: None,
            accepted,
            ..
        } = &self.state
            && !accepted.is_empty()
        {
            self.announce(String::new());
            self.state = State::Idle;
        }
    }

    /// Accepts the challenge waiting for an answer: its Room opens.
    pub fn accept(&mut self) {
        let State::Challenged { from, challenge } = std::mem::replace(&mut self.state, State::Idle)
        else {
            return;
        };
        self.send_peer(from, CHALLENGE_RESPONSE, "accept".into());
        self.events
            .push(ChallengeEvent::Play(challenge.room_config(self.me)));
    }

    /// Declines the challenge waiting for an answer.
    pub fn decline(&mut self) {
        let State::Challenged { from, .. } = std::mem::replace(&mut self.state, State::Idle) else {
            return;
        };
        self.send_peer(from, CHALLENGE_RESPONSE, "reject".into());
    }

    fn send_peer(&mut self, peer: u32, subchannel: u8, text: String) {
        self.commands.push(Command::SendPeer {
            channel: self.channel.clone(),
            peer,
            subchannel,
            text,
        });
    }

    fn name_of(&self, id: u32) -> String {
        self.members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_default()
    }

    /// `inviteToMatch`: tells the chatroom a Match is starting, unless its
    /// Room has a password.
    fn announce(&mut self, opponent: String) {
        let State::Challenging { challenge, .. } = &self.state else {
            return;
        };
        if challenge.locked() {
            return;
        }
        let mut text = format!(
            "roomName:{}|namep1:{}|namep2:{}|{}",
            challenge.room,
            self.name,
            opponent,
            challenge.rules.to_wire()
        );
        if let Some(field) = first_to_field(challenge.first_to) {
            text.push('|');
            text.push_str(&field);
        }
        self.commands.push(Command::SendChannel {
            channel: self.channel.clone(),
            subchannel: CHALLENGE,
            text,
        });
    }

    pub fn handle(&mut self, event: &Event) {
        match event {
            Event::ChannelJoined { channel, peers, .. } if *channel == self.channel => {
                self.members = peers
                    .iter()
                    .map(|p| Member {
                        id: p.id,
                        name: p.name.clone(),
                        status: p.status,
                    })
                    .collect();
            }
            Event::PeerJoined { channel, peer } if *channel == self.channel => {
                self.members.retain(|m| m.id != peer.id);
                self.members.push(Member {
                    id: peer.id,
                    name: peer.name.clone(),
                    status: peer.status,
                });
            }
            Event::PeerLeft { channel, id, .. } if *channel == self.channel => {
                self.members.retain(|m| m.id != *id);
                self.peer_left(*id);
            }
            Event::StatusChanged {
                channel,
                id,
                status,
                ..
            } if *channel == self.channel => {
                if let Some(m) = self.members.iter_mut().find(|m| m.id == *id) {
                    m.status = *status;
                }
            }
            Event::PeerMessage {
                channel,
                from,
                subchannel,
                text,
            } if *channel == self.channel => match *subchannel {
                CHALLENGE => self.challenge_message(*from, text),
                CHALLENGE_RESPONSE => self.response(*from, text),
                _ => {}
            },
            Event::ChannelMessage {
                channel,
                subchannel: CHALLENGE,
                text,
                ..
            } if *channel == self.channel => self.invitation(text),
            _ => {}
        }
    }

    fn peer_left(&mut self, id: u32) {
        match &mut self.state {
            State::Challenged { from, .. } if *from == id => {
                self.state = State::Idle;
                self.events.push(ChallengeEvent::PeerLeft { id });
            }
            State::Challenging {
                target, accepted, ..
            } if *target == Some(id) => {
                *target = None;
                if accepted.is_empty() {
                    self.state = State::Idle;
                }
                self.events.push(ChallengeEvent::PeerLeft { id });
            }
            _ => {}
        }
    }

    /// `peerMessageReceived`, subchannel `CHALLENGE`.
    fn challenge_message(&mut self, from: u32, text: &str) {
        match text {
            "cancel" => {
                if matches!(self.state, State::Challenged { from: f, .. } if f == from) {
                    self.state = State::Idle;
                    self.events.push(ChallengeEvent::Cancelled { by: from });
                }
            }
            "autoreject" => {
                if let State::Challenging {
                    target, accepted, ..
                } = &mut self.state
                    && *target == Some(from)
                {
                    *target = None;
                    if accepted.is_empty() {
                        self.state = State::Idle;
                    }
                    self.events.push(ChallengeEvent::AutoRejected { by: from });
                }
            }
            _ => {
                if self.state != State::Idle || self.auto_reject {
                    self.send_peer(from, CHALLENGE, "autoreject".into());
                    self.events.push(ChallengeEvent::TurnedAway { from });
                    return;
                }
                let challenge = Challenge::parse(text);
                self.state = State::Challenged {
                    from,
                    challenge: challenge.clone(),
                };
                self.events
                    .push(ChallengeEvent::Challenged { from, challenge });
            }
        }
    }

    /// `peerMessageReceived`, subchannel `CHALLENGE_RESPONSE`.
    fn response(&mut self, from: u32, text: &str) {
        let State::Challenging {
            challenge,
            target,
            accepted,
            room_open,
        } = &mut self.state
        else {
            return;
        };
        if *target != Some(from) {
            return;
        }
        match text {
            "reject" => {
                *target = None;
                if accepted.is_empty() {
                    self.state = State::Idle;
                }
                self.events.push(ChallengeEvent::Declined { by: from });
            }
            "accept" => {
                accepted.push(from);
                self.events.push(ChallengeEvent::Accepted { by: from });
                if accepted.len() + 1 >= challenge.rules.seats {
                    let open = !*room_open;
                    let config = challenge.room_config(self.me);
                    let opponent = self.name_of(from);
                    self.announce(opponent);
                    self.state = State::Idle;
                    if open {
                        self.events.push(ChallengeEvent::Play(config));
                    }
                } else {
                    *target = None;
                }
            }
            _ => {}
        }
    }

    /// `getInvitation`: a Match from a challenge is starting.
    fn invitation(&mut self, text: &str) {
        let mut room = None;
        let mut players = [String::new(), String::new()];
        for item in text.split('|') {
            let mut parts = item.splitn(2, ':');
            let key = parts.next().unwrap_or_default();
            let value = parts.next();
            match (key, value) {
                ("roomName", Some(v)) => room = Some(v.to_owned()),
                ("namep1", Some(v)) => players[0] = v.to_owned(),
                ("namep2", Some(v)) => players[1] = v.to_owned(),
                _ => {}
            }
        }
        let Some(room) = room else {
            return;
        };
        self.events.push(ChallengeEvent::MatchStarting {
            challenge: Challenge {
                room,
                rules: RoomRules::parse(text),
                first_to: parse_first_to(text),
            },
            players,
        });
    }
}
