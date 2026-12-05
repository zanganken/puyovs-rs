# PuyoVS Rust Port

A Rust rewrite of PuyoVS, a GPL-3.0 falling-block puzzle game, for Windows, Linux and macOS. It stays faithful to the original's gameplay and user content.

## Language

**Legacy Client**:
The existing C++/Qt PuyoVS client from the puyonexus/puyovs repository.
_Avoid_: old client, original, C++ client

**Rust Client**:
The new client this repository builds; a faithful port of the **Legacy Client**.
_Avoid_: new client, PuyoVS 3, port

**Wire Compatibility**:
The property that a **Rust Client** and a **Legacy Client** can join the same server and play each other.
_Avoid_: interop, cross-play

**User Content**:
Character, skin, sound and rule-set folders made by players for the **Legacy Client**, which the **Rust Client** must load unchanged.
_Avoid_: mods, custom assets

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

**Rule Set**:
A named set of game rules (Tsu, Fever, Fever 15th, EndlessFeverVS, and the offline modes) that a **Match** is played under, adjusted by room options.
_Avoid_: mode, rules

**Legacy Rule**:
A behaviour of the **Legacy Client** that other players or replays can see, kept on purpose in the **Rust Client** under a stable name and with its own test.
_Avoid_: quirk, bug-compat
