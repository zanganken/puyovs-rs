//! The wire version and the names built from it.
//!
//! The Legacy protocol has no version handshake: the version is baked into
//! every channel name and ranked request, so clients of different versions
//! never see each other (`Client/netclient.cpp`, `Client/common.h`). The Rust
//! Client claims Build 31 ([ADR 0008]). Changing it is a new decision, not a
//! setting, so it is one constant and every name goes through this module.
//!
//! [ADR 0008]: https://github.com/zanganken/puyovs-rs/blob/main/docs/adr/0008-target-build-31.md

/// The wire version: Build 31.
pub const VERSION: u32 = 31;

/// The main chatroom every client creates or joins after logging in.
pub const LOBBY: &str = "Main";

/// The description the Legacy Client gives the lobby when it creates it.
pub const LOBBY_DESCRIPTION: &str = "PuyoVS main lobby.";

/// The kinds of channel, told apart by their prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    /// `PVSL0031<name>`: a chatroom, the lobby included.
    Chatroom,
    /// `PVSM0031<nick><id><counter>[:<password md5>]`: a friendly Room.
    FriendlyRoom,
    /// `PVST31...`: a ranked Tsu Room, named by the server.
    RankedTsu,
    /// `PVSF31...`: a ranked Fever Room, named by the server.
    RankedFever,
}

impl ChannelKind {
    /// The prefix of this kind's channel names: chatrooms and friendly Rooms
    /// pad the version to 4 digits, ranked Rooms don't.
    pub fn prefix(self) -> String {
        match self {
            Self::Chatroom => format!("PVSL{VERSION:04}"),
            Self::FriendlyRoom => format!("PVSM{VERSION:04}"),
            Self::RankedTsu => format!("PVST{VERSION}"),
            Self::RankedFever => format!("PVSF{VERSION}"),
        }
    }

    /// The wire name of a channel of this kind.
    pub fn channel(self, rest: &str) -> String {
        format!("{}{rest}", self.prefix())
    }

    /// Splits a wire channel name into its kind and the part after the
    /// prefix. Channels of other versions, and unknown ones, give `None`:
    /// the Legacy Client neither lists nor joins them.
    pub fn of(channel: &str) -> Option<(Self, &str)> {
        [
            Self::Chatroom,
            Self::FriendlyRoom,
            Self::RankedTsu,
            Self::RankedFever,
        ]
        .into_iter()
        .find_map(|kind| {
            channel
                .strip_prefix(kind.prefix().as_str())
                .map(|rest| (kind, rest))
        })
    }
}
