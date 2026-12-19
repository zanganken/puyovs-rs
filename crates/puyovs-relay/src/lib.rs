//! The dev relay: **a test fake, not a server port.**
//!
//! It copies the relay behaviour of the public `PVS_ENet/PVS_Server.cpp`
//! and `PVS_Channel.cpp` in puyonexus/puyovs (peer ids, unique names,
//! channels with a status byte per member, message fan-out, the channel
//! list), plus a stub login that accepts anyone. The real server (accounts,
//! ranked matchmaking, moderation) is closed source and is not imitated: no
//! accounts, no ranked pairing. The MOTD, player search and ranked queue
//! counts are stubs. Use it to test the Rust Client without the live server;
//! never deploy it.
//!
//! Where it departs from `PVS_Server` on purpose:
//! - A join reply carries the channel's own description. `PVS_Server` sends
//!   whatever description it last parsed from any request.
//! - Raw messages (`PT_RAWMESCHANNEL*`) are dropped. The game never sends
//!   them and `PVS_Server` relays them corrupted.
//! - A packet naming an unknown peer id is ignored instead of crashing.
//!
//! [`Relay`] runs over any [`Transport`], so tests can use the loopback
//! network as well as real ENet. The `puyovs-relay` binary serves ENet.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use puyovs_net::packet::{ChannelInfo, ChannelPeer, ClientPacket, ServerPacket};
use puyovs_net::subchannel::server;
use puyovs_net::transport::{PeerId, Transport, TransportEvent};

/// How long the relay sleeps when there is nothing to do.
const IDLE: Duration = Duration::from_millis(1);

/// The stub login's reply: a plain player account (`ok:0`, which the Legacy
/// Source also accepts).
const LOGIN_OK: &str = "ok:0";

/// The stub MOTD.
const MOTD: &str = "Welcome to the dev relay.";

struct Peer {
    id: u32,
    name: String,
    /// The channels it is in, in join order.
    channels: Vec<String>,
}

struct Channel {
    name: String,
    description: String,
    lock: bool,
    autodestroy: bool,
    /// Members in join order, by PVS id.
    members: Vec<u32>,
    /// Status bytes by PVS id. Like `PVS_Channel::status` (a `std::map`
    /// read with `[]`), it can hold entries for non-members.
    status: HashMap<u32, u8>,
}

/// A peer waiting in the stub ranked queue.
struct Queued {
    id: u32,
    /// The wire version it queued with (`new|<version>|..`).
    version: String,
    /// `0` Tsu, `1` Fever.
    rules: String,
}

/// A relay over a [`Transport`] that accepts peers.
pub struct Relay<T> {
    transport: T,
    /// The stub ranked queue, in arrival order.
    queue: Vec<Queued>,
    /// Connected peers in connection order (`enetPeerList`).
    peers: Vec<(PeerId, Peer)>,
    /// Channels in creation order (`globalChannelList`).
    channels: Vec<Channel>,
    next_id: u32,
}

impl<T: Transport> Relay<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            queue: Vec::new(),
            peers: Vec::new(),
            channels: Vec::new(),
            next_id: 1,
        }
    }

    /// Handles every event the Transport has waiting. Returns whether there
    /// were any.
    pub fn service(&mut self) -> io::Result<bool> {
        let mut busy = false;
        while let Some(event) = self.transport.poll()? {
            busy = true;
            match event {
                TransportEvent::Connected(peer) => self.connect(peer),
                TransportEvent::Disconnected(peer) => self.disconnect(peer),
                TransportEvent::Received { peer, data } => {
                    // `PVS_Server` reports and drops a packet it can't read.
                    if let Ok(packet) = ClientPacket::decode(&data) {
                        self.receive(peer, packet);
                    }
                }
            }
        }
        Ok(busy)
    }

    /// Serves until `stop` is set.
    pub fn run(&mut self, stop: &AtomicBool) -> io::Result<()> {
        while !stop.load(Ordering::Relaxed) {
            if !self.service()? {
                std::thread::sleep(IDLE);
            }
        }
        Ok(())
    }

    /// Serves on a thread of its own until the returned guard is dropped.
    pub fn spawn(mut self) -> RunningRelay
    where
        T: Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("puyovs-relay".into())
            .spawn(move || {
                if let Err(e) = self.run(&flag) {
                    eprintln!("puyovs-relay: {e}");
                }
            })
            .expect("spawn the relay thread");
        RunningRelay {
            stop,
            thread: Some(thread),
        }
    }

    fn send(&mut self, peer: PeerId, packet: &ServerPacket) {
        // A peer that is going away gets its Disconnected event soon.
        let _ = self.transport.send(peer, &packet.encode());
    }

    fn send_to_id(&mut self, id: u32, packet: &ServerPacket) {
        if let Some(peer) = self.transport_peer(id) {
            self.send(peer, packet);
        }
    }

    fn broadcast(&mut self, packet: &ServerPacket) {
        let bytes = packet.encode();
        for (peer, _) in &self.peers {
            let _ = self.transport.send(*peer, &bytes);
        }
    }

    fn peer(&self, peer: PeerId) -> Option<&Peer> {
        self.peers.iter().find(|(p, _)| *p == peer).map(|(_, p)| p)
    }

    fn peer_mut(&mut self, peer: PeerId) -> Option<&mut Peer> {
        self.peers
            .iter_mut()
            .find(|(p, _)| *p == peer)
            .map(|(_, p)| p)
    }

    fn by_id(&self, id: u32) -> Option<&Peer> {
        self.peers.iter().find(|(_, p)| p.id == id).map(|(_, p)| p)
    }

    fn transport_peer(&self, id: u32) -> Option<PeerId> {
        self.peers.iter().find(|(_, p)| p.id == id).map(|(t, _)| *t)
    }

    fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.name == name)
    }

    fn channel_mut(&mut self, name: &str) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|c| c.name == name)
    }

    fn is_member(&self, channel: &str, id: u32) -> bool {
        self.channel(channel)
            .is_some_and(|c| c.members.contains(&id))
    }

    fn connect(&mut self, peer: PeerId) {
        let id = self.next_id;
        self.next_id += 1;
        self.peers.push((
            peer,
            Peer {
                id,
                name: String::new(),
                channels: Vec::new(),
            },
        ));
        self.send(peer, &ServerPacket::Connect { id });
        self.send_channel_list(peer);
    }

    fn disconnect(&mut self, peer: PeerId) {
        let Some(index) = self.peers.iter().position(|(p, _)| *p == peer) else {
            return;
        };
        let (id, channels) = {
            let p = &self.peers[index].1;
            (p.id, p.channels.clone())
        };
        for channel in channels {
            self.remove_from_channel(&channel, id);
        }
        self.queue.retain(|q| q.id != id);
        self.peers.retain(|(p, _)| *p != peer);
    }

    fn send_channel_list(&mut self, peer: PeerId) {
        let list = self
            .channels
            .iter()
            .map(|c| ChannelInfo {
                name: c.name.clone(),
                description: c.description.clone(),
            })
            .collect();
        self.send(peer, &ServerPacket::ChannelList(list));
    }

    fn receive(&mut self, from: PeerId, packet: ClientPacket) {
        match packet {
            ClientPacket::MesServer {
                subchannel, text, ..
            } => self.stub_server(from, subchannel, &text),
            ClientPacket::MesChannel {
                sender,
                subchannel,
                channel,
                text,
            } => {
                if !self.is_member(&channel, sender) {
                    return;
                }
                let out = ServerPacket::MesChannel {
                    sender,
                    subchannel,
                    channel: channel.clone(),
                    text,
                };
                let members = self.channel(&channel).map(|c| c.members.clone());
                for member in members.unwrap_or_default() {
                    if member != sender {
                        self.send_to_id(member, &out);
                    }
                }
            }
            ClientPacket::MesChannelPeer {
                sender,
                subchannel,
                target,
                channel,
                text,
            } => {
                if sender == target
                    || !self.is_member(&channel, sender)
                    || !self.is_member(&channel, target)
                {
                    return;
                }
                self.send_to_id(
                    target,
                    &ServerPacket::MesChannelPeer {
                        sender,
                        subchannel,
                        channel,
                        text,
                    },
                );
            }
            ClientPacket::Name { id, name } => self.name(from, id, name),
            ClientPacket::NewChannel {
                channel,
                description,
                status,
                lock,
                autodestroy,
                ..
            } => self.new_channel(from, channel, description, status, lock, autodestroy),
            ClientPacket::JoinChannel {
                channel, status, ..
            } => self.join_channel(from, channel, status),
            ClientPacket::LeaveChannel { channel, .. } => {
                if self.channel(&channel).is_none() {
                    return;
                }
                if let Some(id) = self.peer(from).map(|p| p.id) {
                    self.remove_from_channel(&channel, id);
                }
            }
            ClientPacket::ChannelList { .. } => self.send_channel_list(from),
            ClientPacket::ChangeDescription {
                channel,
                description,
            } => match self.channel_mut(&channel) {
                Some(c) if !c.lock => {
                    c.description = description.clone();
                    self.broadcast(&ServerPacket::Description {
                        channel,
                        description,
                    });
                }
                _ => self.send(from, &ServerPacket::DescriptionDenied),
            },
            ClientPacket::ChangeStatus {
                id,
                channel,
                status,
            } => self.change_status(from, id, channel, status),
            ClientPacket::Debug { text } => println!("{text}"),
            ClientPacket::RawMesChannel { .. } | ClientPacket::RawMesChannelPeer { .. } => {}
        }
    }

    /// The stub of the closed server's requests: every login and register
    /// succeeds, the MOTD is fixed, and a search lists the connected names
    /// that contain the query (any case), one per line. The ranked queue
    /// is counted but never pairs anyone: entering it or asking for a match
    /// is answered `empty`, and `getrankedcount|<version>` with
    /// `<total>|<tsu>|<fever>` for that version. The real server's search
    /// and count formats are not known beyond what the Legacy Client reads;
    /// everything else goes unanswered.
    fn stub_server(&mut self, from: PeerId, subchannel: u8, text: &str) {
        let reply = match subchannel {
            server::LOGIN => LOGIN_OK.to_owned(),
            server::REGISTER => "ok".to_owned(),
            server::MOTD => MOTD.to_owned(),
            server::SEARCH => self.search(text),
            server::INFO => match text.split_once('|') {
                Some(("getrankedcount", version)) => self.ranked_count(version),
                _ => return,
            },
            server::MATCH => match self.ranked(from, text) {
                Some(reply) => reply,
                None => return,
            },
            _ => return,
        };
        self.send(
            from,
            &ServerPacket::MesServer {
                subchannel,
                text: reply,
            },
        );
    }

    /// A ranked queue request: `new|<version>|<rules>` and `find|<rules>`
    /// are answered `empty`, `quit` leaves the queue, `accept` and `score`
    /// go unanswered.
    fn ranked(&mut self, from: PeerId, text: &str) -> Option<String> {
        let id = self.peer(from)?.id;
        let tokens: Vec<&str> = text.split('|').collect();
        match tokens.as_slice() {
            ["new", version, rules] => {
                self.queue.retain(|q| q.id != id);
                self.queue.push(Queued {
                    id,
                    version: (*version).to_owned(),
                    rules: (*rules).to_owned(),
                });
                Some("empty".to_owned())
            }
            ["find", _] => Some("empty".to_owned()),
            ["quit"] => {
                self.queue.retain(|q| q.id != id);
                None
            }
            _ => None,
        }
    }

    fn ranked_count(&self, version: &str) -> String {
        let count = |rules: &str| {
            self.queue
                .iter()
                .filter(|q| q.version == version && q.rules == rules)
                .count()
        };
        let (tsu, fever) = (count("0"), count("1"));
        format!("{}|{tsu}|{fever}", tsu + fever)
    }

    fn search(&self, query: &str) -> String {
        let query = query.to_lowercase();
        self.peers
            .iter()
            .map(|(_, p)| p.name.as_str())
            .filter(|n| !n.is_empty() && n.to_lowercase().contains(&query))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn name(&mut self, from: PeerId, id: u32, name: String) {
        // Unique among every connected peer, the asker included.
        if self.peers.iter().any(|(_, p)| p.name == name) {
            self.send(from, &ServerPacket::NameDenied);
            return;
        }
        // `PVS_Server` renames the peer the packet names, and answers the
        // peer that sent it.
        let Some(target) = self.transport_peer(id) else {
            return;
        };
        let Some(peer) = self.peer_mut(target) else {
            return;
        };
        let old_name = std::mem::replace(&mut peer.name, name.clone());
        self.send(from, &ServerPacket::NameAccepted { name, old_name });
    }

    fn new_channel(
        &mut self,
        from: PeerId,
        channel: String,
        description: String,
        status: u8,
        lock: bool,
        autodestroy: bool,
    ) {
        if !self.peer(from).is_some_and(|p| !p.name.is_empty()) {
            self.send(from, &ServerPacket::JoinDenied);
            return;
        }
        if self.channel(&channel).is_none() {
            self.channels.push(Channel {
                name: channel.clone(),
                description: description.clone(),
                lock,
                autodestroy,
                members: Vec::new(),
                status: HashMap::new(),
            });
            self.broadcast(&ServerPacket::ChannelCreated {
                channel: channel.clone(),
                description: description.clone(),
            });
        }
        // `PVS_Server` answers a create with the description asked for,
        // even when the channel already existed with another.
        self.add_to_channel(from, &channel, status, description);
    }

    fn join_channel(&mut self, from: PeerId, channel: String, status: u8) {
        let named = self.peer(from).is_some_and(|p| !p.name.is_empty());
        match self.channel(&channel).map(|c| c.description.clone()) {
            Some(description) if named => {
                self.add_to_channel(from, &channel, status, description);
            }
            _ => self.send(from, &ServerPacket::JoinDenied),
        }
    }

    fn add_to_channel(&mut self, from: PeerId, channel: &str, status: u8, description: String) {
        let Some((id, name)) = self.peer(from).map(|p| (p.id, p.name.clone())) else {
            return;
        };
        if self.is_member(channel, id) {
            return;
        }
        if let Some(peer) = self.peer_mut(from) {
            peer.channels.push(channel.to_owned());
        }
        let Some(c) = self.channel_mut(channel) else {
            return;
        };
        c.members.push(id);
        c.status.insert(id, status);
        let members = c.members.clone();
        let statuses = c.status.clone();

        let peers = members
            .iter()
            .filter_map(|&m| {
                self.by_id(m).map(|p| ChannelPeer {
                    id: m,
                    name: p.name.clone(),
                    status: statuses.get(&m).copied().unwrap_or(0),
                })
            })
            .collect();
        self.send(
            from,
            &ServerPacket::Joined {
                channel: channel.to_owned(),
                description,
                peers,
            },
        );
        let notice = ServerPacket::PeerJoined {
            channel: channel.to_owned(),
            peer: ChannelPeer { id, name, status },
        };
        for member in members {
            if member != id {
                self.send_to_id(member, &notice);
            }
        }
    }

    /// `removePeer` then `removePeerFromChannelMessage`.
    fn remove_from_channel(&mut self, channel: &str, id: u32) {
        let name = self.by_id(id).map(|p| p.name.clone()).unwrap_or_default();
        if let Some((_, peer)) = self.peers.iter_mut().find(|(_, p)| p.id == id) {
            peer.channels.retain(|c| c != channel);
        }
        let Some(c) = self.channel_mut(channel) else {
            return;
        };
        c.status.remove(&id);
        c.members.retain(|&m| m != id);
        if c.members.is_empty() && c.autodestroy {
            self.channels.retain(|c| c.name != channel);
            self.broadcast(&ServerPacket::ChannelDestroyed {
                channel: channel.to_owned(),
            });
            return;
        }
        let members = c.members.clone();
        let notice = ServerPacket::PeerLeft {
            channel: channel.to_owned(),
            id,
            name,
        };
        for member in members {
            self.send_to_id(member, &notice);
        }
    }

    fn change_status(&mut self, from: PeerId, id: u32, channel: String, status: u8) {
        let Some(own_id) = self.peer(from).map(|p| p.id) else {
            return;
        };
        let Some(c) = self.channel_mut(&channel) else {
            return;
        };
        let old = *c.status.entry(own_id).or_insert(0);
        if old == status {
            return;
        }
        c.status.insert(own_id, status);
        let members = c.members.clone();
        // The notice carries the id from the packet, as `PVS_Server` does.
        let notice = ServerPacket::StatusChanged {
            id,
            channel,
            status,
            old,
        };
        for member in members {
            self.send_to_id(member, &notice);
        }
    }
}

/// A relay serving on its own thread. Dropping it stops the relay.
pub struct RunningRelay {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for RunningRelay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
