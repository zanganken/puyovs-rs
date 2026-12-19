//! Several handles on one dev relay, over the loopback Transport and over
//! real ENet on localhost.

mod common;

use std::net::SocketAddr;

use common::{connect, wait_for};
use puyovs_net::packet::ChannelPeer;
use puyovs_net::transport::{EnetTransport, LoopbackNetwork};
use puyovs_net::{Command, Event, NetHandle, UserLevel};
use puyovs_relay::{Relay, RunningRelay};

fn loopback_relay(net: &LoopbackNetwork) -> (RunningRelay, SocketAddr) {
    let addr: SocketAddr = "10.0.0.2:2424".parse().unwrap();
    let relay = Relay::new(net.listen(addr).unwrap()).spawn();
    (relay, addr)
}

fn log_in(handle: &NetHandle, relay: SocketAddr, username: &str) -> (u32, String) {
    connect(handle, relay, username);
    match wait_for(handle, |e| {
        matches!(e, Event::LoggedIn { .. } | Event::LoginRejected(_))
    }) {
        Event::LoggedIn { id, name, level } => {
            assert_eq!(level, UserLevel::Player);
            (id, name)
        }
        other => panic!("{username} did not log in: {other:?}"),
    }
}

fn joined(handle: &NetHandle) -> Event {
    wait_for(handle, |e| matches!(e, Event::ChannelJoined { .. }))
}

#[test]
fn the_stub_login_accepts_anyone_and_names_are_unique() {
    let net = LoopbackNetwork::new();
    let (_relay, addr) = loopback_relay(&net);
    let first = NetHandle::spawn(net.client());
    let second = NetHandle::spawn(net.client());

    let (first_id, first_name) = log_in(&first, addr, "alice");
    let (second_id, second_name) = log_in(&second, addr, "alice");
    assert_eq!(first_name, "alice");
    // The relay refuses a name in use, and the session retries with `_`.
    assert_eq!(second_name, "alice_");
    assert_ne!(first_id, second_id);
}

#[test]
fn handles_meet_in_the_version_31_lobby() {
    let net = LoopbackNetwork::new();
    let (_relay, addr) = loopback_relay(&net);
    let alice = NetHandle::spawn(net.client());
    let bob = NetHandle::spawn(net.client());
    let (alice_id, _) = log_in(&alice, addr, "alice");
    let (bob_id, _) = log_in(&bob, addr, "bob");

    alice.send(Command::JoinLobby);
    assert_eq!(
        joined(&alice),
        Event::ChannelJoined {
            channel: "PVSL0031Main".into(),
            description: "PuyoVS main lobby.".into(),
            peers: vec![ChannelPeer {
                id: alice_id,
                name: "alice".into(),
                status: 0
            }],
        }
    );

    bob.send(Command::JoinLobby);
    let Event::ChannelJoined { channel, peers, .. } = joined(&bob) else {
        unreachable!()
    };
    assert_eq!(channel, "PVSL0031Main");
    let names: Vec<&str> = peers.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["alice", "bob"]);

    assert_eq!(
        wait_for(&alice, |e| matches!(e, Event::PeerJoined { .. })),
        Event::PeerJoined {
            channel: "PVSL0031Main".into(),
            peer: ChannelPeer {
                id: bob_id,
                name: "bob".into(),
                status: 0
            },
        }
    );
}

#[test]
fn a_hang_up_leaves_the_lobby_for_the_others() {
    let net = LoopbackNetwork::new();
    let (_relay, addr) = loopback_relay(&net);
    let alice = NetHandle::spawn(net.client());
    let bob = NetHandle::spawn(net.client());
    log_in(&alice, addr, "alice");
    let (bob_id, _) = log_in(&bob, addr, "bob");
    alice.send(Command::JoinLobby);
    joined(&alice);
    bob.send(Command::JoinLobby);
    joined(&bob);

    bob.send(Command::Disconnect);
    assert_eq!(
        wait_for(&bob, |e| matches!(e, Event::Disconnected { .. })),
        Event::Disconnected { requested: true }
    );
    assert_eq!(
        wait_for(&alice, |e| matches!(e, Event::PeerLeft { .. })),
        Event::PeerLeft {
            channel: "PVSL0031Main".into(),
            id: bob_id,
            name: "bob".into(),
        }
    );
}

#[test]
fn handles_log_in_to_the_relay_over_enet() {
    let transport = EnetTransport::server("127.0.0.1:0".parse().unwrap(), 8).unwrap();
    let addr = transport.local_addr().unwrap();
    let _relay = Relay::new(transport).spawn();

    let alice = NetHandle::enet().unwrap();
    let (_, name) = log_in(&alice, addr, "alice");
    assert_eq!(name, "alice");

    alice.send(Command::JoinLobby);
    let Event::ChannelJoined { channel, .. } = joined(&alice) else {
        unreachable!()
    };
    assert_eq!(channel, "PVSL0031Main");
}

