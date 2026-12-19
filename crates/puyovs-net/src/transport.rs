//! The `Transport` seam: a connection-oriented, reliable, ordered packet pipe
//! with the Legacy wire setup baked in.
//!
//! Callers never pick channels or packet flags. Every adapter sends each
//! packet reliable on ENet channel 0 and flushes it straight away, as the
//! Legacy Client and server do (`PVS_ENet/PVS_Client.cpp`, `PVS_Server.cpp`).

use std::io;
use std::net::SocketAddr;

mod enet;
mod loopback;

pub use enet::EnetTransport;
pub use loopback::{LoopbackNetwork, LoopbackTransport};

/// The Legacy server's UDP port.
pub const LEGACY_PORT: u16 = 2424;

/// The number of ENet channels the Legacy hosts open and connect with. Only
/// channel 0 carries traffic, but a peer that asks for fewer is a different
/// setup.
pub const CHANNEL_COUNT: usize = 10;

/// A connected (or connecting) peer of a [`Transport`]. Ids can be reused
/// once a peer has disconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PeerId(pub usize);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportEvent {
    /// The connection to `PeerId` is up, whichever side dialled.
    Connected(PeerId),
    /// A whole packet arrived, in the order the peer sent it.
    Received { peer: PeerId, data: Vec<u8> },
    /// The peer disconnected or timed out. ENet's peer timeout is the only
    /// timeout.
    Disconnected(PeerId),
}

/// A host that dials out or accepts peers and moves packets.
///
/// It never blocks: the owner calls [`Transport::poll`] every few
/// milliseconds, which also keeps acks and pings flowing.
pub trait Transport: Send {
    /// Starts connecting to `addr`. [`TransportEvent::Connected`] follows
    /// once the handshake completes.
    fn connect(&mut self, addr: SocketAddr) -> io::Result<PeerId>;

    /// Queues `data` for `peer`, reliable and in order, and flushes it.
    fn send(&mut self, peer: PeerId, data: &[u8]) -> io::Result<()>;

    /// Starts a graceful disconnect. [`TransportEvent::Disconnected`]
    /// follows when the peer acknowledges it or times out.
    fn disconnect(&mut self, peer: PeerId);

    /// Services the host once and returns the next event, if any.
    fn poll(&mut self) -> io::Result<Option<TransportEvent>>;
}
