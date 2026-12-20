//! Helpers for tests through the net handle.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::transport::{
    LoopbackNetwork, LoopbackTransport, PeerId, Transport, TransportEvent,
};
use puyovs_net::{Command, Event, NetHandle};

pub const TIMEOUT: Duration = Duration::from_secs(10);

/// md5("secret"), worked out independently (`printf secret | md5sum`).
pub const SECRET_MD5: &str = "5ebe2294ecd0e0f08eab7690d2a6ee69";

/// Waits for the handle's next event.
pub fn next_event(handle: &NetHandle) -> Event {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(event) = handle.poll() {
            return event;
        }
        assert!(Instant::now() < deadline, "timed out waiting for an event");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Skips events until one matches, and returns it.
pub fn wait_for(handle: &NetHandle, mut wanted: impl FnMut(&Event) -> bool) -> Event {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(event) = handle.poll() {
            if wanted(&event) {
                return event;
            }
            continue;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for a matching event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn connect(handle: &NetHandle, server: SocketAddr, username: &str) {
    handle.send(Command::Connect {
        server: server.to_string(),
        username: username.into(),
        password_md5: SECRET_MD5.into(),
    });
}

/// A scripted server on the loopback network: the test plays the closed
/// PuyoVS server's side, packet by packet.
pub struct ScriptedServer {
    transport: LoopbackTransport,
    addr: SocketAddr,
    client: Option<PeerId>,
}

impl ScriptedServer {
    pub fn listen(net: &LoopbackNetwork) -> Self {
        let addr: SocketAddr = "10.0.0.1:2424".parse().unwrap();
        let transport = net.listen(addr).expect("listen on the loopback network");
        Self {
            transport,
            addr,
            client: None,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    fn next(&mut self) -> TransportEvent {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(event) = self.transport.poll().unwrap() {
                return event;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the client"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Waits for the client to connect and greets it with `id`, as
    /// `PVS_Server::connect` does.
    pub fn accept(&mut self, id: u32) {
        match self.next() {
            TransportEvent::Connected(peer) => self.client = Some(peer),
            other => panic!("expected a connection, got {other:?}"),
        }
        self.send(ServerPacket::Connect { id });
    }

    pub fn send(&mut self, packet: ServerPacket) {
        let peer = self.client.expect("no client");
        self.transport.send(peer, &packet.encode()).unwrap();
    }

    pub fn reply(&mut self, subchannel: u8, text: &str) {
        self.send(ServerPacket::MesServer {
            subchannel,
            text: text.into(),
        });
    }

    /// The client's next packet.
    pub fn expect(&mut self) -> ClientPacket {
        match self.next() {
            TransportEvent::Received { data, .. } => {
                ClientPacket::decode(&data).expect("the client sent a valid packet")
            }
            other => panic!("expected a packet, got {other:?}"),
        }
    }

    /// Asserts the client hung up.
    pub fn expect_disconnect(&mut self) {
        match self.next() {
            TransportEvent::Disconnected(_) => {}
            other => panic!("expected a disconnect, got {other:?}"),
        }
    }
}
