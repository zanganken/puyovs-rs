//! Transport, PVS packet codec, session and Room. Must not depend on Bevy.
//!
//! The app talks to the network through a [`NetHandle`]: it sends
//! [`Command`]s and polls [`Event`]s, while a dedicated thread services the
//! [`transport::Transport`] every few milliseconds. Tests run the same handle
//! over [`transport::LoopbackNetwork`], against a scripted server or the dev
//! relay (`puyovs-relay`).
//!
//! # ENet adapter: `rusty_enet` (spike #35)
//!
//! The [`transport::Transport`] seam is backed by [`transport::EnetTransport`],
//! built on `rusty_enet` 0.4.1 (a pure-Rust translation of ENet 1.3.18). The
//! `enet-sys` fallback is not needed and does not exist.
//!
//! Why: `rusty_enet` interoperates with C ENet 1.3.6, the version the Legacy
//! Source vendors, under the Legacy wire setup (10 channels, everything
//! reliable on channel 0, no compression, no checksum, no bandwidth limits).
//! `tests/enet_interop.rs` proves it as both client and server, with packets
//! both ways, including a reliable packet bigger than one MTU (fragmented).
//! It needs no C toolchain or `unsafe` FFI of our own, and it works the same
//! on Windows, macOS and Linux.
//!
//! The check passes against the pristine ENet 1.3.6 release and against the
//! Legacy Source's vendored copy, which adds a few backported hardening
//! patches but no wire changes. Run it with
//! `crates/puyovs-net/tests/enet-interop/run.sh`; CI runs it on Linux.

pub mod challenge;
pub mod friendly;
mod handle;
pub mod packet;
pub mod ranked;
pub mod room;
pub mod server_list;
mod session;
pub mod subchannel;
pub mod transport;
pub mod version;

pub use handle::{
    Command, Event, LoginRejection, NetHandle, RankedMatch, RankedReply, RankedRules, UserLevel,
};
pub use room::{CloseReason, Room, RoomConfig, RoomEvent, RoomSeat, RoomState};
pub use session::password_md5;
