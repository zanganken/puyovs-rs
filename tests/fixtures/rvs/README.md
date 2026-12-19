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

Not covered, because the corpus has none: Endless Fever VS Online, offline replays, and format versions 1 and 2.

## Running the local corpus

The 16 fixtures above run in `cargo test`. The full local corpus (about 10,855 replays, never committed because it holds player names) runs by hand, before merging game-logic changes:

```
cargo xtask conformance                       # corpus/rvs, baseline corpus/conformance-baseline.txt
cargo xtask conformance path/to/dir           # any directory, searched recursively for .rvs
cargo xtask conformance --write-baseline      # record the passing files as the baseline
cargo xtask conformance --baseline FILE       # use another baseline file
```

It runs the files on up to 4 threads and prints the totals (passed, diverged, unsupported, unreadable), then each failure group, largest first, with three example files. Diverged files are grouped by the first diverging field (`kind`, `g.amount`, `p.color1`, a panic is `panic`); unsupported ones by cause. To see the full report for one file, copy it into a temporary directory and run it as a fixture (`conformance::run` and `render_report` produce it).

With a baseline present, the command lists every file that passed in the baseline and does not now, and exits non-zero. Files that already failed, and files that have gone missing, are not regressions. 100% is not expected. `corpus/` is gitignored, and so is the baseline inside it.

Use `cargo build --release -p xtask` first for speed: the full corpus takes about 20 seconds in release.
