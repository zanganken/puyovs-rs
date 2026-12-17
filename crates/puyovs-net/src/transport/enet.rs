//! The `rusty_enet` adapter: a pure-Rust ENet 1.3.18 that interoperates with
//! the C ENet 1.3.6 the Legacy Client and server use.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use rusty_enet::{Event, Host, HostSettings, Packet, PeerID};

use super::{CHANNEL_COUNT, PeerId, Transport, TransportEvent};

/// Every Legacy packet travels on this channel.
const CHANNEL: u8 = 0;

/// A [`Transport`] over `rusty_enet` and a UDP socket.
pub struct EnetTransport {
    host: Host<UdpSocket>,
}

impl EnetTransport {
    /// A host with one outgoing peer slot on an ephemeral IPv4 port, like the
    /// Legacy Client's (`enet_host_create(nullptr, 1, 10, 0, 0)`).
    pub fn client() -> io::Result<Self> {
        Self::new(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)), 1)
    }

    /// A host bound to `addr` that accepts up to `peer_limit` peers, like the
    /// Legacy server (port [`LEGACY_PORT`](super::LEGACY_PORT), 1000 peers).
    pub fn server(addr: SocketAddr, peer_limit: usize) -> io::Result<Self> {
        Self::new(addr, peer_limit)
    }

    fn new(addr: SocketAddr, peer_limit: usize) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        let settings = HostSettings {
            peer_limit,
            channel_limit: CHANNEL_COUNT,
            // No bandwidth limits, no compression, no checksum: the Legacy
            // hosts set none of them.
            incoming_bandwidth_limit: None,
            outgoing_bandwidth_limit: None,
            compressor: None,
            checksum: None,
            ..HostSettings::default()
        };
        let host = Host::new(socket, settings).map_err(io::Error::other)?;
        Ok(Self { host })
    }

    /// The address the socket is bound to.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.host.socket().local_addr()
    }
}

impl Transport for EnetTransport {
    fn connect(&mut self, addr: SocketAddr) -> io::Result<PeerId> {
        let peer = self
            .host
            .connect(addr, CHANNEL_COUNT, 0)
            .map_err(io::Error::other)?;
        Ok(PeerId(peer.id().0))
    }

    fn send(&mut self, peer: PeerId, data: &[u8]) -> io::Result<()> {
        let peer = self
            .host
            .get_peer_mut(PeerID(peer.0))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such peer"))?;
        peer.send(CHANNEL, &Packet::reliable(data))
            .map_err(io::Error::other)?;
        self.host.flush();
        Ok(())
    }

    fn disconnect(&mut self, peer: PeerId) {
        if let Some(peer) = self.host.get_peer_mut(PeerID(peer.0)) {
            peer.disconnect(0);
        }
    }

    fn poll(&mut self) -> io::Result<Option<TransportEvent>> {
        Ok(self.host.service()?.map(|event| match event {
            Event::Connect { peer, .. } => TransportEvent::Connected(PeerId(peer.id().0)),
            Event::Disconnect { peer, .. } => TransportEvent::Disconnected(PeerId(peer.id().0)),
            Event::Receive { peer, packet, .. } => TransportEvent::Received {
                peer: PeerId(peer.id().0),
                data: packet.data().to_vec(),
            },
        }))
    }
}
