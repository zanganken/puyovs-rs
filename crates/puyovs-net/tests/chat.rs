//! Names, the MOTD, channels, chat, private messages and player search,
//! through several handles on one dev relay (loopback Transport).

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use common::{ScriptedServer, connect, next_event, wait_for};
use puyovs_net::packet::{ChannelInfo, ServerPacket};
use puyovs_net::subchannel::{channel, server};
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::version::{ChannelKind, LOBBY};
use puyovs_net::{Command, Event, NetHandle};
use puyovs_relay::{Relay, RunningRelay};

const LOBBY_NAME: &str = "PVSL0031Main";

struct Client {
    handle: NetHandle,
    id: u32,
    name: String,
}

fn start() -> (LoopbackNetwork, RunningRelay, SocketAddr) {
    let net = LoopbackNetwork::new();
    let addr: SocketAddr = "10.0.0.2:2424".parse().unwrap();
    let relay = Relay::new(net.listen(addr).unwrap()).spawn();
    (net, relay, addr)
}

fn log_in(net: &LoopbackNetwork, addr: SocketAddr, username: &str) -> Client {
    let handle = NetHandle::spawn(net.client());
    connect(&handle, addr, username);
    match wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. })) {
        Event::LoggedIn { id, name, .. } => Client { handle, id, name },
        _ => unreachable!(),
    }
}

fn join_lobby(client: &Client) -> Event {
    client.handle.send(Command::JoinLobby);
    wait_for(&client.handle, |e| matches!(e, Event::ChannelJoined { .. }))
}

/// Everything that arrives within a short while.
fn drain(handle: &NetHandle) -> Vec<Event> {
    std::thread::sleep(Duration::from_millis(150));
    std::iter::from_fn(|| handle.poll()).collect()
}

#[test]
fn the_motd_arrives_as_an_event_after_login() {
    let (net, _relay, addr) = start();
    let handle = NetHandle::spawn(net.client());
    connect(&handle, addr, "alice");
    let motd = wait_for(&handle, |e| matches!(e, Event::Motd(_)));
    assert_eq!(motd, Event::Motd("Welcome to the dev relay.".into()));
}

#[test]
fn the_motd_can_be_asked_for_again() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    wait_for(&alice.handle, |e| matches!(e, Event::Motd(_)));
    alice.handle.send(Command::RequestMotd);
    wait_for(&alice.handle, |e| matches!(e, Event::Motd(_)));
}

#[test]
fn handles_in_a_channel_see_each_others_names_and_chat() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let bob = log_in(&net, addr, "bob");
    let carol = log_in(&net, addr, "carol");
    join_lobby(&alice);
    let Event::ChannelJoined { peers, .. } = join_lobby(&bob) else {
        unreachable!()
    };
    let names: Vec<&str> = peers.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["alice", "bob"]);

    alice.handle.send(Command::SendChannel {
        channel: LOBBY_NAME.into(),
        subchannel: channel::CHAT,
        text: "hello lobby".into(),
    });
    assert_eq!(
        wait_for(&bob.handle, |e| matches!(e, Event::ChannelMessage { .. })),
        Event::ChannelMessage {
            channel: LOBBY_NAME.into(),
            from: alice.id,
            subchannel: channel::CHAT,
            text: "hello lobby".into(),
        }
    );
    // The sender doesn't hear itself, and a non-member hears nothing.
    assert!(
        !drain(&alice.handle)
            .iter()
            .any(|e| matches!(e, Event::ChannelMessage { .. }))
    );
    // Carol heard the login traffic, but nothing from the lobby.
    assert!(
        !drain(&carol.handle)
            .iter()
            .any(|e| matches!(e, Event::ChannelMessage { .. }))
    );
}

#[test]
fn a_private_message_reaches_only_its_target() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let bob = log_in(&net, addr, "bob");
    let carol = log_in(&net, addr, "carol");
    for client in [&alice, &bob, &carol] {
        join_lobby(client);
    }
    // Nobody wants the join notices.
    drain(&alice.handle);
    drain(&bob.handle);
    drain(&carol.handle);

    alice.handle.send(Command::SendPeer {
        channel: LOBBY_NAME.into(),
        peer: bob.id,
        subchannel: channel::CHAT_PRIVATE,
        text: "psst".into(),
    });
    assert_eq!(
        wait_for(&bob.handle, |e| matches!(e, Event::PeerMessage { .. })),
        Event::PeerMessage {
            channel: LOBBY_NAME.into(),
            from: alice.id,
            subchannel: channel::CHAT_PRIVATE,
            text: "psst".into(),
        }
    );
    assert!(drain(&carol.handle).is_empty());
    assert!(drain(&alice.handle).is_empty());
}

#[test]
fn leaving_a_channel_tells_the_others_and_stops_its_chat() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let bob = log_in(&net, addr, "bob");
    join_lobby(&alice);
    join_lobby(&bob);
    let room = ChannelKind::Chatroom.channel("Tea");
    for client in [&alice, &bob] {
        client.handle.send(Command::CreateChannel {
            channel: room.clone(),
            description: "Tea time".into(),
            status: 0,
            lock: false,
            autodestroy: true,
        });
        wait_for(
            &client.handle,
            |e| matches!(e, Event::ChannelJoined { channel, .. } if *channel == room),
        );
    }
    bob.handle.send(Command::LeaveChannel {
        channel: room.clone(),
    });
    assert_eq!(
        wait_for(&alice.handle, |e| matches!(e, Event::PeerLeft { .. })),
        Event::PeerLeft {
            channel: room.clone(),
            id: bob.id,
            name: "bob".into()
        }
    );
    // Bob is out, so his chat there goes nowhere.
    bob.handle.send(Command::SendChannel {
        channel: room,
        subchannel: channel::CHAT,
        text: "still here?".into(),
    });
    assert!(
        !drain(&alice.handle)
            .iter()
            .any(|e| matches!(e, Event::ChannelMessage { .. }))
    );
}

#[test]
fn the_channel_list_arrives_on_connect_and_on_request() {
    let (net, _relay, addr) = start();
    // The server sends the list as soon as a client connects.
    let early = NetHandle::spawn(net.client());
    connect(&early, addr, "early");
    let first = wait_for(&early, |e| matches!(e, Event::ChannelList(_)));
    assert_eq!(first, Event::ChannelList(vec![]));

    let alice = log_in(&net, addr, "alice");
    join_lobby(&alice);
    let bob = log_in(&net, addr, "bob");
    bob.handle.send(Command::RequestChannelList);
    let list = wait_for(
        &bob.handle,
        |e| matches!(e, Event::ChannelList(l) if !l.is_empty()),
    );
    assert_eq!(
        list,
        Event::ChannelList(vec![ChannelInfo {
            name: LOBBY_NAME.into(),
            description: "PuyoVS main lobby.".into(),
        }])
    );
    assert_eq!(LOBBY_NAME, ChannelKind::Chatroom.channel(LOBBY));
}

#[test]
fn a_new_channel_is_announced_to_everyone_and_gone_when_empty() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let bob = log_in(&net, addr, "bob");
    let room = ChannelKind::Chatroom.channel("Tea");
    alice.handle.send(Command::CreateChannel {
        channel: room.clone(),
        description: "Tea time".into(),
        status: 0,
        lock: false,
        autodestroy: true,
    });
    assert_eq!(
        wait_for(&bob.handle, |e| matches!(e, Event::ChannelCreated { .. })),
        Event::ChannelCreated {
            channel: room.clone(),
            description: "Tea time".into()
        }
    );
    alice.handle.send(Command::LeaveChannel {
        channel: room.clone(),
    });
    assert_eq!(
        wait_for(&bob.handle, |e| matches!(e, Event::ChannelDestroyed { .. })),
        Event::ChannelDestroyed { channel: room }
    );
}

#[test]
fn joining_a_missing_channel_is_denied() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    alice.handle.send(Command::JoinChannel {
        channel: ChannelKind::Chatroom.channel("Nowhere"),
        status: 0,
    });
    wait_for(&alice.handle, |e| matches!(e, Event::JoinDenied));
}

#[test]
fn search_returns_the_matching_names() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let _alina = log_in(&net, addr, "Alina");
    let _bob = log_in(&net, addr, "bob");

    alice.handle.send(Command::Search { name: "ali".into() });
    let Event::SearchResult(text) =
        wait_for(&alice.handle, |e| matches!(e, Event::SearchResult(_)))
    else {
        unreachable!()
    };
    let mut names: Vec<&str> = text.lines().collect();
    names.sort_unstable();
    assert_eq!(names, ["Alina", "alice"]);

    alice.handle.send(Command::Search { name: "zed".into() });
    assert_eq!(
        wait_for(&alice.handle, |e| matches!(e, Event::SearchResult(_))),
        Event::SearchResult(String::new())
    );
}

#[test]
fn a_rename_is_accepted_or_denied() {
    let (net, _relay, addr) = start();
    let alice = log_in(&net, addr, "alice");
    let _bob = log_in(&net, addr, "bob");

    alice.handle.send(Command::Rename { name: "bob".into() });
    wait_for(&alice.handle, |e| matches!(e, Event::NameDenied));

    alice.handle.send(Command::Rename {
        name: "alicia".into(),
    });
    assert_eq!(
        wait_for(&alice.handle, |e| matches!(e, Event::NameChanged { .. })),
        Event::NameChanged {
            name: "alicia".into(),
            old_name: alice.name.clone()
        }
    );
}

#[test]
fn the_motd_and_search_replies_are_typed_even_from_the_real_server() {
    let net = LoopbackNetwork::new();
    let mut scripted = ScriptedServer::listen(&net);
    let handle = NetHandle::spawn(net.client());
    connect(&handle, scripted.addr(), "alice");
    scripted.accept(7);
    scripted.reply(server::MOTD, "<b>hi</b>");
    scripted.reply(server::SEARCH, "alice, alina");
    scripted.send(ServerPacket::ChannelList(vec![]));
    assert_eq!(next_event(&handle), Event::Connected { id: 7 });
    assert_eq!(next_event(&handle), Event::Motd("<b>hi</b>".into()));
    assert_eq!(
        next_event(&handle),
        Event::SearchResult("alice, alina".into())
    );
}
