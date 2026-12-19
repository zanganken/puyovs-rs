//! The PVS packet codec: the 16 packet types of `PVS_ENet/PVS_Packet.h`,
//! each in the direction(s) the Legacy client and server send it.

use puyovs_net::packet::{ChannelInfo, ChannelPeer, ClientPacket, PacketError, ServerPacket};

fn client_packets() -> Vec<ClientPacket> {
    vec![
        ClientPacket::Debug {
            text: "hello".into(),
        },
        ClientPacket::MesServer {
            sender: 7,
            subchannel: 2,
            text: "alice|5ebe2294ecd0e0f08eab7690d2a6ee69".into(),
        },
        ClientPacket::MesChannel {
            sender: 7,
            subchannel: 0,
            channel: "PVSL0031Main".into(),
            text: "ぷよぷよ".into(),
        },
        ClientPacket::MesChannelPeer {
            sender: 7,
            subchannel: 82,
            target: 9,
            channel: "PVSL0031Main".into(),
            text: "rs|1".into(),
        },
        ClientPacket::RawMesChannel {
            sender: 7,
            subchannel: 3,
            channel: "room".into(),
            data: vec![0, 1, 2, 255],
        },
        ClientPacket::RawMesChannelPeer {
            sender: 7,
            subchannel: 3,
            target: 9,
            channel: "room".into(),
            data: vec![42],
        },
        ClientPacket::Name {
            id: 7,
            name: "alice".into(),
        },
        ClientPacket::NewChannel {
            id: 7,
            channel: "PVSL0031Main".into(),
            description: "PuyoVS main lobby.".into(),
            status: 0,
            lock: false,
            autodestroy: true,
        },
        ClientPacket::JoinChannel {
            id: 7,
            channel: "PVSL0031Main".into(),
            status: 2,
        },
        ClientPacket::LeaveChannel {
            id: 7,
            channel: "PVSL0031Main".into(),
        },
        ClientPacket::ChannelList { id: 7 },
        ClientPacket::ChangeDescription {
            channel: "room".into(),
            description: "type:friendly".into(),
        },
        ClientPacket::ChangeStatus {
            id: 7,
            channel: "room".into(),
            status: 1,
        },
    ]
}

fn server_packets() -> Vec<ServerPacket> {
    let alice = ChannelPeer {
        id: 7,
        name: "alice".into(),
        status: 1,
    };
    vec![
        ServerPacket::Connect { id: 7 },
        ServerPacket::MesServer {
            subchannel: 8,
            text: "Welcome".into(),
        },
        ServerPacket::MesChannel {
            sender: 9,
            subchannel: 0,
            channel: "PVSL0031Main".into(),
            text: "hi".into(),
        },
        ServerPacket::MesChannelPeer {
            sender: 9,
            subchannel: 4,
            channel: "PVSL0031Main".into(),
            text: "psst".into(),
        },
        ServerPacket::RawMesChannel {
            sender: 9,
            subchannel: 3,
            channel: "room".into(),
            data: vec![1, 2, 3],
        },
        ServerPacket::RawMesChannelPeer {
            sender: 9,
            subchannel: 3,
            channel: "room".into(),
            data: vec![4],
        },
        ServerPacket::NameAccepted {
            name: "alice".into(),
            old_name: String::new(),
        },
        ServerPacket::NameDenied,
        ServerPacket::Joined {
            channel: "PVSL0031Main".into(),
            description: "PuyoVS main lobby.".into(),
            peers: vec![
                alice.clone(),
                ChannelPeer {
                    id: 9,
                    name: "bob".into(),
                    status: 0,
                },
            ],
        },
        ServerPacket::JoinDenied,
        ServerPacket::PeerJoined {
            channel: "PVSL0031Main".into(),
            peer: alice,
        },
        ServerPacket::PeerLeft {
            channel: "PVSL0031Main".into(),
            id: 9,
            name: "bob".into(),
        },
        ServerPacket::PeerList,
        ServerPacket::ChannelList(vec![
            ChannelInfo {
                name: "PVSL0031Main".into(),
                description: "PuyoVS main lobby.".into(),
            },
            ChannelInfo {
                name: "PVSM0031alice00007001".into(),
                description: String::new(),
            },
        ]),
        ServerPacket::ChannelCreated {
            channel: "room".into(),
            description: "d".into(),
        },
        ServerPacket::ChannelDestroyed {
            channel: "room".into(),
        },
        ServerPacket::Description {
            channel: "room".into(),
            description: "type:friendly".into(),
        },
        ServerPacket::DescriptionDenied,
        ServerPacket::StatusChanged {
            id: 7,
            channel: "room".into(),
            status: 1,
            old: 0,
        },
    ]
}

#[test]
fn every_client_packet_round_trips() {
    for packet in client_packets() {
        let bytes = packet.encode();
        assert_eq!(
            ClientPacket::decode(&bytes),
            Ok(packet.clone()),
            "{bytes:?}"
        );
    }
}

#[test]
fn every_server_packet_round_trips() {
    for packet in server_packets() {
        let bytes = packet.encode();
        assert_eq!(
            ServerPacket::decode(&bytes),
            Ok(packet.clone()),
            "{bytes:?}"
        );
    }
}

#[test]
fn the_two_directions_cover_all_16_packet_types() {
    let mut types: Vec<u8> = client_packets()
        .iter()
        .map(|p| p.encode()[0])
        .chain(server_packets().iter().map(|p| p.encode()[0]))
        .collect();
    types.sort_unstable();
    types.dedup();
    assert_eq!(types, (1..=16).collect::<Vec<u8>>());
}

/// Byte layouts from `PVS_Client.cpp` / `PVS_Server.cpp`: a type byte,
/// big-endian u32s, raw u8s and NUL-terminated strings.
#[test]
fn packets_use_the_legacy_byte_layout() {
    assert_eq!(
        ClientPacket::MesServer {
            sender: 0x0102_0304,
            subchannel: 2,
            text: "a|b".into(),
        }
        .encode(),
        [2, 1, 2, 3, 4, 2, b'a', b'|', b'b', 0]
    );
    assert_eq!(
        ClientPacket::NewChannel {
            id: 5,
            channel: "c".into(),
            description: "".into(),
            status: 1,
            lock: false,
            autodestroy: true,
        }
        .encode(),
        [8, 0, 0, 0, 5, b'c', 0, 0, 1, 0, 1]
    );
    assert_eq!(ServerPacket::Connect { id: 258 }.encode(), [1, 0, 0, 1, 2]);
    assert_eq!(
        ServerPacket::MesServer {
            subchannel: 8,
            text: "hi".into()
        }
        .encode(),
        [2, 8, b'h', b'i', 0]
    );
    assert_eq!(ServerPacket::NameDenied.encode(), [7, 0]);
    assert_eq!(ServerPacket::JoinDenied.encode(), [9, 0]);
    assert_eq!(ServerPacket::DescriptionDenied.encode(), [15, 0]);
}

/// `PVS_Server::removePeerFromChannelMessage` writes the leave packet's
/// status with `writeValue(0)`, an `int`: four zero bytes, not one.
#[test]
fn a_leave_notice_ends_with_the_servers_four_byte_status() {
    let bytes = ServerPacket::PeerLeft {
        channel: "c".into(),
        id: 3,
        name: "bob".into(),
    }
    .encode();
    assert_eq!(
        bytes,
        [11, 0, b'c', 0, 0, 0, 0, 3, b'b', b'o', b'b', 0, 0, 0, 0, 0]
    );
}

#[test]
fn trailing_bytes_are_ignored_as_the_legacy_reader_does() {
    let mut bytes = ServerPacket::Connect { id: 4 }.encode();
    bytes.extend_from_slice(b"junk");
    assert_eq!(
        ServerPacket::decode(&bytes),
        Ok(ServerPacket::Connect { id: 4 })
    );
}

#[test]
fn malformed_packets_are_errors() {
    assert_eq!(ClientPacket::decode(&[]), Err(PacketError::Empty));
    assert_eq!(ServerPacket::decode(&[]), Err(PacketError::Empty));
    assert_eq!(ServerPacket::decode(&[0]), Err(PacketError::UnknownType(0)));
    assert_eq!(
        ServerPacket::decode(&[17]),
        Err(PacketError::UnknownType(17))
    );
    // A string with no NUL inside the packet.
    assert_eq!(
        ServerPacket::decode(&[2, 8, b'h', b'i']),
        Err(PacketError::Truncated)
    );
    // A u32 cut short.
    assert_eq!(
        ServerPacket::decode(&[1, 0, 0]),
        Err(PacketError::Truncated)
    );
    // A raw message of length 0 is refused, as by the server.
    assert_eq!(
        ClientPacket::decode(&[5, 0, 0, 0, 1, 3, b'r', 0, 0, 0, 0, 0]),
        Err(PacketError::EmptyRaw)
    );
    // PT_NEWCHANNEL's create byte is 0 or 1.
    assert_eq!(
        ServerPacket::decode(&[14, 2, b'c', 0]),
        Err(PacketError::BadFlag(2))
    );
    // Packets only the other direction sends.
    assert_eq!(
        ClientPacket::decode(&[12]),
        Err(PacketError::WrongDirection(12))
    );
    assert_eq!(
        ServerPacket::decode(&[8, 0, 0, 0, 1, 0, 0, 0, 0, 0]),
        Err(PacketError::WrongDirection(8))
    );
}

#[test]
fn invalid_utf8_is_replaced_not_rejected() {
    assert_eq!(
        ServerPacket::decode(&[2, 0, 0xff, b'a', 0]),
        Ok(ServerPacket::MesServer {
            subchannel: 0,
            text: "\u{fffd}a".into()
        })
    );
}

#[test]
fn a_join_reply_claiming_more_peers_than_it_holds_is_truncated() {
    // u32::MAX peers announced, none present: no huge allocation, no panic.
    let bytes = [9, 1, b'c', 0, 0, 0xff, 0xff, 0xff, 0xff];
    assert_eq!(ServerPacket::decode(&bytes), Err(PacketError::Truncated));
}

#[test]
fn no_prefix_or_corruption_of_a_valid_packet_panics() {
    let encoded: Vec<Vec<u8>> = client_packets()
        .iter()
        .map(ClientPacket::encode)
        .chain(server_packets().iter().map(ServerPacket::encode))
        .collect();
    for bytes in &encoded {
        for len in 0..=bytes.len() {
            let _ = ClientPacket::decode(&bytes[..len]);
            let _ = ServerPacket::decode(&bytes[..len]);
        }
        for i in 0..bytes.len() {
            for flip in [0x00, 0x01, 0x80, 0xff] {
                let mut corrupt = bytes.clone();
                corrupt[i] ^= flip;
                let _ = ClientPacket::decode(&corrupt);
                let _ = ServerPacket::decode(&corrupt);
            }
        }
    }
    // Pseudo-random packets of every type byte.
    let mut state = 0x2424_u32;
    for _ in 0..20_000 {
        let mut bytes = Vec::new();
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let len = (state >> 16) % 40;
        for _ in 0..len {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            bytes.push((state >> 16) as u8 % 20);
        }
        let _ = ClientPacket::decode(&bytes);
        let _ = ServerPacket::decode(&bytes);
    }
}
