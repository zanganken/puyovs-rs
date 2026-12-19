//! Subchannel numbers: the byte every message carries to say what it is
//! (`Client/netclient.h`, `Puyolib/global.h`, ADR 0007).

/// Subchannels of channel and peer messages.
pub mod channel {
    /// Chat in a chatroom or Room.
    pub const CHAT: u8 = 0;
    /// Lobby challenge invitations (and `autoreject` / `cancel`).
    pub const CHALLENGE: u8 = 1;
    /// `accept` / `reject` replies to a challenge.
    pub const CHALLENGE_RESPONSE: u8 = 2;
    /// All in-Match traffic (the game-channel codec).
    pub const GAME: u8 = 3;
    /// Private chat.
    pub const CHAT_PRIVATE: u8 = 4;
    /// Rust-only messages, starting with the Rust Advertisement (ADR 0007).
    pub const RUST: u8 = 82;
}

/// Subchannels of messages to and from the server.
pub mod server {
    pub const DEBUG: u8 = 0;
    /// User info: the message is a nickname.
    pub const USER_INFO: u8 = 1;
    /// `user|md5hex(password)`; replies `ok[:level]`, `passfail`, `namefail`,
    /// `tempBanned|secs`.
    pub const LOGIN: u8 = 2;
    /// `user|md5hex(password)`; replies `ok`, `countfail`, anything else.
    pub const REGISTER: u8 = 3;
    pub const ERROR: u8 = 4;
    pub const MODERATOR: u8 = 5;
    pub const ADMIN: u8 = 6;
    /// Kick messages.
    pub const RESPONSE: u8 = 7;
    /// An empty request; the reply is the message of the day.
    pub const MOTD: u8 = 8;
    /// The ranked queue: `new|31|<0 tsu, 1 fever>`, `find|..`, replies.
    pub const MATCH: u8 = 9;
    /// Player search.
    pub const SEARCH: u8 = 10;
    /// `getrankedcount|31`; reply `<x>|<tsu>|<fever>`.
    pub const INFO: u8 = 11;
}
