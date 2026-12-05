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
