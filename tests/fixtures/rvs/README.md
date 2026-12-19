# Legacy replay fixtures

16 Legacy Client `.rvs` v3 replays for the replay conformance tests that run in CI. They were picked from a local corpus of 10,855 community replays to cover each kind found there. The full corpus is never committed, because it contains player names. See [Collect a corpus of legacy replays](https://github.com/zanganken/puyovs-rs/issues/12).

## What was changed

Each file was anonymised with [`tools/anonymise_rvs.py`](../../../tools/anonymise_rvs.py). Nothing the game logic reads was altered:

- Player names are `P1`..`Pn` by slot (empty slots stay empty).
- The clock time in the header is `00:00:00`. The date is kept, because it is the only clue to the client version.
- All struct padding, `futureRules`, and the uninitialised padding bytes in the movement events are zeroed. The movement and message blobs are re-compressed, so the compressed sizes differ from the originals.

These are unchanged: format version, date, duration, seed, rules header, peer ids, wins, character, colours, every controller edge and every message, byte for byte.

## Files

"Viewer" is who recorded the file. `player` means one seat is the local human, with controller edges and its own `p` messages. `spectator` means every seat is `ONLINE`. "Slots / active" are `numPlayers` and the active players at start. "Duration" is in ticks. "Max g" is the largest recorded `g|n`.

| File | Rule set | Viewer | Slots / active | Date | Duration | Max g | Covers |
|---|---|---|---|---|---|---|---|
| `fever-2p-1.rvs` | FEVER_ONLINE | player | 2 / 2 | 2025/10/10 | 5059 | 30 | Fever Online |
| `fever-2p-2.rvs` | FEVER_ONLINE | player | 2 / 2 | 2025/10/10 | 5432 | 1 | Fever Online |
| `fever15-2p-1.rvs` | FEVER15_ONLINE | player | 2 / 2 | 2026/10/28 | 5038 | 30 | Fever15 Online |
| `fever15-2p-2.rvs` | FEVER15_ONLINE | player | 2 / 2 | 2026/10/28 | 5995 | 5 | Fever15 Online |
| `tsu-10p-room-1.rvs` | TSU_ONLINE | player | 10 / 5 | 2025/09/06 | 3660 | 30 | 10-slot room, inactive slots |
| `tsu-10p-room-2.rvs` | TSU_ONLINE | player | 10 / 6 | 2025/09/06 | 2589 | 30 | 10-slot room, inactive slots |
| `tsu-2p-2022.rvs` | TSU_ONLINE | player | 2 / 2 | 2022/06/29 | 3944 | 30 | oldest year in the corpus (older client build) |
| `tsu-2p-5-colours.rvs` | TSU_ONLINE | player | 2 / 2 | 2025/05/03 | 3417 | 30 | 5 colours |
| `tsu-2p-player-heavy-garbage-big-chain.rvs` | TSU_ONLINE | player | 2 / 2 | 2026/09/23 | 3912 | 30 | a full 30-piece drop and a ~70k-point turn |
| `tsu-2p-player-standard.rvs` | TSU_ONLINE | player | 2 / 2 | 2025/06/30 | 2350 | 0 | ordinary match, no full drop |
| `tsu-2p-quick-drop.rvs` | TSU_ONLINE | player | 2 / 2 | 2026/11/30 | 2434 | 30 | quick drop on |
| `tsu-2p-spectator-big-chain.rvs` | TSU_ONLINE | spectator | 2 / 2 | 2025/10/17 | 3638 | 30 | a 90k+ point turn |
| `tsu-2p-spectator-standard.rvs` | TSU_ONLINE | spectator | 2 / 2 | 2026/02/06 | 2545 | 24 | ordinary match, every seat `ONLINE` |
| `tsu-2p-target1-chain2.rvs` | TSU_ONLINE | spectator | 2 / 2 | 2025/03/23 | 1122 | 30 | custom room: target point 1, required chain 2 |
| `tsu-2p-target200-chain10.rvs` | TSU_ONLINE | spectator | 2 / 2 | 2025/03/09 | 6667 | 30 | custom room: target point 200, required chain 10 |
| `tsu-2p-unread-at-match-end.rvs` | TSU_ONLINE | player | 2 / 2 | 2025/10/25 | 1028 | 0 | regression: the peer's last `p` arrives with its `o`, after the Match is decided, and is never read |

Not covered, because the corpus has none: Endless Fever VS Online (the golden trace `crates/puyolib-oracle/traces/efvs-default.jsonl` covers it instead), offline replays, and format versions 1 and 2.

## Running the local corpus

The 16 fixtures above run in `cargo test`. The full local corpus (about 10,855 replays, never committed because it holds player names) runs by hand, before merging game-logic changes:

```
cargo xtask conformance                       # corpus/rvs, baseline corpus/conformance-baseline.txt
cargo xtask conformance path/to/dir           # any directory, searched recursively for .rvs
cargo xtask conformance path/to/file.rvs      # one file, with its full Divergence report
cargo xtask conformance --write-baseline      # record the passing files as the baseline
cargo xtask conformance --baseline FILE       # use another baseline file
```

It runs the files on up to 4 threads and prints the totals (passed, inconclusive, diverged, unsupported, unreadable), then each failure group, largest first, with three example files. Diverged files are grouped by the first diverging field (`kind`, `g.amount`, `p.color1`, a panic is `panic`); inconclusive ones by reason (`forgiveness`, `drop amount`, see below); unsupported ones by cause. To see the full Divergence report for one file, run the command on that file alone. Every report ends with the `Re-run:` command that does this; for a fixture it is the `cargo test` command for that fixture's test alone.

With a baseline present, the command lists every file that passed in the baseline and does not now, and exits non-zero. Files that already failed, files that have gone missing, and files that are now inconclusive are not regressions. 100% is not expected. `corpus/` is gitignored, and so is the baseline inside it.

Use `cargo build --release -p xtask` first for speed: the full corpus takes about 20 seconds in release.

## What the harness compares

For every Seat, the harness compares the recorded `p`, `g`, `n`, `l`, `fe`, `fc` and `fo` messages, in order, with the ones the game logic recomputes: first the kind of each message, then its Tick, then its values (`p`: the colours and score; `g`: the amount).

The Tick does not catch a message sent at the wrong time. Every Seat in a replay is a Remote Seat or a Replayed Seat, re-simulated from the messages it recorded, so the logic uses each message at the Tick it arrived and its observation carries that recorded arrival Tick. The `.tick` field (for example `g.tick`) can only differ when a message is missing or extra, which shifts the pairing of the messages after it. A Seat that would have sent a message earlier or later shows up only indirectly, through the state the message is checked against: a desync on the message itself (the `g` amount, `p` score), or a missing message when the Seat never reaches the Phase that uses it. The Tick at which a Seat consumed a message isn't compared: a Remote Seat waits at the head of its queue for the next message, so it consumes each one when it arrives, or later when the queue is blocked, and neither says when the peer's own client sent it. The golden traces (`crates/puyolib-oracle`) are where timing is checked, Tick by Tick, against Legacy itself.

## Latency tolerance and inconclusive results

A peer's `g` or `n` depends on when its garbage came due on its own client, and a recording doesn't hold that time. Legacy forgives a Seat's garbage when none was due as it placed, and a peer only sees a chain end about half a round trip after this client does. So when the harness checks a peer's `g` or `n`, it treats the peer's garbage as due one round trip later than it came due here:

- garbage that came due less than a round trip before the peer's `p` arrived was forgiven, so `n` is right;
- garbage that came due less than a round trip before the peer's `g` arrived is left out of the amount.

The round trip is measured from each drop played here to the peer's `d` for it. A player recording measures it from its own Seat's `g`/`n`. A spectator recording of two Seats measures each peer's `d` against the other Seat's drops, and a `d` that arrives before its drop counts as a negative round trip. Spectator recordings with more than two Seats measure nothing, and there the harness expects garbage to drop as soon as it is due here. This affects only what the harness expects of a peer's `g` or `n`. What drops is always what the peer's own `g` or `n` says, so the game state is the same with or without it.

The measured round trip is counted in whole Ticks and changes from one drop to the next, so a decision that sits right at the boundary could have gone either way on the peer's client. When the first divergence of a file is such a decision, the file is **inconclusive**, not diverged:

- `forgiveness`: one side has `n` where the other has `g`;
- `drop amount`: the `g` amounts differ.

Either one counts only if changing the round trip by at most the tolerance makes the recorded message the right one (`conformance::tolerance`):

- For a round trip measured from this client's own drops (player recordings), the tolerance is `ROUND_TRIP_TOLERANCE`, 1 Tick.
- For a round trip a spectator measured, it is the larger of 1 Tick and the spread (longest minus shortest) of that Seat's last 5 round trips (`SPREAD_WINDOW` in `src/game/seat.rs`). A spectator's round trip spans two peers' connections, and it often jumps by several Ticks, sometimes by tens, from one turn to the next.

The report ends with an `Inconclusive` line that gives the margin and the tolerance in Ticks. An inconclusive fixture still counts as passing in `cargo test`, and a corpus file that turns from passed to inconclusive is not a regression.

The cost is that a real desync inside that window isn't diagnosed: if this client's garbage logic were wrong by exactly the amount a change of the round trip within the tolerance explains, the file would show as inconclusive, not diverged. For player recordings that window is one Tick. For spectator recordings it is as wide as the jitter, so a noisy spectator recording can hide a forgiveness or drop-amount bug several Ticks, sometimes tens of Ticks, from the boundary. On the local corpus, widening the window for spectators moved 53 spectator files from diverged to inconclusive (22 of them at a margin of 2 Ticks, 8 at 9 Ticks or more, up to 23). A desync anywhere after the first divergence isn't diagnosed either, as for any file that fails.
