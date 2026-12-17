# PuyoVS Rust Port

A Rust rewrite of PuyoVS, a GPL-3.0 falling-block puzzle game, for Windows, Linux and macOS. It stays faithful to the original's gameplay and user content.

## Language

**Legacy Client**:
The closed-source PuyoVS Build 31 client that players run on the live server today.
_Avoid_: old client, original, C++ client, v31

**Legacy Source**:
The open-source PuyoVS code in the puyonexus/puyovs repository (version 32), read and run to learn how the **Legacy Client** behaves, and trusted wherever the two were found to match.
_Avoid_: v32 client, upstream, the original

**Rust Client**:
The new client this repository builds; a faithful port of the **Legacy Client**.
_Avoid_: new client, PuyoVS 3, port

**Wire Compatibility**:
The property that a **Rust Client** and a **Legacy Client** can join the same server and play each other.
_Avoid_: interop, cross-play

**User Content**:
Character, skin, sound and rule-set folders made by players for the **Legacy Client**, which the **Rust Client** must load unchanged.
_Avoid_: mods, custom assets

**Bundle**:
One named folder of **User Content**: a puyo skin, a background, a sound set or a character.
_Avoid_: pack, theme, skin (for anything but puyo skins)

**Content Folder**:
A folder the **Rust Client** reads **User Content** from in place: the read-only built-in one holding the shipped defaults, the player's own `User/` folder, or one the player added.
_Avoid_: library, mod folder, import

**Character Slot**:
One of the 24 fixed characters a player picks for a **Match**, identified on the wire by its number and drawn with whatever character **Bundle** each client has mapped to it.
_Avoid_: character (for the number), character skin (for the slot)

**Playlist**:
The ordered list of music tracks a player has set up for one kind of music, normal or Fever; a **Match** plays from the normal one and fades to the Fever one during Fever.
_Avoid_: playlist (for the list of saved replays: say replay list), music folder

### Game logic

**Match**:
One game between two or more **Seats**, from the ready signal until a winner is decided, advanced one **Tick** at a time.
_Avoid_: game, round, session

**Seat**:
One player's place in a **Match**: their board, queue, garbage and fever state.
_Avoid_: player slot, board

**Local Seat**:
A **Seat** played on this machine (by a person or a CPU), whose outcomes this client decides and announces.
_Avoid_: human player, own player

**Remote Seat**:
A **Seat** played on another client, which this client re-simulates from the messages that client sends.
_Avoid_: online player, opponent board

**Replayed Seat**:
A **Seat** whose placements come from a recorded replay, while everything else about it is re-simulated.
_Avoid_: replay human

**Tick**:
One step of the **Match**, every 16 ms (62.5 per second), the only unit of time the game logic knows.
_Avoid_: frame, update

**Button**:
One of the seven game inputs (Up, Down, Left, Right, A, B, Start) that a **Local Seat**'s player presses each **Tick**.
_Avoid_: key, action, control

**Binding**:
The keyboard key or gamepad input that presses a **Button**.
_Avoid_: mapping, keybind, control

**Rule Set**:
A named set of game rules (Tsu, Fever, Fever 15th, EndlessFeverVS, and the offline modes) that a **Match** is played under, adjusted by room options.
_Avoid_: mode, rules

**Legacy Rule**:
A behaviour of the **Legacy Client** that other players or replays can see, kept on purpose in the **Rust Client** under a stable name and with its own test.
_Avoid_: quirk, bug-compat

**Conformance**:
The property that the **Rust Client**'s game logic reaches the same outcomes as the **Legacy Client**'s from the same **Match** setup and messages.
_Avoid_: parity, accuracy, correctness

**Divergence**:
The first **Tick** at which the **Rust Client** and the **Legacy Client** disagree about a **Seat** in the same **Match**.
_Avoid_: mismatch, diff

### Online play

**Room**:
The server channel where a **Series** of **Matches** is played, joined by players and **Spectators**.
_Avoid_: channel, lobby, game room

**Spectator**:
A member of a **Room** who watches its **Matches** without holding a **Seat**.
_Avoid_: observer, viewer

**Series**:
The run of **Matches** played in one **Room**, with each player's win count carried from one **Match** to the next.
_Avoid_: set, best-of, session

**Join Log**:
A **Rust Client** player's record of a **Match** in progress (its setup and every message applied so far), sent to a joining **Rust Client** so it can re-simulate the **Match** exactly.
_Avoid_: snapshot, catch-up data

**Rust Advertisement**:
A **Rust Client** telling one peer that it is a **Rust Client**, and which version of the Rust-only features it supports. Rust-only messages go only to peers that have sent one.
_Avoid_: hello, handshake, rs flag

**Rejoin**:
A disconnected player's return to the same **Room**, keeping their **Series** wins; the **Match** in progress at the disconnect is still lost.
_Avoid_: reconnect, resume
