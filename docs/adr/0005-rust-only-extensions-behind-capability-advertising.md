# Rust-only extensions only between Rust Clients that have advertised them

A Legacy Client queues any unknown game-channel message from a player into that player's FIFO, where it blocks every message behind it and stalls the Match. So the Rust Client never sends a non-Legacy message to a peer that hasn't advertised support. Support is advertised as an extra trailing `rs:<N>` field on the `update|` message, which Legacy parses positionally and ignores beyond its known fields; `N` is a Rust-only capability version, separate from the Legacy `PVSVERSION = 32` baked into channel names. Rust-only features (the first is the exact mid-game Join Log) travel only as peer-targeted messages between advertised Rust Clients, and must always fall back to plain Legacy behaviour.

## Considered Options

- **Legacy messages only**: safest, but rules out an exact spectator join and any later Rust-to-Rust feature.
- **A new message broadcast to the room**: blocks Legacy players' queues.
- **A token in the room description or status byte**: the description is per room, not per peer, and Legacy treats any status other than 2 as "player joined".
