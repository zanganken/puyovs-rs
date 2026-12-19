//! The ranked queue: counts, find-match, the replies Legacy reads and
//! Start for the next Match, through net handles. The dev relay keeps queue
//! counts and answers `empty` but never pairs anyone (it has no ranked), so
//! a pairing and what follows come from a scripted server playing the
//! closed server's side with the replies the Legacy Client reads.

mod common;

use std::net::SocketAddr;

use common::{SECRET_MD5, ScriptedServer, connect, wait_for};
use puyovs_core::game::RuleSetKind;
use puyovs_net::friendly::RoomRules;
use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::ranked::{RankedConfig, RankedEvent, RankedQueue, RankedState};
use puyovs_net::subchannel::server;
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::{Command, Event, NetHandle, RankedMatch, RankedReply, RankedRules};
use puyovs_relay::{Relay, RunningRelay};

fn start() -> (LoopbackNetwork, RunningRelay, SocketAddr) {
    let net = LoopbackNetwork::new();
    let addr: SocketAddr = "10.0.0.5:2424".parse().unwrap();
    let relay = Relay::new(net.listen(addr).unwrap()).spawn();
    (net, relay, addr)
}

fn log_in(net: &LoopbackNetwork, addr: SocketAddr, name: &str) -> (NetHandle, u32) {
    let handle = NetHandle::spawn(net.client());
    connect(&handle, addr, name);
    let Event::LoggedIn { id, .. } = wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. }))
    else {
        unreachable!()
    };
    (handle, id)
}

fn count(handle: &NetHandle) -> (u32, u32) {
    handle.send(Command::RankedCount);
    match wait_for(handle, |e| matches!(e, Event::RankedCount { .. })) {
        Event::RankedCount { tsu, fever } => (tsu, fever),
        _ => unreachable!(),
    }
}

fn waiting(handle: &NetHandle) {
    wait_for(handle, |e| *e == Event::Ranked(RankedReply::Waiting));
}

#[test]
fn the_relay_counts_each_queue_and_answers_find_with_empty() {
    let (net, _relay, addr) = start();
    let (alice, _) = log_in(&net, addr, "alice");
    let (bob, _) = log_in(&net, addr, "bob");
    let (carol, _) = log_in(&net, addr, "carol");
    let (dave, _) = log_in(&net, addr, "dave");
    assert_eq!(count(&dave), (0, 0));

    alice.send(Command::EnterRankedQueue(RankedRules::Tsu));
    waiting(&alice);
    bob.send(Command::EnterRankedQueue(RankedRules::Tsu));
    waiting(&bob);
    carol.send(Command::EnterRankedQueue(RankedRules::Fever));
    waiting(&carol);
    assert_eq!(count(&dave), (2, 1));

    alice.send(Command::FindRankedMatch(RankedRules::Tsu));
    waiting(&alice);

    alice.send(Command::RankedQuit);
    drop(carol);
    // Ask until both have gone (the quit and the hang-up are not answered).
    let deadline = std::time::Instant::now() + common::TIMEOUT;
    while count(&dave) != (1, 0) {
        assert!(
            std::time::Instant::now() < deadline,
            "the queues never shrank"
        );
    }
}

fn scripted() -> (LoopbackNetwork, NetHandle, ScriptedServer) {
    let net = LoopbackNetwork::new();
    let mut server = ScriptedServer::listen(&net);
    let handle = NetHandle::spawn(net.client());
    connect(&handle, server.addr(), "alice");
    server.accept(7);
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 7,
            subchannel: server::LOGIN,
            text: format!("alice|{SECRET_MD5}"),
        }
    );
    server.reply(server::LOGIN, "ok:0");
    let ClientPacket::Name { name, .. } = server.expect() else {
        panic!("expected the name request")
    };
    server.send(ServerPacket::NameAccepted {
        name,
        old_name: String::new(),
    });
    wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. }));
    server.expect(); // the MOTD request
    (net, handle, server)
}

fn expect_server(server: &mut ScriptedServer, subchannel: u8, text: &str) {
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 7,
            subchannel,
            text: text.into(),
        }
    );
}

#[test]
fn the_queue_requests_and_the_replies_legacy_reads_are_typed() {
    let (_net, handle, mut server) = scripted();

    handle.send(Command::FindRankedMatch(RankedRules::Fever));
    expect_server(&mut server, server::MATCH, "find|1");
    handle.send(Command::RankedAccept);
    expect_server(&mut server, server::MATCH, "accept");
    handle.send(Command::RankedScore);
    expect_server(&mut server, server::MATCH, "score");
    handle.send(Command::RankedQuit);
    expect_server(&mut server, server::MATCH, "quit");

    server.reply(server::INFO, "20|14|6");
    assert_eq!(
        wait_for(&handle, |e| matches!(e, Event::RankedCount { .. })),
        Event::RankedCount { tsu: 14, fever: 6 }
    );
    for (text, reply) in [
        ("empty", RankedReply::Waiting),
        (
            "match|PVST31alicebob|bob|1523|80|12|9|3",
            RankedReply::Matched(RankedMatch {
                channel: "PVST31alicebob".into(),
                opponent: "bob".into(),
                rating: "1523".into(),
                deviation: "80".into(),
                wins: 12,
                losses: 9,
                first_to: 3,
            }),
        ),
        ("end", RankedReply::SeriesEnded),
        (
            "result|1540|78",
            RankedReply::Rating {
                rating: "1540".into(),
                deviation: "78".into(),
            },
        ),
    ] {
        server.reply(server::MATCH, text);
        assert_eq!(
            wait_for(&handle, |e| matches!(e, Event::Ranked(_))),
            Event::Ranked(reply)
        );
    }
    // `match` with the wrong number of fields is not read, as in Legacy.
    server.reply(server::MATCH, "match|PVST31x|bob");
    assert_eq!(
        wait_for(&handle, |e| matches!(
            e,
            Event::Ranked(_) | Event::ServerMessage { .. }
        )),
        Event::ServerMessage {
            subchannel: server::MATCH,
            text: "match|PVST31x|bob".into()
        }
    );
}

/// The queue's side of a ranked session, ticked like the app does.
struct Session {
    handle: NetHandle,
    queue: RankedQueue,
    events: Vec<RankedEvent>,
    sent: Vec<Command>,
}

impl Session {
    fn new(handle: NetHandle, me: u32, rules: RankedRules) -> Self {
        let mut session = Self {
            handle,
            queue: RankedQueue::new(RankedConfig {
                rules,
                me,
                name: "alice".into(),
                character: 5,
            }),
            events: Vec::new(),
            sent: Vec::new(),
        };
        session.flush();
        session
    }

    fn flush(&mut self) {
        for command in self.queue.take_commands() {
            self.sent.push(command.clone());
            self.handle.send(command);
        }
        self.events.extend(self.queue.take_events());
    }

    fn pump_until(&mut self, wanted: impl Fn(&RankedEvent) -> bool) {
        let deadline = std::time::Instant::now() + common::TIMEOUT;
        while !self.events.iter().any(&wanted) {
            while let Some(event) = self.handle.poll() {
                self.queue.handle(&event);
            }
            self.flush();
            assert!(std::time::Instant::now() < deadline, "timed out");
        }
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.queue.tick();
            self.flush();
        }
    }

    fn finds(&self) -> usize {
        self.sent
            .iter()
            .filter(|c| matches!(c, Command::FindRankedMatch(_)))
            .count()
    }
}

#[test]
fn the_queue_asks_for_an_opponent_every_15_seconds_while_waiting() {
    let (net, _relay, addr) = start();
    let (handle, id) = log_in(&net, addr, "alice");
    let mut alice = Session::new(handle, id, RankedRules::Tsu);
    assert_eq!(
        alice.sent,
        vec![Command::EnterRankedQueue(RankedRules::Tsu)]
    );
    alice.pump_until(|e| *e == RankedEvent::Waiting);
    assert_eq!(alice.queue.state(), RankedState::Searching);

    alice.ticks(15 * 60 - 1);
    assert_eq!(alice.finds(), 0);
    alice.ticks(1);
    assert_eq!(
        alice.sent.last(),
        Some(&Command::FindRankedMatch(RankedRules::Tsu))
    );
    alice.ticks(15 * 60);
    assert_eq!(alice.finds(), 2);
}

#[test]
fn a_found_match_opens_a_ranked_room_and_start_asks_for_the_next_one() {
    let (_net, handle, mut server) = scripted();
    let mut alice = Session::new(handle, 7, RankedRules::Fever);
    expect_server(&mut server, server::MATCH, "new|31|1");

    server.reply(server::MATCH, "match|PVSF31alicebob|bob|1523|80|12|9|3");
    alice.pump_until(|e| matches!(e, RankedEvent::Matched { .. }));
    let Some(RankedEvent::Matched { opponent, room }) = alice.events.last().cloned() else {
        unreachable!()
    };
    assert_eq!(opponent.opponent, "bob");
    assert_eq!(room.channel, "PVSF31alicebob");
    assert_eq!(room.description, "alice vs bob");
    assert_eq!(room.first_to, Some(3));
    assert_eq!(room.rules(), RoomRules::new(RuleSetKind::Fever, 2));
    assert_eq!((room.me, room.character, room.spectate), (7, 5, false));
    assert_eq!(
        alice.queue.state(),
        RankedState::Playing {
            channel: "PVSF31alicebob".into()
        }
    );
    // No more asking while the Series is on.
    alice.ticks(30 * 60);
    assert_eq!(alice.finds(), 0);
    assert!(!alice.queue.start());

    server.reply(server::MATCH, "end");
    alice.pump_until(|e| *e == RankedEvent::SeriesEnded);
    server.reply(server::MATCH, "result|1540|78");
    alice.pump_until(|e| matches!(e, RankedEvent::Rating { .. }));
    assert_eq!(alice.queue.state(), RankedState::SeriesOver);
    alice.ticks(5 * 60 - 1);
    assert_eq!(alice.queue.state(), RankedState::SeriesOver);
    alice.ticks(1);
    assert_eq!(alice.queue.state(), RankedState::WaitingForStart);
    assert!(alice.events.contains(&RankedEvent::PressStart));

    // Start asks for the next Match.
    alice.ticks(60 * 60);
    assert_eq!(alice.finds(), 0);
    assert!(alice.queue.start());
    alice.flush();
    expect_server(&mut server, server::MATCH, "new|31|1");
    assert_eq!(alice.queue.state(), RankedState::Searching);
    alice.ticks(15 * 60);
    expect_server(&mut server, server::MATCH, "find|1");

    alice.queue.leave();
    alice.flush();
    expect_server(&mut server, server::MATCH, "quit");
    assert_eq!(alice.queue.state(), RankedState::Left);
}
