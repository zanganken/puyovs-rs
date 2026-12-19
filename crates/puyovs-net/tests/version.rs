//! The wire version, 31, in channel and queue names: what the handle puts on
//! the wire, seen by a scripted server.

mod common;

use common::{ScriptedServer, connect, next_event};
use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::version::ChannelKind;
use puyovs_net::{Command, Event, NetHandle, RankedRules};

fn logged_in(net: &LoopbackNetwork) -> (NetHandle, ScriptedServer) {
    let mut server = ScriptedServer::listen(net);
    let handle = NetHandle::spawn(net.client());
    connect(&handle, server.addr(), "alice");
    server.accept(3);
    server.expect();
    server.reply(2, "ok:0");
    server.expect();
    server.send(ServerPacket::NameAccepted {
        name: "alice".into(),
        old_name: String::new(),
    });
    server.expect(); // the MOTD request
    assert_eq!(next_event(&handle), Event::Connected { id: 3 });
    assert!(matches!(next_event(&handle), Event::LoggedIn { .. }));
    (handle, server)
}

#[test]
fn the_lobby_is_the_version_31_chatroom() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = logged_in(&net);
    handle.send(Command::JoinLobby);
    assert_eq!(
        server.expect(),
        ClientPacket::NewChannel {
            id: 3,
            channel: "PVSL0031Main".into(),
            description: "PuyoVS main lobby.".into(),
            status: 0,
            lock: false,
            autodestroy: true,
        }
    );
}

#[test]
fn ranked_requests_carry_version_31() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = logged_in(&net);

    handle.send(Command::RankedCount);
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 3,
            subchannel: 11,
            text: "getrankedcount|31".into()
        }
    );
    handle.send(Command::EnterRankedQueue(RankedRules::Tsu));
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 3,
            subchannel: 9,
            text: "new|31|0".into()
        }
    );
    handle.send(Command::EnterRankedQueue(RankedRules::Fever));
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 3,
            subchannel: 9,
            text: "new|31|1".into()
        }
    );
}

#[test]
fn channel_names_are_built_and_read_with_version_31() {
    assert_eq!(ChannelKind::Chatroom.channel("Main"), "PVSL0031Main");
    assert_eq!(
        ChannelKind::FriendlyRoom.channel("alice00007001"),
        "PVSM0031alice00007001"
    );
    assert_eq!(ChannelKind::RankedTsu.channel("x"), "PVST31x");
    assert_eq!(ChannelKind::RankedFever.channel("x"), "PVSF31x");

    assert_eq!(
        ChannelKind::of("PVSM0031bob00012003:abc"),
        Some((ChannelKind::FriendlyRoom, "bob00012003:abc"))
    );
    assert_eq!(
        ChannelKind::of("PVSF31room"),
        Some((ChannelKind::RankedFever, "room"))
    );
    // Version 32's channels are another world.
    assert_eq!(ChannelKind::of("PVSL0032Main"), None);
    assert_eq!(ChannelKind::of("PVST32room"), None);
}
