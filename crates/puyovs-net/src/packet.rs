//! The PVS packet codec (`PVS_ENet/PVS_Packet.h`, `PVS_Client.cpp`,
//! `PVS_Server.cpp`).
//!
//! A packet is one type byte, then fields: `u8`s raw, `u32`s big-endian, and
//! strings as UTF-8 bytes ending in one NUL. ENet frames the packet, so there
//! is no length field. Several types are laid out differently in each
//! direction (the server drops or adds the sender id, and answers requests
//! with an ok byte), so there is one enum per direction:
//! [`ClientPacket`] (client to server) and [`ServerPacket`] (server to client).
//! Between them they cover all 16 types.
//!
//! Decoding is as lenient as the Legacy reader where that is harmless:
//! trailing bytes are ignored and invalid UTF-8 is replaced. It never panics:
//! anything else malformed is a [`PacketError`].

use std::fmt;

const PT_CONNECT: u8 = 1;
const PT_MESSERVER: u8 = 2;
const PT_MESCHANNEL: u8 = 3;
const PT_MESCHANNELPEER: u8 = 4;
const PT_RAWMESCHANNEL: u8 = 5;
const PT_RAWMESCHANNELPEER: u8 = 6;
const PT_NAME: u8 = 7;
const PT_REQUESTNEWCHANNEL: u8 = 8;
const PT_REQUESTJOINCHANNEL: u8 = 9;
const PT_REQUESTLEAVECHANNEL: u8 = 10;
const PT_PEERJOINCHANNEL: u8 = 11;
const PT_PEERLIST: u8 = 12;
const PT_CHANNELLIST: u8 = 13;
const PT_NEWCHANNEL: u8 = 14;
const PT_CHANGEDESCRIPTION: u8 = 15;
const PT_CHANGESTATUS: u8 = 16;

/// Why a packet could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketError {
    /// No bytes at all.
    Empty,
    /// The type byte is not one of the 16 PVS types.
    UnknownType(u8),
    /// A PVS type that only the other direction sends.
    WrongDirection(u8),
    /// A field runs past the end of the packet (including a string with no
    /// NUL inside the packet).
    Truncated,
    /// A raw message with length 0, which the server refuses.
    EmptyRaw,
    /// `PT_NEWCHANNEL`'s create byte was neither 0 nor 1.
    BadFlag(u8),
}

impl fmt::Display for PacketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty packet"),
            Self::UnknownType(t) => write!(f, "unknown packet type {t}"),
            Self::WrongDirection(t) => write!(f, "packet type {t} is not sent in this direction"),
            Self::Truncated => write!(f, "packet is truncated"),
            Self::EmptyRaw => write!(f, "raw message of length 0"),
            Self::BadFlag(b) => write!(f, "bad create flag {b}"),
        }
    }
}

impl std::error::Error for PacketError {}

/// A member of a channel, as listed in a join reply or join notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPeer {
    pub id: u32,
    pub name: String,
    pub status: u8,
}

/// One entry of the server's channel list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelInfo {
    pub name: String,
    pub description: String,
}

/// A packet a client sends to the server. Every field that names "the
/// client" carries its server-assigned id; the server trusts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientPacket {
    /// `PT_CONNECT`: a debug string the server prints. Clients never send it.
    Debug { text: String },
    /// `PT_MESSERVER`: a request to the server on a server subchannel
    /// (login, register, MOTD, ranked, search, ...).
    MesServer {
        sender: u32,
        subchannel: u8,
        text: String,
    },
    /// `PT_MESCHANNEL`: a message to every other member of `channel`.
    MesChannel {
        sender: u32,
        subchannel: u8,
        channel: String,
        text: String,
    },
    /// `PT_MESCHANNELPEER`: a message to one member of `channel`.
    MesChannelPeer {
        sender: u32,
        subchannel: u8,
        target: u32,
        channel: String,
        text: String,
    },
    /// `PT_RAWMESCHANNEL`: binary payload, never used by the game.
    RawMesChannel {
        sender: u32,
        subchannel: u8,
        channel: String,
        data: Vec<u8>,
    },
    /// `PT_RAWMESCHANNELPEER`: binary payload, never used by the game.
    RawMesChannelPeer {
        sender: u32,
        subchannel: u8,
        target: u32,
        channel: String,
        data: Vec<u8>,
    },
    /// `PT_NAME`: asks for a nickname.
    Name { id: u32, name: String },
    /// `PT_REQUESTNEWCHANNEL`: creates `channel` if it doesn't exist, then
    /// joins it.
    NewChannel {
        id: u32,
        channel: String,
        description: String,
        status: u8,
        lock: bool,
        autodestroy: bool,
    },
    /// `PT_REQUESTJOINCHANNEL`: joins an existing channel.
    JoinChannel {
        id: u32,
        channel: String,
        status: u8,
    },
    /// `PT_REQUESTLEAVECHANNEL`.
    LeaveChannel { id: u32, channel: String },
    /// `PT_CHANNELLIST`: asks for the channel list.
    ChannelList { id: u32 },
    /// `PT_CHANGEDESCRIPTION`: the only request without an id.
    ChangeDescription {
        channel: String,
        description: String,
    },
    /// `PT_CHANGESTATUS`: this client's status byte in `channel`.
    ChangeStatus {
        id: u32,
        channel: String,
        status: u8,
    },
}

/// A packet the server sends to a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerPacket {
    /// `PT_CONNECT`: the client's server-assigned id, sent on connect.
    Connect { id: u32 },
    /// `PT_MESSERVER`: a reply or notice on a server subchannel.
    MesServer { subchannel: u8, text: String },
    /// `PT_MESCHANNEL`: a channel message from `sender`.
    MesChannel {
        sender: u32,
        subchannel: u8,
        channel: String,
        text: String,
    },
    /// `PT_MESCHANNELPEER`: a message from `sender` to this client only.
    MesChannelPeer {
        sender: u32,
        subchannel: u8,
        channel: String,
        text: String,
    },
    /// `PT_RAWMESCHANNEL`, as the Legacy client reads it. Never used.
    RawMesChannel {
        sender: u32,
        subchannel: u8,
        channel: String,
        data: Vec<u8>,
    },
    /// `PT_RAWMESCHANNELPEER`, as the Legacy client reads it. Never used.
    RawMesChannelPeer {
        sender: u32,
        subchannel: u8,
        channel: String,
        data: Vec<u8>,
    },
    /// `PT_NAME` with ok = 1.
    NameAccepted { name: String, old_name: String },
    /// `PT_NAME` with ok = 0: the name is in use.
    NameDenied,
    /// `PT_REQUESTJOINCHANNEL` with ok = 1: the members, this client included.
    Joined {
        channel: String,
        description: String,
        peers: Vec<ChannelPeer>,
    },
    /// `PT_REQUESTJOINCHANNEL` with ok = 0. It doesn't say which channel.
    JoinDenied,
    /// `PT_PEERJOINCHANNEL` with join = 1.
    PeerJoined { channel: String, peer: ChannelPeer },
    /// `PT_PEERJOINCHANNEL` with join = 0. The server writes the status as a
    /// four-byte `int` 0; it carries nothing.
    PeerLeft {
        channel: String,
        id: u32,
        name: String,
    },
    /// `PT_PEERLIST`: defined, never sent with a payload.
    PeerList,
    /// `PT_CHANNELLIST`.
    ChannelList(Vec<ChannelInfo>),
    /// `PT_NEWCHANNEL` with create = 1, sent to every connected peer.
    ChannelCreated {
        channel: String,
        description: String,
    },
    /// `PT_NEWCHANNEL` with create = 0, sent to every connected peer.
    ChannelDestroyed { channel: String },
    /// `PT_CHANGEDESCRIPTION`, sent to every connected peer.
    Description {
        channel: String,
        description: String,
    },
    /// `PT_CHANGEDESCRIPTION` with a lone 0 byte: no such channel, or its
    /// description is locked.
    DescriptionDenied,
    /// `PT_CHANGESTATUS`, sent to every member, the changer included.
    StatusChanged {
        id: u32,
        channel: String,
        status: u8,
        old: u8,
    },
}

impl ClientPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        match self {
            Self::Debug { text } => w.u8(PT_CONNECT).str(text),
            Self::MesServer {
                sender,
                subchannel,
                text,
            } => w.u8(PT_MESSERVER).u32(*sender).u8(*subchannel).str(text),
            Self::MesChannel {
                sender,
                subchannel,
                channel,
                text,
            } => w
                .u8(PT_MESCHANNEL)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .str(text),
            Self::MesChannelPeer {
                sender,
                subchannel,
                target,
                channel,
                text,
            } => w
                .u8(PT_MESCHANNELPEER)
                .u32(*sender)
                .u8(*subchannel)
                .u32(*target)
                .str(channel)
                .str(text),
            Self::RawMesChannel {
                sender,
                subchannel,
                channel,
                data,
            } => w
                .u8(PT_RAWMESCHANNEL)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .raw(data),
            Self::RawMesChannelPeer {
                sender,
                subchannel,
                target,
                channel,
                data,
            } => w
                .u8(PT_RAWMESCHANNELPEER)
                .u32(*sender)
                .u8(*subchannel)
                .u32(*target)
                .str(channel)
                .raw(data),
            Self::Name { id, name } => w.u8(PT_NAME).u32(*id).str(name),
            Self::NewChannel {
                id,
                channel,
                description,
                status,
                lock,
                autodestroy,
            } => w
                .u8(PT_REQUESTNEWCHANNEL)
                .u32(*id)
                .str(channel)
                .str(description)
                .u8(*status)
                .u8(u8::from(*lock))
                .u8(u8::from(*autodestroy)),
            Self::JoinChannel {
                id,
                channel,
                status,
            } => w
                .u8(PT_REQUESTJOINCHANNEL)
                .u32(*id)
                .str(channel)
                .u8(*status),
            Self::LeaveChannel { id, channel } => {
                w.u8(PT_REQUESTLEAVECHANNEL).u32(*id).str(channel)
            }
            Self::ChannelList { id } => w.u8(PT_CHANNELLIST).u32(*id),
            Self::ChangeDescription {
                channel,
                description,
            } => w.u8(PT_CHANGEDESCRIPTION).str(channel).str(description),
            Self::ChangeStatus {
                id,
                channel,
                status,
            } => w.u8(PT_CHANGESTATUS).u32(*id).str(channel).u8(*status),
        };
        w.0
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, PacketError> {
        let mut r = Reader::new(bytes)?;
        Ok(match r.kind {
            PT_CONNECT => Self::Debug { text: r.str()? },
            PT_MESSERVER => Self::MesServer {
                sender: r.u32()?,
                subchannel: r.u8()?,
                text: r.str()?,
            },
            PT_MESCHANNEL => Self::MesChannel {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                text: r.str()?,
            },
            PT_MESCHANNELPEER => Self::MesChannelPeer {
                sender: r.u32()?,
                subchannel: r.u8()?,
                target: r.u32()?,
                channel: r.str()?,
                text: r.str()?,
            },
            PT_RAWMESCHANNEL => Self::RawMesChannel {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                data: r.raw()?,
            },
            PT_RAWMESCHANNELPEER => Self::RawMesChannelPeer {
                sender: r.u32()?,
                subchannel: r.u8()?,
                target: r.u32()?,
                channel: r.str()?,
                data: r.raw()?,
            },
            PT_NAME => Self::Name {
                id: r.u32()?,
                name: r.str()?,
            },
            PT_REQUESTNEWCHANNEL => Self::NewChannel {
                id: r.u32()?,
                channel: r.str()?,
                description: r.str()?,
                status: r.u8()?,
                lock: r.u8()? != 0,
                autodestroy: r.u8()? != 0,
            },
            PT_REQUESTJOINCHANNEL => Self::JoinChannel {
                id: r.u32()?,
                channel: r.str()?,
                status: r.u8()?,
            },
            PT_REQUESTLEAVECHANNEL => Self::LeaveChannel {
                id: r.u32()?,
                channel: r.str()?,
            },
            PT_CHANNELLIST => Self::ChannelList { id: r.u32()? },
            PT_CHANGEDESCRIPTION => Self::ChangeDescription {
                channel: r.str()?,
                description: r.str()?,
            },
            PT_CHANGESTATUS => Self::ChangeStatus {
                id: r.u32()?,
                channel: r.str()?,
                status: r.u8()?,
            },
            PT_PEERJOINCHANNEL | PT_PEERLIST | PT_NEWCHANNEL => {
                return Err(PacketError::WrongDirection(r.kind));
            }
            other => return Err(PacketError::UnknownType(other)),
        })
    }
}

impl ServerPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        match self {
            Self::Connect { id } => w.u8(PT_CONNECT).u32(*id),
            Self::MesServer { subchannel, text } => w.u8(PT_MESSERVER).u8(*subchannel).str(text),
            Self::MesChannel {
                sender,
                subchannel,
                channel,
                text,
            } => w
                .u8(PT_MESCHANNEL)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .str(text),
            Self::MesChannelPeer {
                sender,
                subchannel,
                channel,
                text,
            } => w
                .u8(PT_MESCHANNELPEER)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .str(text),
            Self::RawMesChannel {
                sender,
                subchannel,
                channel,
                data,
            } => w
                .u8(PT_RAWMESCHANNEL)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .raw(data),
            Self::RawMesChannelPeer {
                sender,
                subchannel,
                channel,
                data,
            } => w
                .u8(PT_RAWMESCHANNELPEER)
                .u32(*sender)
                .u8(*subchannel)
                .str(channel)
                .raw(data),
            Self::NameAccepted { name, old_name } => w.u8(PT_NAME).u8(1).str(name).str(old_name),
            Self::NameDenied => w.u8(PT_NAME).u8(0),
            Self::Joined {
                channel,
                description,
                peers,
            } => {
                let count = u32::try_from(peers.len()).unwrap_or(u32::MAX);
                w.u8(PT_REQUESTJOINCHANNEL)
                    .u8(1)
                    .str(channel)
                    .str(description)
                    .u32(count);
                for peer in peers {
                    w.u32(peer.id).str(&peer.name).u8(peer.status);
                }
                &mut w
            }
            Self::JoinDenied => w.u8(PT_REQUESTJOINCHANNEL).u8(0),
            Self::PeerJoined { channel, peer } => w
                .u8(PT_PEERJOINCHANNEL)
                .u8(1)
                .str(channel)
                .u32(peer.id)
                .str(&peer.name)
                .u8(peer.status),
            // `writeValue(0)` writes an int: four bytes.
            Self::PeerLeft { channel, id, name } => w
                .u8(PT_PEERJOINCHANNEL)
                .u8(0)
                .str(channel)
                .u32(*id)
                .str(name)
                .u32(0),
            Self::PeerList => w.u8(PT_PEERLIST),
            Self::ChannelList(channels) => {
                let count = u32::try_from(channels.len()).unwrap_or(u32::MAX);
                w.u8(PT_CHANNELLIST).u32(count);
                for channel in channels {
                    w.str(&channel.name).str(&channel.description);
                }
                &mut w
            }
            Self::ChannelCreated {
                channel,
                description,
            } => w.u8(PT_NEWCHANNEL).u8(1).str(channel).str(description),
            Self::ChannelDestroyed { channel } => w.u8(PT_NEWCHANNEL).u8(0).str(channel),
            Self::Description {
                channel,
                description,
            } => w.u8(PT_CHANGEDESCRIPTION).str(channel).str(description),
            Self::DescriptionDenied => w.u8(PT_CHANGEDESCRIPTION).u8(0),
            Self::StatusChanged {
                id,
                channel,
                status,
                old,
            } => w
                .u8(PT_CHANGESTATUS)
                .u32(*id)
                .str(channel)
                .u8(*status)
                .u8(*old),
        };
        w.0
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, PacketError> {
        let mut r = Reader::new(bytes)?;
        Ok(match r.kind {
            PT_CONNECT => Self::Connect { id: r.u32()? },
            PT_MESSERVER => Self::MesServer {
                subchannel: r.u8()?,
                text: r.str()?,
            },
            PT_MESCHANNEL => Self::MesChannel {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                text: r.str()?,
            },
            PT_MESCHANNELPEER => Self::MesChannelPeer {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                text: r.str()?,
            },
            PT_RAWMESCHANNEL => Self::RawMesChannel {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                data: r.raw()?,
            },
            PT_RAWMESCHANNELPEER => Self::RawMesChannelPeer {
                sender: r.u32()?,
                subchannel: r.u8()?,
                channel: r.str()?,
                data: r.raw()?,
            },
            PT_NAME => {
                if r.u8()? != 0 {
                    Self::NameAccepted {
                        name: r.str()?,
                        old_name: r.str()?,
                    }
                } else {
                    Self::NameDenied
                }
            }
            PT_REQUESTJOINCHANNEL => {
                if r.u8()? != 0 {
                    let channel = r.str()?;
                    let description = r.str()?;
                    let count = r.u32()?;
                    let mut peers = Vec::new();
                    for _ in 0..count {
                        peers.push(ChannelPeer {
                            id: r.u32()?,
                            name: r.str()?,
                            status: r.u8()?,
                        });
                    }
                    Self::Joined {
                        channel,
                        description,
                        peers,
                    }
                } else {
                    Self::JoinDenied
                }
            }
            PT_PEERJOINCHANNEL => {
                let join = r.u8()?;
                let channel = r.str()?;
                let id = r.u32()?;
                let name = r.str()?;
                if join != 0 {
                    Self::PeerJoined {
                        channel,
                        peer: ChannelPeer {
                            id,
                            name,
                            status: r.u8()?,
                        },
                    }
                } else {
                    Self::PeerLeft { channel, id, name }
                }
            }
            PT_PEERLIST => Self::PeerList,
            PT_CHANNELLIST => {
                let count = r.u32()?;
                let mut channels = Vec::new();
                for _ in 0..count {
                    channels.push(ChannelInfo {
                        name: r.str()?,
                        description: r.str()?,
                    });
                }
                Self::ChannelList(channels)
            }
            PT_NEWCHANNEL => match r.u8()? {
                0 => Self::ChannelDestroyed { channel: r.str()? },
                1 => Self::ChannelCreated {
                    channel: r.str()?,
                    description: r.str()?,
                },
                other => return Err(PacketError::BadFlag(other)),
            },
            PT_CHANGEDESCRIPTION => {
                if r.rest() == [0] {
                    Self::DescriptionDenied
                } else {
                    Self::Description {
                        channel: r.str()?,
                        description: r.str()?,
                    }
                }
            }
            PT_CHANGESTATUS => Self::StatusChanged {
                id: r.u32()?,
                channel: r.str()?,
                status: r.u8()?,
                old: r.u8()?,
            },
            PT_REQUESTNEWCHANNEL | PT_REQUESTLEAVECHANNEL => {
                return Err(PacketError::WrongDirection(r.kind));
            }
            other => return Err(PacketError::UnknownType(other)),
        })
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }

    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }

    /// Like the Legacy writer's `strlen`, a string stops at its first NUL.
    fn str(&mut self, s: &str) -> &mut Self {
        let bytes = s.as_bytes();
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        self.0.extend_from_slice(&bytes[..end]);
        self.0.push(0);
        self
    }

    fn raw(&mut self, data: &[u8]) -> &mut Self {
        let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
        self.u32(len);
        self.0.extend_from_slice(data);
        self
    }
}

struct Reader<'a> {
    kind: u8,
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, PacketError> {
        let (&kind, rest) = bytes.split_first().ok_or(PacketError::Empty)?;
        Ok(Self { kind, rest })
    }

    fn rest(&self) -> &'a [u8] {
        self.rest
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], PacketError> {
        if self.rest.len() < n {
            return Err(PacketError::Truncated);
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, PacketError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, PacketError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn str(&mut self) -> Result<String, PacketError> {
        let end = self
            .rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(PacketError::Truncated)?;
        let s = String::from_utf8_lossy(&self.rest[..end]).into_owned();
        self.rest = &self.rest[end + 1..];
        Ok(s)
    }

    fn raw(&mut self) -> Result<Vec<u8>, PacketError> {
        let len = self.u32()?;
        if len == 0 {
            return Err(PacketError::EmptyRaw);
        }
        let len = usize::try_from(len).map_err(|_| PacketError::Truncated)?;
        Ok(self.take(len)?.to_vec())
    }
}
