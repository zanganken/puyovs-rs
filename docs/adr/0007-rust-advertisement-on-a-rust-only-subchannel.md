# Rust Clients advertise themselves with direct messages on a Rust-only subchannel

A Legacy Client queues any unknown game-channel message from a player into that player's FIFO, where it blocks every message behind it and stalls the Match. So a Rust Client never sends a Rust-only message to a peer that hasn't sent it a Rust Advertisement. Every Rust-only feature must fall back to plain Legacy behaviour. The first such feature is the exact Join Log.

A Rust Advertisement is `rs|<N>`, sent as a message to one peer (`PT_MESCHANNELPEER`) on subchannel 82. Legacy doesn't use that subchannel: it uses 0–4, and the server uses 9. `N` is a Rust-only capability version, separate from the Legacy version in channel and queue names. A Legacy Client silently drops a direct message on an unknown subchannel, whatever the sender's status and in the lobby or a Room, so the message can't stall a Match or show up anywhere.

A Rust Client sends its Rust Advertisement:

- when it joins any channel (the lobby or a Room), to every peer in the join reply;
- when another peer joins a channel it is in, to that peer.

Each pair of peers is then covered in both directions, whoever joins first. There is no acknowledgement or retry: ENet delivers reliably. All later Rust-only messages use the same subchannel, and Rust Clients ignore keywords they don't know, so new messages can be added without breaking older Rust Clients.

Build 31 is closed source, so this was tested live on a local copy of the server: Build 31 drops these messages in the lobby, between players mid-Match and between Matches, to and from a Spectator, and from a peer still at status 0, and the server relays them unchanged ([Test Build 31 with Rust Advertisements on subchannel 82](https://github.com/zanganken/puyovs-rs/issues/25)).

## Considered Options

- **A trailing `rs:<N>` field on `update|`** (the earlier ADR 0005): Build 31 accepts the extra field, but `update|` only goes from a seated player to a peer who joins later. Two opponents starting a Match don't exchange it, and Spectators never send it, so most of the peers that need to know never find out.
- **Sending `update|` at other times**: Legacy overwrites the character, seed and win count from it, and the same message sent to the whole Room stalls the Match.
- **The status byte**: it shows the "away" icon in the lobby, and in a Room any status other than 2 makes the peer count as a player.
- **Extra fields in the challenge text**: Legacy ignores them, but only the two players of a lobby challenge receive them, so this misses ranked matches, Spectators and the lobby.
- **Raw messages**: the server wraps them as channel messages, and Legacy reads them as garbage.
