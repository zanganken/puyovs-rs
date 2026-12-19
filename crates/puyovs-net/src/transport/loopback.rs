//! The loopback adapter: an in-memory network for tests. It keeps the
//! guarantees the rest of the crate relies on (reliable, ordered, whole
//! packets) and needs no sockets, so tests run fast and in parallel.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use super::{PeerId, Transport, TransportEvent};

/// An in-memory network. Clone it to share it between threads; every
/// [`LoopbackTransport`] made from it can reach the others.
#[derive(Clone, Default)]
pub struct LoopbackNetwork {
    hub: Arc<Mutex<Hub>>,
}

impl LoopbackNetwork {
    pub fn new() -> Self {
        Self::default()
    }

    /// A host that only dials out, like [`EnetTransport::client`](super::EnetTransport::client).
    pub fn client(&self) -> LoopbackTransport {
        let endpoint = self.lock().add_endpoint();
        LoopbackTransport {
            network: self.clone(),
            endpoint,
        }
    }

    /// A host that accepts connections to `addr`, like
    /// [`EnetTransport::server`](super::EnetTransport::server).
    pub fn listen(&self, addr: SocketAddr) -> io::Result<LoopbackTransport> {
        let mut hub = self.lock();
        if hub.listeners.contains_key(&addr) {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "address already in use",
            ));
        }
        let endpoint = hub.add_endpoint();
        hub.listeners.insert(addr, endpoint);
        drop(hub);
        Ok(LoopbackTransport {
            network: self.clone(),
            endpoint,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Hub> {
        // A panic elsewhere can't leave the hub half-updated in a way that
        // matters to a test, so a poisoned lock is still usable.
        self.hub.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Default)]
struct Hub {
    endpoints: HashMap<usize, Endpoint>,
    listeners: HashMap<SocketAddr, usize>,
    next_endpoint: usize,
}

#[derive(Default)]
struct Endpoint {
    inbox: VecDeque<TransportEvent>,
    /// Local peer id → (remote endpoint, the remote's id for us).
    links: HashMap<PeerId, (usize, PeerId)>,
    next_peer: usize,
}

impl Endpoint {
    fn new_peer(&mut self) -> PeerId {
        let peer = PeerId(self.next_peer);
        self.next_peer += 1;
        peer
    }
}

impl Hub {
    fn add_endpoint(&mut self) -> usize {
        let id = self.next_endpoint;
        self.next_endpoint += 1;
        self.endpoints.insert(id, Endpoint::default());
        id
    }

    fn endpoint(&mut self, id: usize) -> &mut Endpoint {
        self.endpoints.entry(id).or_default()
    }

    /// Cuts the link from `endpoint`'s `peer`, telling both sides.
    fn unlink(&mut self, endpoint: usize, peer: PeerId) {
        let Some((remote, remote_peer)) = self.endpoint(endpoint).links.remove(&peer) else {
            return;
        };
        self.endpoint(endpoint)
            .inbox
            .push_back(TransportEvent::Disconnected(peer));
        if let Some(remote) = self.endpoints.get_mut(&remote) {
            remote.links.remove(&remote_peer);
            remote
                .inbox
                .push_back(TransportEvent::Disconnected(remote_peer));
        }
    }
}

/// One host on a [`LoopbackNetwork`]. Dropping it drops every connection,
/// which its peers see as [`TransportEvent::Disconnected`], like a crash or a
/// lost network.
pub struct LoopbackTransport {
    network: LoopbackNetwork,
    endpoint: usize,
}

impl Transport for LoopbackTransport {
    fn connect(&mut self, addr: SocketAddr) -> io::Result<PeerId> {
        let mut hub = self.network.lock();
        let listener = hub.listeners.get(&addr).copied();
        let local = hub.endpoint(self.endpoint).new_peer();
        match listener {
            Some(remote) if remote != self.endpoint => {
                let remote_peer = hub.endpoint(remote).new_peer();
                let me = hub.endpoint(self.endpoint);
                me.links.insert(local, (remote, remote_peer));
                me.inbox.push_back(TransportEvent::Connected(local));
                let them = hub.endpoint(remote);
                them.links.insert(remote_peer, (self.endpoint, local));
                them.inbox.push_back(TransportEvent::Connected(remote_peer));
            }
            // Nobody listens: the attempt times out, as ENet reports it.
            _ => hub
                .endpoint(self.endpoint)
                .inbox
                .push_back(TransportEvent::Disconnected(local)),
        }
        Ok(local)
    }

    fn send(&mut self, peer: PeerId, data: &[u8]) -> io::Result<()> {
        let mut hub = self.network.lock();
        let (remote, remote_peer) = *hub
            .endpoint(self.endpoint)
            .links
            .get(&peer)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such peer"))?;
        hub.endpoint(remote)
            .inbox
            .push_back(TransportEvent::Received {
                peer: remote_peer,
                data: data.to_vec(),
            });
        Ok(())
    }

    fn disconnect(&mut self, peer: PeerId) {
        self.network.lock().unlink(self.endpoint, peer);
    }

    fn poll(&mut self) -> io::Result<Option<TransportEvent>> {
        Ok(self
            .network
            .lock()
            .endpoint(self.endpoint)
            .inbox
            .pop_front())
    }
}

impl Drop for LoopbackTransport {
    fn drop(&mut self) {
        let mut hub = self.network.lock();
        let peers: Vec<PeerId> = hub.endpoint(self.endpoint).links.keys().copied().collect();
        for peer in peers {
            hub.unlink(self.endpoint, peer);
        }
        hub.endpoints.remove(&self.endpoint);
        let endpoint = self.endpoint;
        hub.listeners.retain(|_, e| *e != endpoint);
    }
}
