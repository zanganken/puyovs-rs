//! The session: what the network thread does with commands and packets.
//! Login and register follow `Client/mainwindow.cpp` (`connectToServer`,
//! `logIn`, `loginResponse`, `nameSet`, `nameDenied`).

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use md5::{Digest, Md5};

use crate::handle::{
    Command, Event, LoginRejection, RankedMatch, RankedReply, RankedRules, SERVICE_INTERVAL,
    UserLevel,
};
use crate::packet::{ClientPacket, ServerPacket};
use crate::subchannel::server;
use crate::transport::{LEGACY_PORT, PeerId, Transport, TransportEvent};
use crate::version::{ChannelKind, LOBBY, LOBBY_DESCRIPTION, VERSION};

/// How long a dropped handle waits for the server to acknowledge the hang-up.
/// The Legacy Client waits up to 3 s; an app closing shouldn't.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Offline,
    /// Dialled; waiting for the Transport and then `PT_CONNECT`.
    Connecting,
    /// Login sent; waiting for the reply on subchannel `LOGIN`.
    LoggingIn,
    /// `namefail` seen; waiting for `Register` or `Disconnect`.
    UnknownAccount,
    Registering,
    /// Login accepted; asked for `name`.
    Naming {
        name: String,
        level: UserLevel,
    },
    Online,
    /// We hung up; waiting for the Transport to confirm.
    HangingUp,
}

pub(crate) struct Session {
    transport: Box<dyn Transport>,
    events: Sender<Event>,
    server: Option<PeerId>,
    link_up: bool,
    stage: Stage,
    /// The server-assigned id, sent in every request (0 before `PT_CONNECT`,
    /// as in the Legacy Client).
    id: u32,
    username: String,
    password_md5: String,
}

impl Session {
    pub(crate) fn new(transport: Box<dyn Transport>, events: Sender<Event>) -> Self {
        Self {
            transport,
            events,
            server: None,
            link_up: false,
            stage: Stage::Offline,
            id: 0,
            username: String::new(),
            password_md5: String::new(),
        }
    }

    fn emit(&self, event: Event) {
        // The handle may be gone already; nobody is listening then.
        let _ = self.events.send(event);
    }

    fn send(&mut self, packet: ClientPacket) {
        if let Some(server) = self.server {
            // A failed send means the peer is going away; its Disconnected
            // event reports that.
            let _ = self.transport.send(server, &packet.encode());
        }
    }

    fn send_server(&mut self, subchannel: u8, text: String) {
        self.send(ClientPacket::MesServer {
            sender: self.id,
            subchannel,
            text,
        });
    }

    fn hang_up(&mut self) {
        if let Some(server) = self.server {
            self.stage = Stage::HangingUp;
            self.transport.disconnect(server);
        }
    }

    fn reject(&mut self, rejection: LoginRejection) {
        self.emit(Event::LoginRejected(rejection));
        self.hang_up();
    }

    fn credentials(&self) -> String {
        format!("{}|{}", self.username, self.password_md5)
    }

    pub(crate) fn command(&mut self, command: Command) {
        let id = self.id;
        match command {
            Command::Connect {
                server,
                username,
                password_md5,
            } => self.connect(&server, username, password_md5),
            Command::Register => {
                if self.stage == Stage::UnknownAccount {
                    self.stage = Stage::Registering;
                    let credentials = self.credentials();
                    self.send_server(server::REGISTER, credentials);
                }
            }
            Command::Disconnect => self.hang_up(),
            Command::JoinLobby => self.send(ClientPacket::NewChannel {
                id,
                channel: ChannelKind::Chatroom.channel(LOBBY),
                description: LOBBY_DESCRIPTION.into(),
                status: 0,
                lock: false,
                autodestroy: true,
            }),
            Command::RankedCount => {
                self.send_server(server::INFO, format!("getrankedcount|{VERSION}"));
            }
            Command::EnterRankedQueue(rules) => {
                let rules = queue_number(rules);
                self.send_server(server::MATCH, format!("new|{VERSION}|{rules}"));
            }
            Command::FindRankedMatch(rules) => {
                let rules = queue_number(rules);
                self.send_server(server::MATCH, format!("find|{rules}"));
            }
            Command::RankedAccept => self.send_server(server::MATCH, "accept".into()),
            Command::RankedScore => self.send_server(server::MATCH, "score".into()),
            Command::RankedQuit => self.send_server(server::MATCH, "quit".into()),
            Command::CreateChannel {
                channel,
                description,
                status,
                lock,
                autodestroy,
            } => self.send(ClientPacket::NewChannel {
                id,
                channel,
                description,
                status,
                lock,
                autodestroy,
            }),
            Command::JoinChannel { channel, status } => self.send(ClientPacket::JoinChannel {
                id,
                channel,
                status,
            }),
            Command::LeaveChannel { channel } => {
                self.send(ClientPacket::LeaveChannel { id, channel });
            }
            Command::SendChannel {
                channel,
                subchannel,
                text,
            } => self.send(ClientPacket::MesChannel {
                sender: id,
                subchannel,
                channel,
                text,
            }),
            Command::SendPeer {
                channel,
                peer,
                subchannel,
                text,
            } => self.send(ClientPacket::MesChannelPeer {
                sender: id,
                subchannel,
                target: peer,
                channel,
                text,
            }),
            Command::SendServer { subchannel, text } => self.send_server(subchannel, text),
            Command::ChangeStatus { channel, status } => self.send(ClientPacket::ChangeStatus {
                id,
                channel,
                status,
            }),
            Command::ChangeDescription {
                channel,
                description,
            } => self.send(ClientPacket::ChangeDescription {
                channel,
                description,
            }),
            Command::RequestChannelList => self.send(ClientPacket::ChannelList { id }),
            Command::RequestMotd => self.send_server(server::MOTD, String::new()),
            Command::Search { name } => self.send_server(server::SEARCH, name),
            Command::Rename { name } => {
                if self.stage == Stage::Online {
                    self.send(ClientPacket::Name { id, name });
                }
            }
        }
    }

    fn connect(&mut self, server: &str, username: String, password_md5: String) {
        if self.server.is_some() {
            return;
        }
        let addr = match resolve(server) {
            Ok(addr) => addr,
            Err(reason) => {
                self.emit(Event::ConnectFailed { reason });
                return;
            }
        };
        match self.transport.connect(addr) {
            Ok(peer) => {
                self.server = Some(peer);
                self.link_up = false;
                self.stage = Stage::Connecting;
                self.id = 0;
                self.username = username;
                self.password_md5 = password_md5;
            }
            Err(e) => self.emit(Event::ConnectFailed {
                reason: e.to_string(),
            }),
        }
    }

    /// Drains the Transport.
    pub(crate) fn service(&mut self) {
        // An I/O error from the socket is transient (e.g. an ICMP "port
        // unreachable" surfacing on Windows); ENet's own timeout decides
        // when a peer is gone.
        while let Ok(Some(event)) = self.transport.poll() {
            self.transport_event(event);
        }
    }

    /// Hangs up and gives the server a moment to hear it.
    pub(crate) fn shut_down(&mut self) {
        self.hang_up();
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        while self.server.is_some() && Instant::now() < deadline {
            self.service();
            std::thread::sleep(SERVICE_INTERVAL);
        }
    }

    fn transport_event(&mut self, event: TransportEvent) {
        match event {
            TransportEvent::Connected(peer) if Some(peer) == self.server => self.link_up = true,
            TransportEvent::Disconnected(peer) if Some(peer) == self.server => {
                let requested = self.stage == Stage::HangingUp;
                self.server = None;
                self.stage = Stage::Offline;
                self.id = 0;
                if self.link_up {
                    self.emit(Event::Disconnected { requested });
                } else {
                    self.emit(Event::ConnectFailed {
                        reason: "the server did not answer".into(),
                    });
                }
            }
            TransportEvent::Received { peer, data } if Some(peer) == self.server => {
                // A packet we can't read is dropped, as the Legacy Client does.
                if let Ok(packet) = ServerPacket::decode(&data) {
                    self.packet(packet);
                }
            }
            _ => {}
        }
    }

    fn packet(&mut self, packet: ServerPacket) {
        match packet {
            ServerPacket::Connect { id } => {
                if self.stage == Stage::Connecting {
                    self.id = id;
                    self.emit(Event::Connected { id });
                    self.log_in();
                }
            }
            ServerPacket::MesServer { subchannel, text } => {
                self.server_message(subchannel, text);
            }
            ServerPacket::NameAccepted { name, old_name } => {
                if let Stage::Naming { level, .. } = self.stage {
                    self.stage = Stage::Online;
                    self.emit(Event::LoggedIn {
                        id: self.id,
                        name,
                        level,
                    });
                    self.send_server(server::MOTD, String::new());
                } else if self.stage == Stage::Online {
                    self.emit(Event::NameChanged { name, old_name });
                }
            }
            ServerPacket::NameDenied => {
                if self.stage == Stage::Online {
                    self.emit(Event::NameDenied);
                } else if let Stage::Naming { name, level } = self.stage.clone() {
                    if name.ends_with("___") {
                        self.reject(LoginRejection::NameNotAccepted);
                    } else {
                        self.request_name(format!("{name}_"), level);
                    }
                }
            }
            ServerPacket::MesChannel {
                sender,
                subchannel,
                channel,
                text,
            } => self.emit(Event::ChannelMessage {
                channel,
                from: sender,
                subchannel,
                text,
            }),
            ServerPacket::MesChannelPeer {
                sender,
                subchannel,
                channel,
                text,
            } => self.emit(Event::PeerMessage {
                channel,
                from: sender,
                subchannel,
                text,
            }),
            ServerPacket::Joined {
                channel,
                description,
                peers,
            } => self.emit(Event::ChannelJoined {
                channel,
                description,
                peers,
            }),
            ServerPacket::JoinDenied => self.emit(Event::JoinDenied),
            ServerPacket::PeerJoined { channel, peer } => {
                self.emit(Event::PeerJoined { channel, peer });
            }
            ServerPacket::PeerLeft { channel, id, name } => {
                self.emit(Event::PeerLeft { channel, id, name });
            }
            ServerPacket::ChannelList(channels) => self.emit(Event::ChannelList(channels)),
            ServerPacket::ChannelCreated {
                channel,
                description,
            } => self.emit(Event::ChannelCreated {
                channel,
                description,
            }),
            ServerPacket::ChannelDestroyed { channel } => {
                self.emit(Event::ChannelDestroyed { channel });
            }
            ServerPacket::Description {
                channel,
                description,
            } => self.emit(Event::DescriptionChanged {
                channel,
                description,
            }),
            ServerPacket::DescriptionDenied => self.emit(Event::DescriptionDenied),
            ServerPacket::StatusChanged {
                id,
                channel,
                status,
                old,
            } => self.emit(Event::StatusChanged {
                channel,
                id,
                status,
                old,
            }),
            // Raw messages are never used by the game, and the peer list is
            // never sent.
            ServerPacket::RawMesChannel { .. }
            | ServerPacket::RawMesChannelPeer { .. }
            | ServerPacket::PeerList => {}
        }
    }

    fn log_in(&mut self) {
        self.stage = Stage::LoggingIn;
        let credentials = self.credentials();
        self.send_server(server::LOGIN, credentials);
    }

    fn request_name(&mut self, name: String, level: UserLevel) {
        self.send(ClientPacket::Name {
            id: self.id,
            name: name.clone(),
        });
        self.stage = Stage::Naming { name, level };
    }

    fn server_message(&mut self, subchannel: u8, text: String) {
        match (&self.stage, subchannel) {
            (_, server::MOTD) => self.emit(Event::Motd(text)),
            (_, server::SEARCH) => self.emit(Event::SearchResult(text)),
            (_, server::INFO) => match ranked_count(&text) {
                Some((tsu, fever)) => self.emit(Event::RankedCount { tsu, fever }),
                None => self.emit(Event::ServerMessage { subchannel, text }),
            },
            (_, server::MATCH) => match ranked_reply(&text) {
                Some(reply) => self.emit(Event::Ranked(reply)),
                None => self.emit(Event::ServerMessage { subchannel, text }),
            },
            (Stage::LoggingIn, server::LOGIN) => {
                if let Some(level) = login_level(&text) {
                    let name = self.username.clone();
                    self.request_name(name, level);
                } else if text == "passfail" {
                    self.reject(LoginRejection::WrongPassword);
                } else if text == "namefail" {
                    self.stage = Stage::UnknownAccount;
                    self.emit(Event::UnknownAccount);
                } else if text.starts_with("tempBanned") {
                    // `tokens.last().toInt()`: not a number reads as 0.
                    let seconds = text.rsplit('|').next().unwrap_or("").parse().unwrap_or(0);
                    self.reject(LoginRejection::TempBanned { seconds });
                } else {
                    self.emit(Event::ServerMessage { subchannel, text });
                }
            }
            (Stage::Registering, server::REGISTER) => match text.as_str() {
                "ok" => {
                    self.emit(Event::Registered);
                    self.log_in();
                }
                "countfail" => self.reject(LoginRejection::TooManyAccounts),
                _ => self.reject(LoginRejection::RegistrationRefused),
            },
            _ => self.emit(Event::ServerMessage { subchannel, text }),
        }
    }
}

/// The queue's number in `new|` and `find|`: 0 Tsu, 1 Fever.
fn queue_number(rules: RankedRules) -> u8 {
    match rules {
        RankedRules::Tsu => 0,
        RankedRules::Fever => 1,
    }
}

/// `<x>|<tsu>|<fever>` (`playerCountMessageReceived`).
fn ranked_count(text: &str) -> Option<(u32, u32)> {
    let tokens: Vec<&str> = text.split('|').collect();
    match tokens.as_slice() {
        [_, tsu, fever, ..] => Some((tsu.trim().parse().ok()?, fever.trim().parse().ok()?)),
        _ => None,
    }
}

/// `rankedMatchmessageReceived`: `match` needs exactly 8 tokens, `end` 1
/// and `result` 3; numbers that don't read are 0, as `toInt` gives.
fn ranked_reply(text: &str) -> Option<RankedReply> {
    let tokens: Vec<&str> = text.split('|').collect();
    let number = |t: &str| t.trim().parse().unwrap_or(0);
    match tokens.as_slice() {
        ["empty", ..] => Some(RankedReply::Waiting),
        [
            "match",
            channel,
            opponent,
            rating,
            deviation,
            wins,
            losses,
            first_to,
        ] => Some(RankedReply::Matched(RankedMatch {
            channel: (*channel).to_owned(),
            opponent: (*opponent).to_owned(),
            rating: (*rating).to_owned(),
            deviation: (*deviation).to_owned(),
            wins: number(wins),
            losses: number(losses),
            first_to: number(first_to),
        })),
        ["end"] => Some(RankedReply::SeriesEnded),
        ["result", rating, deviation] => Some(RankedReply::Rating {
            rating: (*rating).to_owned(),
            deviation: (*deviation).to_owned(),
        }),
        _ => None,
    }
}

/// `ok` or `ok:<level>`: 1 is admin, 2 moderator, anything else a player.
fn login_level(reply: &str) -> Option<UserLevel> {
    match reply.strip_prefix("ok")? {
        "" => Some(UserLevel::Player),
        level => Some(match level.strip_prefix(':')? {
            "1" => UserLevel::Admin,
            "2" => UserLevel::Moderator,
            _ => UserLevel::Player,
        }),
    }
}

/// The lowercase hex MD5 the server expects instead of the password.
pub fn password_md5(password: &str) -> String {
    md5_hex(password)
}

pub(crate) fn md5_hex(password: &str) -> String {
    Md5::digest(password.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `host:port` or `host`, which means port 2424. ENet hosts here are IPv4,
/// so an IPv4 address wins when a name has both.
fn resolve(server: &str) -> Result<SocketAddr, String> {
    let server = server.trim();
    let addrs: Vec<SocketAddr> = match server.to_socket_addrs() {
        Ok(addrs) => addrs.collect(),
        Err(_) => (server, LEGACY_PORT)
            .to_socket_addrs()
            .map_err(|e| format!("{server}: {e}"))?
            .collect(),
    };
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| addrs.first())
        .copied()
        .ok_or_else(|| format!("{server}: no address"))
}
