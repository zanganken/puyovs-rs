# Legacy Rule register

Each Legacy Rule is a behaviour of the Legacy Client that other players or replays can see, kept on purpose ([ADR 0003](adr/0003-clean-simulation-with-explicit-quirks.md)). It is hard-wired, with no runtime toggle. It has one home in the code, which names it in its doc comment, and one test with the same name in snake case. Every test drives a `Match` and asserts only on `view()` and `TickOutput`.

Legacy Source paths are relative to [puyonexus/puyovs](https://github.com/puyonexus/puyovs) at `13b628c`. Code paths are relative to `crates/puyovs-core/`, and tests are in `tests/legacy_rules.rs` unless the row says otherwise.

| Name | Behaviour | Legacy Source | Home | Test |
|---|---|---|---|---|
| `phase-tick-order` | Each Tick, a Seat runs every handler whose Phase is current in Legacy's fixed code order. A Phase ended by one handler runs its own handler in the same Tick if that handler comes later in the order, and waits a Tick if it comes earlier. This fixes how many Ticks each turn takes. | `Puyolib/Player.cpp:583-812` (`Player::play`), `Puyolib/RuleSet/RuleSet.cpp:1064-1124` (`TsuOnlineRuleSet::endPhase`) | `src/game/seat.rs` `play` | `phase_tick_order` |
| `tick-16ms` | One Tick is the integer `1000 / 60` = 16 ms, so the game runs at 62.5 Ticks per second ([ADR 0004](adr/0004-16ms-tick.md)). | `Client/gamewidgetgl.cpp:291-331` | `src/game/mod.rs` `TICK` | `tick_16ms` |
| `das` | Left or Right moves the piece on the Tick it is pressed. While held, it repeats on the 10th held Tick and then every 2 Ticks, but only while the opposite direction is released. | `Puyolib/MovePuyo.cpp:396-414` (`moveSpriteX`), `Puyolib/Controller.cpp:27-94` (`setState`) | `src/game/piece.rs` `Piece::shift` | `das` |
| `soft-drop` | Gravity adds 2 to the fall counter each Tick, and 100 is one row. Down adds `fastDrop` (48) per Tick, unless Left or Right is held; holding into a wall or stack still drops fast. Each row dropped with Down held, and each Down press on the floor, scores 1 point. | `Puyolib/MovePuyo.cpp:470-516` (`setSpriteY`), `Puyolib/RuleSet/RuleSet.cpp:103` | `src/game/piece.rs` `Piece::fall` | `soft_drop` |
| `own-piece-legal-p` | A placement (`p`) holds the axis cell, then the second puyo's cell, then two more cells that a doublet leaves at (-10, -10). Wall and floor kicks keep a locked piece's cells on the board. | `Puyolib/Field.cpp:657-720` (`createPuyo`), `Puyolib/MovePuyo.cpp:1153-1168` (`setType`) | `src/game/seat.rs` `Seat::placement` | `own_piece_legal_p` |
| `own-piece-orientation` | Rotation 0 puts the second puyo above the axis, 1 to its right, 2 below and 3 to its left. A turns clockwise and B counter-clockwise. The axis takes colour 1 and the second puyo colour 2, on the field and in `p`. | `Puyolib/MovePuyo.cpp:981-1024` (`setRotation`), `Puyolib/Field.cpp:756-760` | `src/game/piece.rs` `Piece::set_rotation` | `own_piece_orientation` |
| `own-piece-turns` | `m_turns` starts at 0 and goes up by one each time a piece locks. | `Puyolib/MovePuyo.cpp:1194-1205` (`placePuyos`) | `src/game/seat.rs` `Seat::move_piece` | `own_piece_turns` |
| `drop-bonus` | Soft-drop points pile up across turns and join the attack of the next chain. They are capped at 300 and used only by that chain's first link. | `Puyolib/Field.cpp:1244-1252` (`searchChain`) | `src/game/seat.rs` `Seat::drop_bonus_once` | `drop_bonus` |
| `peer-message-queue` | A Remote Seat's messages wait in one queue, in arrival order. Each Phase takes only the message it expects from the head (`g`/`n` while waiting for garbage, `m`/`q`/`p` while moving, `l` while waiting to lose, `fo` in any Phase), so an unexpected message at the head blocks everything behind it. `d` and `o` skip the queue and count the moment they arrive. | `Puyolib/Player.cpp:2368-2413` (`processMessage`, `addMessage`), `:2433-2480` (`waitGarbage`, `waitLose`), `Puyolib/MovePuyo.cpp:1026-1099, 1214-1222` | `src/game/seat.rs` `Inbox` | `peer_message_queue` |
| `three-turn-confirm-stall` | Each garbage drop (or `n`) of a Local Seat must be confirmed by every Remote Seat with `d`. A Local Seat ends its turn only while no Remote Seat is more than three drops behind; until then, every Seat's garbage animation stands still. | `Puyolib/Player.cpp:2415-2431` (`confirmGarbage`), `:1517-1523` (`garbagePhase`), `Puyolib/Field.cpp:1524-1531` | `src/game/seat.rs` `confirm_garbage` | `three_turn_confirm_stall` |
| `garbage-drop-cap` | At most 30 garbage puyos (5 rows) fall in one drop. A Local Seat drops the rest on later turns; a Remote Seat whose `g` says more drops 30. | `Puyolib/Field.cpp:1466, 1499` (`dropGarbage`) | `src/game/seat.rs` `MAX_DROP` | `garbage_drop_cap` |
| `all-clear-draw` | In Tsu, an all clear pays 30 garbage (30 times the target point) with the first link of the next chain, on top of any score carried over, and draws nothing from the piece stream: the coming pieces are those the seed deals anyway. The Fever Rule Sets do draw a fever chain type from the piece stream (`Puyolib/Player.cpp:1969`); that half joins this row with them. | `Puyolib/RuleSet/RuleSet.cpp:1132-1140` (`TsuOnlineRuleSet::onAllClearPop`), `Puyolib/Field.cpp:1258-1261` | `src/game/seat.rs` `Seat::all_clear_bonus` | `all_clear_draw` |
| `lowest-id-seed` | The Match seed is the proposal of the active Seat with the lowest peer id, but the scan starts from Seat 0 whether or not it is active, so an inactive Seat 0 with the lowest id still supplies the seed. | `Puyolib/Game.cpp:853-872` (`resetPlayers`) | `src/game/mod.rs` `agreed_seed` | `lowest_id_seed` |
| `spectate-snapshot-format` | A player sends a joining peer a `spectate\|` snapshot of its Seat with 15 fields: Phase, board, fever mode, fever board, fever count, seed, fever draws, turns, colours, margin timer, chain, fever chain amount, normal garbage queue, predicted chain, all clear. Legacy's reader expects 16, with a fever garbage queue before the predicted chain, so a Legacy peer reads the predicted chain as that queue and the all clear as the predicted chain. A board is one digit per cell from the bottom row up (0 empty, colour + 1, 6 nuisance), trailing empty cells trimmed, except that an empty board keeps all 90. The Rust Client reads the 15 fields in the order they are written. | `Puyolib/Game.cpp:1045-1072` (`sendUpdate`), `Puyolib/Player.cpp:2482-2504` (`getUpdate`), `Puyolib/Field.cpp:1615-1640` (`getFieldString`) | `src/game/snapshot.rs` `Match::snapshot` | `spectate_snapshot_format` |

## Not yet in the register

The spec names these Legacy Rules too. Each joins the register, with its test, in the ticket that builds it:

- `fever-chain-type-collapse`;
- character-dependent fever damage and drop shapes;
- the Fever attack in `f64`, and the x87 Mersenne Twister draw. Tsu's garbage columns already use the x87 draw (`src/game/rng.rs` `MersenneTwister::draw`); its row and test come with the Fever Rule Sets.

`own-piece-orientation` covers doublets only, because the Tsu Rule Set deals nothing else. The triplet, quadruplet and big conventions (`Puyolib/Field.cpp:760-796`) join it with the Fever Rule Sets, the first that deal those shapes.

## Not kept

Legacy behaviours peers could see that the Rust Client changes on purpose:

- When a peer leaves, Legacy keeps the count of its unconfirmed drops, so a Local Seat can stall on a peer that is gone. Here the count is cleared and nobody waits on that Seat (spec #33, Disconnects).
- A `p` colour outside 0-4 makes Legacy place a puyo of no real colour. Here that cell gets nothing, with a `Diagnostic`.
