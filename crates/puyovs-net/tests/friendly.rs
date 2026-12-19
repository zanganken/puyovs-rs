//! Friendly Rooms: creating one with rules and a password, joining a locked
//! one, and challenges, through net handles on one dev relay (loopback
//! Transport).

mod common;

use std::net::SocketAddr;
use std::time::Instant;

use common::{TIMEOUT, connect, wait_for};
use puyovs_core::game::{ColorCount, RoomOptions, RuleSetKind};
use puyovs_net::challenge::{ChallengeEvent, Challenges};
use puyovs_net::friendly::{JoinRefused, RoomListing, RoomRules, new_friendly_room};
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::version::{ChannelKind, LOBBY};
use puyovs_net::{Command, Event, NetHandle, Room, RoomConfig, RoomState};
use puyovs_relay::{Relay, RunningRelay};

fn start() -> (LoopbackNetwork, RunningRelay, SocketAddr) {
    let net = LoopbackNetwork::new();
    let addr: SocketAddr = "10.0.0.4:2424".parse().unwrap();
    let relay = Relay::new(net.listen(addr).unwrap()).spawn();
    (net, relay, addr)
}

/// A logged-in handle, with every event it received kept for later.
struct Player {
    handle: NetHandle,
    id: u32,
    name: String,
    seen: Vec<Event>,
}

impl Player {
    fn log_in(net: &LoopbackNetwork, addr: SocketAddr, name: &str) -> Self {
        let handle = NetHandle::spawn(net.client());
        connect(&handle, addr, name);
        let Event::LoggedIn { id, name, .. } =
            wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. }))
        else {
            unreachable!()
        };
        Self {
            handle,
            id,
            name,
            seen: Vec::new(),
        }
    }

    fn drain(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(event) = self.handle.poll() {
            events.push(event);
        }
        self.seen.extend(events.iter().cloned());
        events
    }

    /// The last description the server announced for `channel`.
    fn description_of(&self, channel: &str) -> Option<String> {
        self.seen.iter().rev().find_map(|e| match e {
            Event::DescriptionChanged {
                channel: c,
                description,
            }
            | Event::ChannelCreated {
                channel: c,
                description,
            } if c == channel => Some(description.clone()),
            _ => None,
        })
    }
}

/// Feeds a Room its player's events and sends what it asks.
fn pump(player: &mut Player, room: &mut Room) {
    for event in player.drain() {
        room.handle(&event);
    }
    for command in room.take_commands() {
        player.handle.send(command);
    }
}

fn until(mut step: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !step() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn fever_rules() -> RoomRules {
    RoomRules {
        rule_set: RuleSetKind::Fever,
        seats: 3,
        options: RoomOptions {
            target_point: 90,
            margin_time: 96,
            color_count: ColorCount::Fixed(3),
            quick_drop: true,
            ..RoomRules::new(RuleSetKind::Fever, 3).options
        },
    }
}

#[test]
fn a_room_created_with_rules_and_a_password_lets_in_only_the_right_password() {
    let (net, _relay, addr) = start();
    let mut alice = Player::log_in(&net, addr, "alice");
    let mut bob = Player::log_in(&net, addr, "bob");

    let channel = new_friendly_room(&alice.name, alice.id, Some("hunter2"));
    // md5("hunter2" + "hunter2" + "pvs"), worked out with md5sum.
    assert!(channel.starts_with("PVSM0031alice"));
    assert!(channel.ends_with(":135480400a9e1b9932e6f6492782a2a2"));
    let rules = fever_rules();
    let mut alice_room = Room::new(rules.room_config(channel.clone(), Some(3), alice.id));
    until(|| {
        pump(&mut alice, &mut alice_room);
        bob.drain();
        bob.description_of(&channel)
            .is_some_and(|d| d.contains("current:1"))
    });

    // Bob reads the Room from the list, as the Rooms screen would.
    let listing = RoomListing::parse(&channel, &bob.description_of(&channel).unwrap())
        .expect("a listed friendly Room");
    assert!(listing.locked());
    assert_eq!(listing.rules, rules);
    assert_eq!(listing.first_to, Some(3));
    assert_eq!(listing.players, 1);
    assert_eq!(listing.scores, vec![("alice".to_owned(), 0)]);

    assert_eq!(listing.join(None, bob.id), Err(JoinRefused::PasswordNeeded));
    assert_eq!(
        listing.join(Some("hunter3"), bob.id),
        Err(JoinRefused::WrongPassword)
    );
    let config: RoomConfig = listing.join(Some("hunter2"), bob.id).unwrap();
    assert_eq!(config.channel, channel);
    assert_eq!(config.first_to, Some(3));
    assert_eq!(config.rules(), rules);

    let mut bob_room = Room::new(config);
    until(|| {
        pump(&mut alice, &mut alice_room);
        pump(&mut bob, &mut bob_room);
        alice_room.seat(1).name() == Some("bob") && bob_room.seat(1).name() == Some("alice")
    });
    assert_eq!(bob_room.state(), RoomState::Waiting);
}

#[test]
fn an_open_room_needs_no_password() {
    let (net, _relay, addr) = start();
    let mut alice = Player::log_in(&net, addr, "alice");
    let mut bob = Player::log_in(&net, addr, "bob");

    let channel = new_friendly_room(&alice.name, alice.id, None);
    assert!(
        channel.ends_with(':'),
        "an open Room's name ends at the colon"
    );
    let rules = RoomRules::new(RuleSetKind::Tsu, 2);
    let mut room = Room::new(rules.room_config(channel.clone(), None, alice.id));
    until(|| {
        pump(&mut alice, &mut room);
        bob.drain();
        bob.description_of(&channel)
            .is_some_and(|d| d.contains("current:1"))
    });
    let listing = RoomListing::parse(&channel, &bob.description_of(&channel).unwrap()).unwrap();
    assert!(!listing.locked());
    assert_eq!(listing.first_to, None);
    assert_eq!(listing.rules, rules);
    assert!(listing.join(None, bob.id).is_ok());
}

/// A player in the lobby, answering challenges.
struct Lobby {
    player: Player,
    challenges: Challenges,
    events: Vec<ChallengeEvent>,
}

impl Lobby {
    fn join(net: &LoopbackNetwork, addr: SocketAddr, name: &str) -> Self {
        let player = Player::log_in(net, addr, name);
        player.handle.send(Command::JoinLobby);
        let challenges = Challenges::new(
            ChannelKind::Chatroom.channel(LOBBY),
            player.id,
            player.name.clone(),
        );
        Self {
            player,
            challenges,
            events: Vec::new(),
        }
    }

    fn pump(&mut self) {
        for event in self.player.drain() {
            self.challenges.handle(&event);
        }
        self.flush();
    }

    fn flush(&mut self) {
        for command in self.challenges.take_commands() {
            self.player.handle.send(command);
        }
        self.events.extend(self.challenges.take_events());
    }

    /// The Room this player was told to open, if any yet.
    fn room_to_open(&self) -> Option<RoomConfig> {
        self.events.iter().find_map(|e| match e {
            ChallengeEvent::Play(config) => Some(config.clone()),
            _ => None,
        })
    }
}

/// Alice and Bob in the lobby, each seeing the other.
fn alice_and_bob_in_the_lobby(net: &LoopbackNetwork, addr: SocketAddr) -> (Lobby, Lobby) {
    let mut alice = Lobby::join(net, addr, "alice");
    let mut bob = Lobby::join(net, addr, "bob");
    let bob_id = bob.player.id;
    let alice_id = alice.player.id;
    until(|| {
        alice.pump();
        bob.pump();
        alice.challenges.can_challenge(bob_id) && bob.challenges.can_challenge(alice_id)
    });
    (alice, bob)
}

#[test]
fn an_accepted_challenge_opens_a_room_with_its_rules_and_first_to_for_both() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob_in_the_lobby(&net, addr);
    let rules = RoomRules {
        seats: 2,
        ..fever_rules()
    };
    assert!(
        alice
            .challenges
            .challenge(bob.player.id, rules, Some(3), None)
    );
    alice.flush();

    until(|| {
        alice.pump();
        bob.pump();
        !bob.events.is_empty()
    });
    let ChallengeEvent::Challenged { from, challenge } = bob.events[0].clone() else {
        panic!("expected a challenge, got {:?}", bob.events);
    };
    assert_eq!(from, alice.player.id);
    assert_eq!(challenge.rules, rules);
    assert_eq!(challenge.first_to, Some(3));
    assert!(challenge.room.starts_with("PVSM0031alice"));

    bob.challenges.accept();
    bob.flush();
    until(|| {
        alice.pump();
        bob.pump();
        alice.room_to_open().is_some()
    });
    assert!(
        alice
            .events
            .contains(&ChallengeEvent::Accepted { by: bob.player.id })
    );

    let alice_config = alice.room_to_open().unwrap();
    let bob_config = bob.room_to_open().expect("accepting opens the Room");
    for config in [&alice_config, &bob_config] {
        assert_eq!(config.channel, challenge.room);
        assert_eq!(config.rules(), rules);
        assert_eq!(config.first_to, Some(3));
    }

    let mut alice_room = Room::new(alice_config);
    let mut bob_room = Room::new(bob_config);
    until(|| {
        pump(&mut alice.player, &mut alice_room);
        pump(&mut bob.player, &mut bob_room);
        alice_room.seat(1).name() == Some("bob") && bob_room.seat(1).name() == Some("alice")
    });
}

#[test]
fn a_declined_challenge_tells_the_challenger_and_opens_nothing() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob_in_the_lobby(&net, addr);
    let rules = RoomRules::new(RuleSetKind::Tsu, 2);
    assert!(alice.challenges.challenge(bob.player.id, rules, None, None));
    alice.flush();
    until(|| {
        alice.pump();
        bob.pump();
        !bob.events.is_empty()
    });
    let ChallengeEvent::Challenged { challenge, .. } = &bob.events[0] else {
        panic!("expected a challenge, got {:?}", bob.events);
    };
    assert_eq!(challenge.first_to, None);
    // On the wire, exactly what a Legacy Client sends for default rules.
    let wire = format!("{}|rules:Tsu|default|Nplayers:2", challenge.room);
    assert!(
        bob.player
            .seen
            .iter()
            .any(|e| matches!(e, Event::PeerMessage { subchannel: 1, text, .. } if *text == wire))
    );

    bob.challenges.decline();
    bob.flush();
    until(|| {
        alice.pump();
        bob.pump();
        alice
            .events
            .contains(&ChallengeEvent::Declined { by: bob.player.id })
    });
    assert!(alice.room_to_open().is_none());
    assert!(bob.room_to_open().is_none());
    // Alice may challenge again.
    assert!(alice.challenges.can_challenge(bob.player.id));
}

#[test]
fn a_busy_player_turns_a_challenge_away_by_itself() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob_in_the_lobby(&net, addr);
    bob.challenges.set_auto_reject(true);
    bob.flush();
    until(|| {
        alice.pump();
        bob.pump();
        !alice.challenges.can_challenge(bob.player.id)
    });

    // A Legacy Client would not offer the challenge now; one sent anyway is
    // turned away.
    let rules = RoomRules::new(RuleSetKind::Tsu, 2);
    alice.player.handle.send(Command::SendPeer {
        channel: ChannelKind::Chatroom.channel(LOBBY),
        peer: bob.player.id,
        subchannel: puyovs_net::subchannel::channel::CHALLENGE,
        text: format!("PVSM0031alice00001999:|{}", rules.to_wire()),
    });
    until(|| {
        bob.pump();
        alice.player.drain().iter().any(
            |e| matches!(e, Event::PeerMessage { text, subchannel: 1, .. } if text == "autoreject"),
        )
    });
    assert!(
        !bob.events
            .iter()
            .any(|e| matches!(e, ChallengeEvent::Challenged { .. }))
    );
}
