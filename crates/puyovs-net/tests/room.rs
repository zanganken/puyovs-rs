//! The Room: Seat binding, select/choice/rematch, the seed, the Series and
//! disconnects, through net handles on one dev relay (loopback Transport),
//! each driving its own Match.

mod common;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use common::{TIMEOUT, connect, wait_for};
use puyovs_core::game::{
    Buttons, ColorCount, Driver, Phase, PreGame, RoomOptions, RuleSetKind, pregame_snapshot,
};
use puyovs_core::message::GameMessage;
use puyovs_net::friendly::RoomRules;
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::version::ChannelKind;
use puyovs_net::{
    CloseReason, Command, Event, NetHandle, RankedReply, Room, RoomConfig, RoomEvent, RoomState,
};
use puyovs_relay::{Relay, RunningRelay};

/// One client: its handle, its Room, and everything the Room did.
struct Client {
    handle: NetHandle,
    id: u32,
    room: Room,
    events: Vec<RoomEvent>,
    sent: Vec<Command>,
}

impl Client {
    /// Feeds the Room what the handle received and sends what it asks.
    fn pump(&mut self) {
        while let Some(event) = self.handle.poll() {
            self.room.handle(&event);
        }
        self.flush();
    }

    fn flush(&mut self) {
        for command in self.room.take_commands() {
            self.sent.push(command.clone());
            self.handle.send(command);
        }
        self.events.extend(self.room.take_events());
    }

    fn tick(&mut self, held: Buttons) {
        self.room.tick(held);
        self.flush();
    }

    fn saw(&self, wanted: impl Fn(&RoomEvent) -> bool) -> bool {
        self.events.iter().any(wanted)
    }

    fn sent_texts(&self) -> impl Iterator<Item = &str> {
        self.sent.iter().filter_map(|c| match c {
            Command::SendChannel { text, .. } | Command::SendPeer { text, .. } => {
                Some(text.as_str())
            }
            _ => None,
        })
    }

    fn phase(&self, seat: usize) -> Phase {
        self.room.current_match().unwrap().view().seat(seat).phase()
    }
}

fn start() -> (LoopbackNetwork, RunningRelay, SocketAddr) {
    let net = LoopbackNetwork::new();
    let addr: SocketAddr = "10.0.0.3:2424".parse().unwrap();
    let relay = Relay::new(net.listen(addr).unwrap()).spawn();
    (net, relay, addr)
}

fn options(color_count: ColorCount) -> RoomOptions {
    RoomOptions {
        color_count,
        ..RoomOptions::default()
    }
}

/// Logs in as `name` and creates-or-joins the friendly Room `room`.
fn join(
    net: &LoopbackNetwork,
    addr: SocketAddr,
    name: &str,
    room: &str,
    seats: usize,
    options: RoomOptions,
) -> Client {
    join_with(net, addr, name, |c| {
        c.channel = ChannelKind::FriendlyRoom.channel(room);
        c.seats = seats;
        c.options = options;
    })
}

/// Logs in as `name` and joins the Room `alice1` with a 2-Seat default
/// config changed by `edit`.
fn join_with(
    net: &LoopbackNetwork,
    addr: SocketAddr,
    name: &str,
    edit: impl FnOnce(&mut RoomConfig),
) -> Client {
    let handle = NetHandle::spawn(net.client());
    connect(&handle, addr, name);
    let Event::LoggedIn { id, .. } = wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. }))
    else {
        unreachable!()
    };
    let mut config = RoomConfig {
        channel: ChannelKind::FriendlyRoom.channel("alice1"),
        description: String::new(),
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seats: 2,
        spectate: false,
        character: 2,
        first_to: None,
        me: id,
    };
    edit(&mut config);
    let mut client = Client {
        handle,
        id,
        room: Room::new(config),
        events: Vec::new(),
        sent: Vec::new(),
    };
    client.flush();
    client
}

/// Pumps and ticks every client (holding `held(i)`) until `done`.
fn run(
    clients: &mut [&mut Client],
    held: impl Fn(usize, &Client) -> Buttons,
    mut done: impl FnMut(&mut [&mut Client]) -> bool,
) {
    let deadline = Instant::now() + TIMEOUT * 3;
    loop {
        for c in clients.iter_mut() {
            c.pump();
        }
        if done(clients) {
            return;
        }
        for (i, c) in clients.iter_mut().enumerate() {
            let buttons = held(i, c);
            c.tick(buttons);
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_micros(300));
    }
}

fn idle(_: usize, _: &Client) -> Buttons {
    Buttons::NONE
}

/// Alice creates the Room, then Bob joins it; both end up seated.
fn alice_and_bob(
    net: &LoopbackNetwork,
    addr: SocketAddr,
    seats: usize,
    options: RoomOptions,
) -> (Client, Client) {
    series(net, addr, seats, options, None)
}

fn series(
    net: &LoopbackNetwork,
    addr: SocketAddr,
    seats: usize,
    options: RoomOptions,
    first_to: Option<u32>,
) -> (Client, Client) {
    let mut alice = join_with(net, addr, "alice", |c| {
        c.seats = seats;
        c.options = options;
        c.first_to = first_to;
    });
    run(&mut [&mut alice], idle, |c| {
        c[0].room.local_seat().is_some()
    });
    let mut bob = join_with(net, addr, "bob", |c| {
        c.seats = seats;
        c.options = options;
        c.first_to = first_to;
    });
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.seat(1).name() == Some("bob") && c[1].room.local_seat().is_some()
    });
    (alice, bob)
}

/// Both press Rematch (Bob once Alice's arrives) and pick colours if asked,
/// until the Match is on for both.
fn play_next_match(alice: &mut Client, bob: &mut Client) {
    assert!(alice.room.rematch());
    run(&mut [alice, bob], idle, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        playing(c);
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });
}

fn playing(clients: &mut [&mut Client]) {
    for c in clients.iter_mut() {
        if c.room.state() == RoomState::PickingColors && c.room.seat(0).color_pick().is_none() {
            c.room.pick_colors(3);
        }
    }
}

#[test]
fn seats_are_bound_from_status_bytes_with_each_client_at_seat_0() {
    let (net, _relay, addr) = start();
    let (alice, bob) = alice_and_bob(&net, addr, 2, RoomOptions::default());

    assert_eq!(alice.room.seat(0).peer_id(), Some(alice.id));
    assert_eq!(alice.room.seat(1).peer_id(), Some(bob.id));
    assert_eq!(bob.room.seat(0).peer_id(), Some(bob.id));
    assert_eq!(bob.room.seat(1).peer_id(), Some(alice.id));
    // The first in the Room can press Rematch; the joiner waits for it.
    assert_eq!(alice.room.state(), RoomState::Idle);
    assert_eq!(bob.room.state(), RoomState::Waiting);
    assert!(!bob.room.can_rematch());
}

#[test]
fn a_full_room_turns_the_joiner_away() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, RoomOptions::default());
    let mut carol = join(&net, addr, "carol", "alice1", 2, RoomOptions::default());
    run(&mut [&mut alice, &mut bob, &mut carol], idle, |c| {
        c[2].room.state() == RoomState::Closed(CloseReason::RoomFull)
    });
    assert!(alice.room.seat(1).name() == Some("bob"));
}

#[test]
fn character_select_and_choice_reach_the_other_seat() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, RoomOptions::default());

    bob.room.select_character(5);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.seat(1).choosing_character()
    });
    assert_eq!(alice.room.seat(1).character(), 5);

    bob.room.choose_character(7);
    alice.room.choose_character(3);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.seat(1).character() == 7 && c[1].room.seat(1).character() == 3
    });
    assert!(!alice.room.seat(1).choosing_character());
}

/// The acceptance scenario: two handles bind Seats, choose characters,
/// pick colours, agree a seed, play a Tsu Match to a result, and rematch
/// with the Series wins carried.
#[test]
fn two_handles_play_a_tsu_match_to_a_result_and_rematch_with_wins_carried() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, options(ColorCount::PlayersChoose));
    alice.room.choose_character(3);
    bob.room.choose_character(7);

    assert!(alice.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        c[0].room.state() == RoomState::PickingColors
            && c[1].room.state() == RoomState::PickingColors
    });
    // Players choose colours in a colorselect Room: Bob takes 5 colours.
    alice.room.pick_colors(2);
    bob.room.pick_colors(3);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });

    let a = alice.room.match_setup().unwrap().clone();
    let b = bob.room.match_setup().unwrap().clone();
    // The seed is the proposal of the lowest peer id, Alice's.
    assert!(alice.id < bob.id);
    assert_eq!(a.seed, b.seed);
    assert!(
        alice
            .sent_texts()
            .any(|t| t == format!("rematch|{}|0|{}|{}", a.seed, alice.id, bob.id))
    );
    // Each client sees itself at Seat 0, the other at Seat 1.
    assert_eq!((a.seats[0].peer_id, a.seats[1].peer_id), (alice.id, bob.id));
    assert_eq!((b.seats[0].peer_id, b.seats[1].peer_id), (bob.id, alice.id));
    assert_eq!((a.seats[0].character, a.seats[1].character), (3, 7));
    assert_eq!((a.seats[0].colors, a.seats[1].colors), (4, 5));
    assert_eq!((b.seats[0].colors, b.seats[1].colors), (5, 4));

    // Alice drops every piece straight down and tops out; Bob waits.
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c.iter().all(|c| c.saw(|e| *e == RoomEvent::MatchOver))
    });
    assert!(bob.saw(|e| *e
        == RoomEvent::MatchWon {
            seat: 0,
            counted: true
        }));
    assert!(alice.saw(|e| *e
        == RoomEvent::MatchWon {
            seat: 1,
            counted: true
        }));
    assert_eq!(
        (alice.room.seat(0).wins(), alice.room.seat(1).wins()),
        (0, 1)
    );
    assert_eq!((bob.room.seat(0).wins(), bob.room.seat(1).wins()), (1, 0));
    // Both Remote Seats agree with the Local ones.
    let lost = |c: &Client, seat| c.room.current_match().unwrap().view().seat(seat).lost();
    assert!(lost(&alice, 0) && lost(&bob, 1));

    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.state() == RoomState::Idle && c[1].room.state() == RoomState::Idle
    });
    assert!(alice.saw(|e| *e == RoomEvent::BetweenPoints));

    // The rematch: Bob's `rematch` carries his win, and nobody's count resets.
    let first_seed = a.seed;
    assert!(bob.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        if c[0].room.can_rematch() {
            assert!(c[0].room.rematch());
        }
        playing(c);
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });
    assert!(
        bob.sent_texts()
            .any(|t| t.starts_with("rematch|") && t.split('|').nth(2) == Some("1"))
    );
    assert_eq!(
        (alice.room.seat(0).wins(), alice.room.seat(1).wins()),
        (0, 1)
    );
    assert_eq!((bob.room.seat(0).wins(), bob.room.seat(1).wins()), (1, 0));
    let a2 = alice.room.match_setup().unwrap();
    assert_eq!(a2.seed, bob.room.match_setup().unwrap().seed);
    assert_ne!(a2.seed, first_seed, "each Match has a fresh seed");
}

#[test]
fn the_series_ends_at_its_win_count() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = series(&net, addr, 2, options(ColorCount::Fixed(4)), Some(1));
    play_next_match(&mut alice, &mut bob);
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c[0].room.state() == RoomState::Idle && c[1].room.state() == RoomState::Idle
    });
    assert!(bob.saw(|e| *e == RoomEvent::SeriesWon { seat: 0 }));
    assert!(alice.saw(|e| *e == RoomEvent::SeriesWon { seat: 1 }));
    assert_eq!(bob.room.series_winner(), Some(0));
    assert!(!alice.room.can_rematch() && !bob.room.can_rematch());
}

#[test]
fn rooms_of_more_than_10_seats_send_no_m() {
    for (seats, sends_m) in [(10, true), (11, false)] {
        let (net, _relay, addr) = start();
        let (mut alice, mut bob) = alice_and_bob(&net, addr, seats, options(ColorCount::Fixed(4)));
        play_next_match(&mut alice, &mut bob);
        let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
        run(&mut [&mut alice, &mut bob], alice_holds, |c| {
            c[0].room.current_match().unwrap().view().seat(0).turns() >= 2
        });
        assert!(alice.sent_texts().any(|t| t.starts_with("p|")));
        assert_eq!(
            alice.sent_texts().any(|t| t.starts_with("m|")),
            sends_m,
            "{seats} Seats"
        );
    }
}

/// Bob stops answering mid-Match, so Alice stalls on his missing
/// confirmations; when he leaves, his Seat loses, Alice's wait ends and she
/// wins, but a win nobody lost to isn't counted.
#[test]
fn a_peer_leaving_mid_match_loses_its_seat_and_unblocks_waits() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, options(ColorCount::Fixed(4)));
    play_next_match(&mut alice, &mut bob);

    // Bob's client freezes: Alice drops pieces until she waits on Bob.
    let mut stalled = 0;
    run(
        &mut [&mut alice],
        |_, _| Buttons::DOWN,
        |c| {
            if c[0].phase(0) == Phase::WaitConfirmGarbage {
                stalled += 1;
            }
            stalled > 300
        },
    );
    let turns = alice.room.current_match().unwrap().view().seat(0).turns();

    bob.room.leave();
    bob.flush();
    run(
        &mut [&mut alice],
        |_, _| Buttons::DOWN,
        |c| {
            c[0].saw(|e| matches!(e, RoomEvent::Unseated { seat: 1, .. }))
                && c[0].saw(|e| *e == RoomEvent::MatchOver)
        },
    );
    let view = alice.room.current_match().unwrap().view();
    assert!(view.seat(1).lost());
    assert!(view.seat(0).won());
    assert_ne!(view.seat(0).phase(), Phase::WaitConfirmGarbage);
    assert!(view.seat(0).turns() >= turns);
    assert!(alice.saw(|e| *e
        == RoomEvent::MatchWon {
            seat: 0,
            counted: false
        }));
    assert_eq!(alice.room.seat(0).wins(), 0);
    assert_eq!(alice.room.seat(1).peer_id(), None);
}

/// Carol and Alice press Rematch; Bob never does. When he leaves, nobody
/// waits on him and the Match starts.
#[test]
fn a_peer_leaving_ends_the_wait_for_its_rematch() {
    let (net, _relay, addr) = start();
    let fixed = options(ColorCount::Fixed(4));
    let mut alice = join(&net, addr, "alice", "alice1", 3, fixed);
    run(&mut [&mut alice], idle, |c| {
        c[0].room.local_seat().is_some()
    });
    let mut bob = join(&net, addr, "bob", "alice1", 3, fixed);
    let mut carol = join(&net, addr, "carol", "alice1", 3, fixed);
    run(&mut [&mut alice, &mut bob, &mut carol], idle, |c| {
        c[0].room.seat(2).name().is_some() && c.iter().all(|c| c.room.local_seat().is_some())
    });
    assert!(alice.room.rematch());
    run(&mut [&mut alice, &mut bob, &mut carol], idle, |c| {
        if c[2].room.can_rematch() {
            assert!(c[2].room.rematch());
        }
        c[0].room.seat(2).rematch() || c[0].room.seat(1).rematch()
    });
    run(&mut [&mut alice, &mut carol], idle, |c| {
        c[0].room.state() == RoomState::Rematching && c[1].room.state() == RoomState::Rematching
    });
    assert_eq!(alice.room.state(), RoomState::Rematching);

    bob.room.leave();
    bob.flush();
    run(&mut [&mut alice, &mut carol], idle, |c| {
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });
    let setup = alice.room.match_setup().unwrap();
    assert_eq!(setup.seats.iter().filter(|s| s.active).count(), 2);
}

#[test]
fn losing_the_server_loses_the_match_in_progress() {
    let (net, relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, options(ColorCount::Fixed(4)));
    play_next_match(&mut alice, &mut bob);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.current_match().unwrap().view().tick() > 10
    });

    drop(relay);
    run(&mut [&mut alice], idle, |c| {
        c[0].room.state() == RoomState::Closed(CloseReason::ServerLost)
    });
    assert!(alice.saw(|e| *e == RoomEvent::MatchLost));
    assert!(alice.saw(|e| *e == RoomEvent::Closed(CloseReason::ServerLost)));
}

/// Alice's client lags: Bob picks colours and plays two turns before
/// Alice's Match starts. Alice waits for his pick, and his turns are kept
/// for her Match rather than lost.
#[test]
fn what_a_peer_sends_before_this_clients_match_starts_is_kept_for_it() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, RoomOptions::default());
    assert!(alice.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        c[0].room.state() == RoomState::PickingColors
            && c[1].room.state() == RoomState::PickingColors
    });
    alice.room.pick_colors(2);
    alice.flush();
    // Nobody starts before Bob has picked.
    let mut ticks = 0;
    run(&mut [&mut alice, &mut bob], idle, |_| {
        ticks += 1;
        ticks > 200
    });
    assert_eq!(alice.room.state(), RoomState::PickingColors);
    // Alice stops; Bob picks and plays two turns alone.
    let mut bob_picked = false;
    run(
        &mut [&mut bob],
        |_, _| Buttons::DOWN,
        |c| {
            if !bob_picked && c[0].room.seat(1).color_pick().is_some() {
                c[0].room.pick_colors(0);
                bob_picked = true;
            }
            c[0].room.state() == RoomState::Playing
                && c[0].room.current_match().unwrap().view().seat(0).turns() >= 2
        },
    );
    // Alice catches up.
    run(&mut [&mut alice], idle, |c| {
        c[0].room.state() == RoomState::Playing
            && c[0].room.current_match().unwrap().view().seat(1).turns() >= 2
    });
    assert_eq!(alice.room.match_setup().unwrap().seats[1].colors, 3);
}

/// A newcomer learns each player's character, rematch and wins from their
/// `update` (Build 31's order), and gets their `spectate|` snapshot.
#[test]
fn a_newcomer_gets_each_players_update_and_snapshot() {
    let (net, _relay, addr) = start();
    let fixed = options(ColorCount::Fixed(4));
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 3, fixed);
    bob.room.choose_character(9);
    play_next_match(&mut alice, &mut bob);
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c[1].room.state() == RoomState::Idle
    });
    assert!(bob.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.seat(1).rematch()
    });

    let mut carol = join(&net, addr, "carol", "alice1", 3, fixed);
    let carol_id = carol.id;
    run(&mut [&mut alice, &mut bob, &mut carol], idle, |c| {
        c[2].room.seat(2).rematch()
            && c[2].room.local_seat().is_some()
            && sent_to(c[1], carol_id).len() >= 2
    });
    // Carol sits at 0, then Alice and Bob in join order.
    assert_eq!(carol.room.seat(1).name(), Some("alice"));
    assert_eq!(carol.room.seat(2).wins(), 1);
    assert_eq!(carol.room.seat(2).character(), 9);
    assert!(!carol.room.seat(1).rematch());
    let update = bob
        .sent_texts()
        .find(|t| t.starts_with("update|"))
        .unwrap()
        .to_owned();
    let proposed = update.split('|').nth(3).unwrap();
    assert_eq!(update, format!("update|9|1|{proposed}|1"));
    assert!(bob.sent.iter().any(|c| matches!(c,
        Command::SendPeer { peer, text, .. } if *peer == carol.id && text.starts_with("spectate|"))));
}

/// What `from` sent the peer `to`, in order.
fn sent_to(from: &Client, to: u32) -> Vec<&str> {
    from.sent
        .iter()
        .filter_map(|c| match c {
            Command::SendPeer { peer, text, .. } if *peer == to => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn pregame_text(rule_set: RuleSetKind, options: RoomOptions, state: PreGame) -> String {
    GameMessage::Spectate(Box::new(pregame_snapshot(rule_set, &options, state))).to_text()
}

/// Before any Match, a newcomer gets the player's `update` and then its
/// pre-game `spectate|` snapshot, as Legacy sends it: the Seat as Legacy
/// creates it, with the seed the Room drew for itself.
#[test]
fn a_newcomer_to_a_waiting_room_gets_the_pregame_snapshot() {
    let (net, _relay, addr) = start();
    let fixed = options(ColorCount::Fixed(3));
    let mut alice = join_with(&net, addr, "alice", |c| {
        c.rule_set = RuleSetKind::EndlessFeverVs;
        c.options = fixed;
    });
    run(&mut [&mut alice], idle, |c| {
        c[0].room.local_seat().is_some()
    });
    let mut bob = join_with(&net, addr, "bob", |c| {
        c.rule_set = RuleSetKind::EndlessFeverVs;
        c.options = fixed;
    });
    let bob_id = bob.id;
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[1].room.seat(1).name() == Some("alice") && sent_to(c[0], bob_id).len() >= 2
    });

    let to_bob = sent_to(&alice, bob.id);
    assert_eq!(to_bob.len(), 2, "{to_bob:?}");
    assert!(to_bob[0].starts_with("update|"), "{to_bob:?}");
    let Ok(GameMessage::Spectate(snapshot)) = GameMessage::parse(to_bob[1]) else {
        panic!("not a snapshot: {}", to_bob[1]);
    };
    let seed = snapshot.seed as u32;
    assert!(seed < 100_000);
    assert_eq!(
        to_bob[1],
        pregame_text(
            RuleSetKind::EndlessFeverVs,
            fixed,
            PreGame::Waiting { seed }
        )
    );
}

/// In the first colour pick, the snapshot carries the agreed seed and the
/// pick made.
#[test]
fn a_newcomer_during_the_first_colour_pick_gets_its_snapshot() {
    let (net, _relay, addr) = start();
    let choose = options(ColorCount::PlayersChoose);
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 3, choose);
    assert!(alice.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        c[0].room.state() == RoomState::PickingColors
    });
    alice.room.pick_colors(4);
    alice.flush();
    // No Tick passes while Carol joins, so the pick is still on.
    let mut carol = join(&net, addr, "carol", "alice1", 3, choose);
    let deadline = Instant::now() + TIMEOUT;
    while sent_to(&alice, carol.id).len() < 2 {
        for c in [&mut alice, &mut bob, &mut carol] {
            c.pump();
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(alice.room.state(), RoomState::PickingColors);

    let proposal = |c: &Client| -> u32 {
        let rematch = c.sent_texts().find(|t| t.starts_with("rematch|")).unwrap();
        rematch.split('|').nth(1).unwrap().parse().unwrap()
    };
    let seed = if alice.id < bob.id {
        proposal(&alice)
    } else {
        proposal(&bob)
    };
    let to_carol = sent_to(&alice, carol.id);
    assert!(to_carol[0].starts_with("update|"), "{to_carol:?}");
    assert_eq!(
        to_carol[1],
        pregame_text(
            RuleSetKind::Tsu,
            choose,
            PreGame::PickingColors {
                seed,
                highlight: 4,
                picked: true,
                colors_before_menu: None,
            }
        )
    );
}

/// During the colour pick before a later Match, the snapshot is Legacy's
/// reset Seat, not the finished Match's: PICKCOLORS, the newly agreed seed,
/// the menu where the last pick left it, and the previous Match's colours
/// until the menu sets them.
#[test]
fn a_newcomer_during_a_later_colour_pick_gets_the_reset_snapshot() {
    let (net, _relay, addr) = start();
    let choose = options(ColorCount::PlayersChoose);
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 3, choose);
    // The first Match, with the pick 3 (5 colours).
    play_next_match(&mut alice, &mut bob);
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c[1].room.state() == RoomState::Idle
    });
    assert!(bob.room.rematch());
    run(&mut [&mut alice, &mut bob], idle, |c| {
        if c[0].room.can_rematch() {
            assert!(c[0].room.rematch());
        }
        c[0].room.state() == RoomState::PickingColors
    });
    // No Tick passes while Carol joins, so the pick has just begun.
    let mut carol = join(&net, addr, "carol", "alice1", 3, choose);
    let deadline = Instant::now() + TIMEOUT;
    while sent_to(&alice, carol.id).len() < 2 {
        for c in [&mut alice, &mut bob, &mut carol] {
            c.pump();
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(alice.room.state(), RoomState::PickingColors);

    let proposal = |c: &Client| -> u32 {
        let rematch = c
            .sent_texts()
            .filter(|t| t.starts_with("rematch|"))
            .last()
            .unwrap();
        rematch.split('|').nth(1).unwrap().parse().unwrap()
    };
    let seed = if alice.id < bob.id {
        proposal(&alice)
    } else {
        proposal(&bob)
    };
    let to_carol = sent_to(&alice, carol.id);
    assert!(to_carol[0].starts_with("update|"), "{to_carol:?}");
    assert_eq!(to_carol.len(), 2, "{to_carol:?}");
    assert_eq!(
        to_carol[1],
        pregame_text(
            RuleSetKind::Tsu,
            choose,
            PreGame::PickingColors {
                seed,
                highlight: 3,
                picked: false,
                colors_before_menu: Some(5),
            }
        )
    );
}

/// A Spectator binds every player from Seat 0, plays no Seat, and watches
/// the Match from the players' messages.
#[test]
fn a_spectator_watches_the_match_without_a_seat() {
    let (net, _relay, addr) = start();
    let fixed = options(ColorCount::Fixed(4));
    let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, fixed);
    let mut carol = join_with(&net, addr, "carol", |c| {
        c.options = fixed;
        c.spectate = true;
    });
    run(&mut [&mut alice, &mut bob, &mut carol], idle, |c| {
        c[2].room.seat(1).name().is_some()
    });
    assert_eq!(carol.room.seat(0).name(), Some("alice"));
    assert_eq!(carol.room.seat(1).name(), Some("bob"));
    assert_eq!(carol.room.local_seat(), None);
    assert!(!carol.room.rematch());

    assert!(alice.room.rematch());
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob, &mut carol], alice_holds, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        c[2].saw(|e| *e == RoomEvent::MatchOver)
    });
    let setup = carol.room.match_setup().unwrap();
    assert!(setup.seats.iter().all(|s| s.driver == Driver::Remote));
    assert_eq!(setup.seed, alice.room.match_setup().unwrap().seed);
    assert!(carol.saw(|e| *e
        == RoomEvent::MatchWon {
            seat: 1,
            counted: true
        }));
    assert_eq!(carol.room.state(), RoomState::Rematching);
}

fn ranked(net: &LoopbackNetwork, addr: SocketAddr, first_to: u32) -> (Client, Client) {
    let config = |c: &mut RoomConfig| {
        c.channel = ChannelKind::RankedTsu.channel("alice_vs_bob");
        c.options = options(ColorCount::Fixed(4));
        c.first_to = Some(first_to);
    };
    let mut alice = join_with(net, addr, "alice", config);
    run(&mut [&mut alice], idle, |c| {
        c[0].room.local_seat().is_some()
    });
    let mut bob = join_with(net, addr, "bob", config);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.seat(1).name() == Some("bob") && c[1].room.local_seat().is_some()
    });
    (alice, bob)
}

fn sent(client: &Client, wanted: &Command) -> usize {
    client.sent.iter().filter(|c| *c == wanted).count()
}

/// Ranked, as in Legacy: Rematch presses itself 5 s after the opponent is
/// seated, every Rematch tells the queue (`accept`), and the loser reports
/// the point (`score`).
#[test]
fn a_ranked_room_rematches_by_itself_and_reports_to_the_queue() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = ranked(&net, addr, 2);
    let started = Instant::now();
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });
    assert!(started.elapsed() < TIMEOUT);
    assert_eq!(sent(&alice, &Command::RankedAccept), 1);
    assert_eq!(sent(&bob, &Command::RankedAccept), 1);
    assert!(!alice.room.can_quit() && !bob.room.can_quit());

    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c.iter().all(|c| c.saw(|e| *e == RoomEvent::MatchOver))
    });
    assert_eq!(sent(&alice, &Command::RankedScore), 1);
    assert_eq!(sent(&bob, &Command::RankedScore), 0);

    // The next point starts by itself too.
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c.iter()
            .all(|c| c.room.state() == RoomState::Playing && sent(c, &Command::RankedAccept) == 2)
    });
    // A ranked Room keeps the server's description.
    assert!(!alice.sent.iter().chain(&bob.sent).any(
        |c| matches!(c, Command::ChangeDescription { description, .. } if !description.is_empty())
    ));
}

#[test]
fn a_ranked_series_ends_when_the_server_says_so() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = ranked(&net, addr, 1);
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
    });
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c.iter()
            .all(|c| c.saw(|e| matches!(e, RoomEvent::SeriesWon { .. })))
    });
    let cleared = Command::ChangeDescription {
        channel: ChannelKind::RankedTsu.channel("alice_vs_bob"),
        description: String::new(),
    };
    assert_eq!(sent(&bob, &cleared), 1);
    assert!(!bob.room.can_rematch());

    bob.room.handle(&Event::Ranked(RankedReply::SeriesEnded));
    bob.flush();
    assert_eq!(
        bob.room.state(),
        RoomState::Closed(CloseReason::SeriesEnded)
    );
    assert!(bob.saw(|e| *e == RoomEvent::Closed(CloseReason::SeriesEnded)));
    assert!(matches!(
        bob.sent.last(),
        Some(Command::LeaveChannel { .. })
    ));
}

/// The winner (here the highest peer id) updates the Room's description
/// between points, with each player's wins.
#[test]
fn a_friendly_rooms_description_follows_its_seats_and_wins() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = series(&net, addr, 2, options(ColorCount::Fixed(4)), Some(3));
    let described = |c: &Client, part: &str| {
        c.sent.iter().any(|cmd| {
            matches!(cmd, Command::ChangeDescription { description, .. } if description.contains(part))
        })
    };
    assert!(described(&alice, "|current:1|"));
    assert!(described(&bob, "|current:2|"));
    assert!(described(&bob, "|firstTo:3|"));

    play_next_match(&mut alice, &mut bob);
    let alice_holds = |i: usize, _: &Client| if i == 0 { Buttons::DOWN } else { Buttons::NONE };
    run(&mut [&mut alice, &mut bob], alice_holds, |c| {
        c[1].room.state() == RoomState::Idle
    });
    assert!(alice.id < bob.id);
    assert!(described(&bob, "|currentscore:bob - 1\nalice - 0\n"));

    // The last player out takes the Room off the list.
    run(&mut [&mut alice, &mut bob], idle, |c| {
        c[0].room.state() == RoomState::Idle
    });
    bob.room.leave();
    bob.flush();
    run(&mut [&mut alice], idle, |c| {
        c[0].room.seat(1).name().is_none()
    });
    alice.room.leave();
    alice.flush();
    assert!(matches!(
        alice.sent[alice.sent.len() - 2..],
        [
            Command::ChangeDescription { ref description, .. },
            Command::LeaveChannel { .. }
        ] if description.is_empty()
    ));
}

/// Both press Rematch; returns whether either Room went through the colour
/// pick before the Match was on for both.
fn rematch_and_see_pick(alice: &mut Client, bob: &mut Client) -> bool {
    assert!(alice.room.rematch());
    run(&mut [alice, bob], idle, |c| {
        if c[1].room.can_rematch() {
            assert!(c[1].room.rematch());
        }
        c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
            || c[0].room.state() == RoomState::PickingColors
            || c[1].room.state() == RoomState::PickingColors
    });
    let picked = alice.room.state() == RoomState::PickingColors
        || bob.room.state() == RoomState::PickingColors;
    if picked {
        alice.room.pick_colors(2);
        bob.room.pick_colors(2);
        run(&mut [alice, bob], idle, |c| {
            c[0].room.state() == RoomState::Playing && c[1].room.state() == RoomState::Playing
        });
    }
    picked
        || alice.saw(|e| matches!(e, RoomEvent::PickingColors))
        || bob.saw(|e| matches!(e, RoomEvent::PickingColors))
}

/// Legacy asks for a pick only when the Room's rules say so (`colors:0`, the
/// `colorselect` option, or a `colors` outside 3-5, which keeps
/// `pickColors` on); Rooms made with the defaults or with 3-5 colours fix
/// the count and start the Match at once.
#[test]
fn only_a_room_that_asks_for_a_colour_pick_shows_the_menu() {
    for (rules, menu) in [
        ("rules:Tsu|default|Nplayers:2", false),
        ("rules:Fever|default|Nplayers:2", false),
        ("rules:Tsu|colors:3|Nplayers:2", false),
        ("rules:Tsu|colors:4|Nplayers:2", false),
        ("rules:Tsu|colors:5|Nplayers:2", false),
        ("rules:Tsu|colors:0|Nplayers:2", true),
        ("rules:Tsu|colors:6|Nplayers:2", true),
    ] {
        let (net, _relay, addr) = start();
        let options = RoomRules::parse(rules).options;
        let (mut alice, mut bob) = alice_and_bob(&net, addr, 2, options);
        assert_eq!(
            rematch_and_see_pick(&mut alice, &mut bob),
            menu,
            "colour menu for {rules}"
        );
    }
}

/// A Room opened from the ranked queue plays with the rule set's defaults:
/// no pick.
#[test]
fn a_ranked_room_starts_its_match_without_a_colour_pick() {
    let (net, _relay, addr) = start();
    let (mut alice, mut bob) = ranked(&net, addr, 1);
    assert!(!rematch_and_see_pick(&mut alice, &mut bob));
}
