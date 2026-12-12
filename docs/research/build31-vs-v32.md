# Build 31 versus the open-source v32

Research for ticket #18. Question: what differs between Build 31 (the closed-source build most players run) and the open-source v32 code, in ways that would break Wire Compatibility or Conformance?

Sources, all public:

- **Build 31**: the official `PuyoVS2_b31.zip` Windows package, read statically (`objdump -d -M intel`, `strings`). Never executed.
- **v32**: `puyonexus/puyovs` at `13b628cbd8b65126743c165ed37dbb26929f4f39` (`Client/common.h`: `PVSVERSION 32`). Paths below are relative to that repo.
- **Corpus**: the 10,855 `.rvs` v3 replays in `corpus/rvs/` (gitignored). Only aggregate numbers are quoted here.

Builds on the research notes for #2 (`legacy-network-protocol`) and #3 (`legacy-game-logic`). Addresses are virtual addresses in the `PuyoVS.exe` image (base `0x400000`); function boundaries are my own labels because the binary is stripped.

## Short answer

Build 31 is **much closer to v32 than the upstream maintainer's "a lot of changes" suggests, on the parts that matter for Wire Compatibility and Conformance**. I found three behavioural differences and one risk. Everything else I could check is identical.

| # | Difference | Breaks | Confidence |
|---|---|---|---|
| D1 | `PVSVERSION` is **31**, not 32: every channel prefix and the ranked messages carry 31 | Wire Compatibility (rooms invisible across versions) | High |
| D2 | The `update|` message has its **fields in a different order**: Build 31 is `update|<character>|<rematching>|<seed>|<wins>`, v32 is `update|<character>|<seed>|<rematching>|<wins>`, and Build 31 reads the seed only when the rematching flag is 1 | Wire Compatibility (seed agreement, rematch state), ADR 0005 | High |
| D3 | The server list is fetched from `http://www.puyovs.net/files/servers.txt`, not `https://puyovs.com/files/servers.txt`; the updater uses `http://puyovs.net/update` | Server discovery only, not the Match wire | High (strings) |
| D4 | Build 31 is a **32-bit x87 build** (GCC 4.8.2, MinGW-W64 i686). The attack formula `m_eq` runs in 80-bit extended precision, not as the `f32` sequence v32 assumes. Results differ from the `f32` pipeline for some inputs when `feverPower` is not exactly representable (for example 192 %) | Conformance, only in Fever mode with a custom `feverPower` | Medium that it differs, low that it is ever exercised (all 10,855 replays have `feverPower` 100) |

The game logic itself, as far as I could check it, did not change: RNG algorithms and seeding, the queue construction, the colour mapping, the drop-pattern table, the bonus and chain tables, the rule-set flags, the tick scheduler and the phase-duration constants, the message formats and message queue handling, the room-description strings and the `.rvs` container are identical to v32. The strongest evidence is the corpus: the piece colours in 21,809 recorded Tsu player streams (742 thousand turns) and all 50 recorded Fever streams are reproduced exactly by v32's RNG code (section 5).

One more fact that bears on #19: the package's file timestamps are all **2017-07 to 2017-08** (`PuyoVS.exe` 2017-08-12). The Build 31 binary is therefore likely about five years older than the 2022 open-source drop, which is why the v31 tag and v32 code are not the same program. This is zip metadata and could be set by anyone, so treat it as a hint.

## 1. What Build 31 is

- PE32, Intel i386, GUI. Built with GCC 4.8.2, `i686-posix-dwarf`, MinGW-W64 (`GCC:` strings). Links Qt 4 (`QtCore4.dll` and friends) and a static SDL2 and ENet.
- All floating point is x87 (`fild`, `fmul`, `fdivrp`, `fistp` with a `fldcw` rounding-mode switch). There is no SSE arithmetic in the logic I read.
- Its game code is the same program structure as v32's Puyolib (`Player`, `Field`, `RuleSet`, `Game`), so functions can be matched by string and constant anchors.

## 2. Differences

### D1. Version 31 in channel names and ranked messages

- Evidence: the four prefix formats `PVSL%1`, `PVSM%1`, `PVST%1`, `PVSF%1` (strings at `0x613510`, `0x613517`, `0x61351e`, `0x613525`) are built in one function (`0x41e3ae` to `0x41e591`). Each `QString::arg` call passes `0x1f` (31) as the value; `PVSL` and `PVSM` use field width 4 and fill `'0'`, `PVST` and `PVSF` use width 0. `getrankedcount|%1` (`0x4029a7`) and `new|` plus `%1|` (`0x43bf55`) also pass `0x1f`. The `0x20` seen next to these calls is the space fill character, not a value.
- v32: `Client/netclient.cpp:44-47`, `Client/mainwindow.cpp:728`, `Client/gamemanager.cpp:223, 692`, all `PVSVERSION` (32).
- So Build 31 rooms are `PVSL0031...`, `PVSM0031...`, `PVST31...`, `PVSF31...`.
- Touches: ADR 0002, ADR 0005 (which names `PVSVERSION = 32` as the Legacy value), closed #2 (section 2.3 of that note), open #19. The Rust Client must use 31 to see Build 31 players.

### D2. `update|` field order and conditional seed read

This is the most consequential finding, and it is the message ADR 0005 piggybacks on.

Build 31 writer (`0x43a5b0`, body `0x43a651` to `0x43a7a1`): builds a five-element `QStringList` and joins it with `|`. Append order is the literal `update`, the character (`Player+0x2458`), the rematching flag (`game status == 2`), the proposed seed (`Player+0x19c0`), and the wins (`Player+0x19c4`).

Build 31 parser (`peerChannelMessageReceived`, `0x4394b1` to `0x439766`):

1. `items[1]` is the character.
2. `items[2]` is compared with 1. If it is 1, the peer is marked rematching, the rematch icon is shown, and **only then** `items[3]` is stored as the seed (`Player+0x19c0`).
3. `items[4]` is stored as the wins (`Player+0x19c4`) in both branches.

The offsets `+0x19c0` and `+0x19c4` are the seed and wins fields: the `rematch|<seed>|<wins>|ids...` parser stores `items[1]` and `items[2]` there (`0x439fb3` to `0x439ff6`), and in v32 they are the adjacent members `m_proposedRandomSeed` and `m_wins` (`Puyolib/Player.h:259-260`).

v32: writer `Client/gamemanager.cpp:359-366` sends `update|<character>|<seed>|<rematching>|<wins>`; parser `:509-529` reads `items[2]` as the seed, `items[3]` as the rematching flag (`== 1`), `items[4]` as wins. The v31 source tag has the same order as v32.

Consequences:

- A v32-order `update|` sent to a Build 31 peer is misread: the seed is taken as the rematching flag (a mismatch unless the seed happens to be 1) and the real flag is ignored. Characters and wins still parse. A Build 31 `update|` read by v32-order code yields a "seed" of 0 or 1 and a rematching flag that is almost never set. If that peer has the lowest id, the shared piece seed (`m_randomSeedNextList`, section 2.1 of the game-logic note) would be wrong, which is consistent with the maintainer's report that mixed clients "will likely not synchronize".
- ADR 0005 stays workable, because Build 31 reads only `items[1]` to `items[4]` and a trailing `rs:<N>` field is ignored. But the Rust Client must write and read the Build 31 order, and it must treat the seed as meaningful only when the rematching flag is 1. If the Rust Client must also talk to v32 peers, it would need a per-peer choice, and a v32 peer cannot be told apart from a Build 31 peer by anything in the message.
- Touches: ADR 0005, closed #2 (section 3.1 documents the v32 order), closed #15 (wire fixtures must use the Build 31 order), open #19.

Not checked: how Build 31 initialises a peer's seed when no `update|` or `rematch|` supplied it. The corpus header seeds are spread over the full range (65 to 999,988, all at most 1,000,000), so seeds do reach the game in practice.

### D3. Server list and updater URLs

Build 31 fetches `http://www.puyovs.net/files/servers.txt` (string at `0x6109f8`) and updates from `http://puyovs.net/update` (`0x616b35`), with local state in `update.ldb`/`update.udb`. v32 fetches `https://puyovs.com/files/servers.txt` (`Client/mainwindow.cpp:988`) and updates from `https://upd.puyovs.com` (`Client/updatedialog.cpp:138`). The default server `ds-net.jp` and port 2424 (`0x466149`, `enet_host_connect(..., 10 channels)` at `0x466179`) are the same. This matters for issue #17 (server details), not for the Match wire.

### D4. x87 evaluation of the attack formula (risk)

`Player::destroyPuyos` in Build 31 (`0x480f20` to `0x4810c1`) matches v32's `Player.cpp:1236-1276` step for step: `q = currentScore / targetPoint` (integer), `currentScore -= targetPoint * q`, multiply by the fever power (or 1.0), by 3.0, divide by `(max(2, divider) + 1)` when more than one player else 3.0, truncate with round-toward-zero (`fldcw` with rounding bits `0xc`), add 1 when `m_bonusEq`. The difference is *how* it is evaluated: `fild q`, `fmulp`, `fmul 3.0`, `fdivrp`, `fistp`, with no intermediate store to memory, so the whole chain stays in x87 registers. If the FPU precision control is extended (the MinGW default after `fninit`), every step rounds to 64 mantissa bits instead of 24. v32 evaluates each step as an `f32`.

I emulated both pipelines over `q` 1 to 200 and `div` 2 to 10:

| `feverPower` (percent) | combinations where the results differ |
|---|---|
| 100 (power 1.0), 110, 125, 150, 200, 250, 300 | 0 of 1,800 |
| 192 | 43 of 1,800, for example `q=25, div=2`: `f32` gives 48, extended gives 47 |

It only bites when `feverPower` is not exactly representable and the exact product is a whole number. `feverPower` is only applied in Fever mode. In the corpus every replay has `feverPower` 100 (the field is stored as an integer percent and applied as `pct / 100.0f`, here exactly 1.0), and only 25 of 10,855 are Fever-family rule sets, so there is no observed exposure. Whether Build 31 really runs with extended precision depends on the FPU control word at run time (Qt, OpenGL or audio code can change it), which I cannot determine statically.

A related, smaller effect: the Fever colour mapping `int(real1 * colors)` goes through `genrand_real1` (`0x4b9d80`, `fild` then `fmul` by `1/4294967295.0` at `0x629d30`) and the caller multiplies by `colors` still in extended precision (`0x4c3180`). I computed that with extended precision, 8 specific raw 32-bit outputs (for example `1431655765` with 3 colours) map to one colour lower than the `f64` pipeline gives. That is a probability of about `2^-32` per draw, so negligible, but it is the same root cause.

Touches: the `m_eq` `f32` recommendation in the game-logic note (section 2.7 and quirk 18), ADR 0003, closed #9, #15. Recommendation: keep the `f32` formula as the default, and add a conformance test pair (`feverPower` 192) so a future Fever-mode corpus can decide between the two.

## 3. Checked and identical

Disassembly or string evidence against v32 (`Puyolib/` unless noted):

| Item | v32 | Build 31 evidence | Result |
|---|---|---|---|
| Tick scheduler | `Client/gamewidgetgl.cpp:291-331` | `0x423360`: `timeGetTime`, 64-bit `nextFrame += 0x10`, catch-up loop `while now > nextFrame { playGame; += 0x10 }`; init `timeGetTime() + 0x10` (`0x423887`) | identical, 16 ms |
| Phase constants, normal | `Player.cpp:289-292, 2144-2148` | `0x4857e4` to `0x485802`: garbage speed `4.8f`, chain pop speed 25, garbage end 100, bounce end 50, bounce speed 2; gravity `0.5f`; fever seconds 900 (`0x4fc` = `0x384`) | identical |
| Phase constants, fever | `Player.cpp:1997-2001` | `0x481b52` and `0x489787`: pop speed 11 (`0xb`), garbage speed `8.0f`, end 80 (`0x50`), bounce end 40 (`0x28`) | identical |
| `GETREADY` length | `Player.cpp:868` (120) | `0x480d89`: `cmp ..., 0x77` | identical |
| Piece RNG selection | `Player.cpp:525-529`, `RNG/PuyoRng.cpp` | `0x4809c0` picks `"legacy"` or `"classic"` from `Game+0x245`; that flag is set to 1 at exactly six sites (`0x496ff3`, `0x4972d3`, `0x4975d3`, `0x497ac3`, `0x497e03`, `0x498103`), the three offline and three online Fever-family rule sets; Tsu online sets nothing | identical (Tsu online uses classic, Fever uses MT) |
| Classic pool | `RNG/ClassicRng.cpp`, `ClassicPool.cpp` | step `0x4c3460` (`rol 5`, `+temp`, `+1`); pool build `0x4c3260`: colour set Red, Yellow, Green, Blue, Purple, `0xff7fe8` x5, fill `i % 3`, `i & 3`, `i % 5`, `v = 0x23640000`, `0xff7ff4`, `& 0xffff00ff`, `\| 0xffff`, 4 and 8 entry clobbers | identical |
| Mersenne Twister | `RNG/MersenneTwister.cpp` | `0x6c078965`, `0x9d2c5680`, `0xefc60000` present; `genrand_real1` multiplies by `1/4294967295.0` | identical algorithm (x87 note in D4) |
| Colour mapping | `RNG/LegacyPuyoRng.cpp:14-27` | `0x4c3180`: `int(real1 * n)`, table lookup for 1 to 4, anything else Red | identical, including the `default -> Red` bug behind the fever chain-type collapse |
| Queue construction | `Player.cpp:372-410, 1722-1771` | `0x4855d0` (3, 3, `checkAllClearStart`, `colors`), `0x485210` (two draws, TGMR on each, push, quadruplet redraw loop while equal and pattern value 2), `0x4817a0` (single reroll against the first 4 entries when the list has 4 or more), `0x4854e0` | identical |
| `initValues` | `Player.cpp:253-356` | `0x4856c0`: seed, seed+1 for the fever streams, fever chain amount 5, `m_useDropPattern = 1`, `m_divider = 2` | identical |
| Drop-pattern table (24 x 16) | `DropPattern.cpp:12-37` | `int32[384]` at `0x60a5a0`, read by `0x4b6290` (`(char << 4) + (turn & 15)`) | byte-identical |
| Fever chain strings | `DropPattern.cpp:90-610` | all 439 distinct digit strings present in the image; none extra | identical set (order not checked) |
| Nuisance cycle generator | `DropPattern.cpp:45-85` | `0x4b62c0` (`i / divider`, `(divider*100 - i) % divider`, odd-width handling) and `0x4b6360` | identical structure |
| Nuisance bag draw | `Player.cpp:1396-1423` | `0x4843a0`: refill when empty, `int(real1 * size)`, swap with last, pop | identical |
| Bonus and chain tables | `RuleSet/RuleSet.cpp:12-72` | Tsu link, colour and chain tables at `0x209560`, `0x209538`, `0x2094e0`; Fever link and colour at `0x2094a0`, `0x209480`; both 24 x 24 character chain tables at `0x208b80` and `0x208280` | byte-identical (all 1,152 chain-table values) |
| Margin schedule | `RuleSet.cpp:74-96` | `0x499020`: divide by 960 (16 x 60), clamp 13, `*3/4` on even steps, `pow(2, k)`, step above 13 uses 128.0 (= `2^7`, the same as step 13), floor at 1 | identical |
| Rule-set flags (all 11 rule sets) | `RuleSet.cpp:97-115, 215-1938` | constructors at `0x4990e0` to `0x4994dc`: `delayedFall`, `doubleSpawn`, `addDropBonus`, `voicePatternFever`, `allClearStart`, `feverDeath`, `bonusEq`, `nFeverChains` (4 or 12), fast drop 48, fever power 1.0, puyo to clear 4 | identical, including `nFeverChains = 12` for Fever(15th) and EndlessFeverVS online |
| `m_eq` structure | `Player.cpp:1236-1276` | see D4 | identical apart from precision |
| Tsu all clear `30 * targetPoint` | `RuleSet.cpp:1132-1140` | `imul ..., 0x1e` at `0x482e6d` | identical |
| `p`, `m`, `q`, `g`, `s`, `c` formats | `Field.cpp:707-717`, `MovePuyo.cpp:442, 1124`, `Player.cpp:1010, 1090` | format strings with 16, 17, 4, 1, 1, 1 integers; the `p` argument order was decoded at `0x4aaa9c` to `0x4aab1f` (scoreVal, dropBonus, marginTimer, divider, bonusEq last) | identical |
| `p` receive | `Field.cpp:727-753` | margin adoption `own + 0x4b0 (1200) >= received` at `0x4aad93`; divider is `max(2, activePlayers)` (`0x4aaa0e`) | identical |
| `spectate|` parser format | `Player.cpp:2504` | string `0x622a50` is the same format (14 integers, 2 strings) | identical (writer not checked) |
| Message queue and unknown messages | `Player.cpp:2368-2413` | `addMessage` `0x484c40`: records into the replay when recording (68-byte event, text copied only when `length < 64` via `cmp 0x3f`), `d` decrements the confirm counter, `o` sets the lose-confirm flag, **every other string is pushed on the FIFO**; `processMessage` `0x482340` (drop `m` when over 10 players, consume `fo`, `exit` in replays) | identical; ADR 0005's premise (unknown messages queue FIFO and block) holds for Build 31 |
| `waitGarbage`, `waitLose`, `confirmGarbage` | `Player.cpp:2416-2480` | `0x482600`, `0x4828c0`, `0x482580` (peer `> 3` sets the global stall flag) | identical |
| `rematch|` parser | `Client/gamemanager.cpp:446-475` | `0x439c85` to `0x43a094`: seed `items[1]`, wins `items[2]`, ids from index 3 | identical |
| Unknown peer message | `Client/gamemanager.cpp:529-535` | `0x439651`: only on subchannel 3 passed to `addMessage` | identical |
| Room description strings | `Client/common.cpp:61-125`, `Puyolib/Game.cpp:1002-1030` | `rules:%s\|marginTime:%i\|...\|colors:%i\|Nplayers:%i` string, rule names `Tsu`, `Fever`, `Fever(15th)`, `EndlessFeverVS`, `type:friendly\|`, `\|current:`, `\|custom:`, `\|channelname:`, `\|currentscore:` | identical |
| Garbage cap and animations | `Field.cpp:1465` | `0x4a8b9a`: `min(dropN, 30)`, `damage1`, `damage2` | identical |
| Server request strings | `Client/mainwindow.cpp` | `ok:0/1/2`, `passfail`, `namefail`, `tempBanned`, `countfail`, `match`, `empty`, `end`, `result`, `find\|0/1`, `quit`, `accept` | identical set |
| Transport | `PVS_ENet/PVS_Client.cpp:58-75` | port `0x978` (2424), 10 channels | identical |
| `.rvs` writer | `Game.cpp:18-23, 1074-1257` | key string `pvs2424`, name fragments `TSU_`, `FEVER_`, `FEVER15_`, `ENDLESSFEVER_`, `(%H%M%S)`, `_vs_`, `.rvs`, date formats; the `exit` pseudo-message is written on a mid-game unbind (`0x484ef6` to `0x484f6b`, immediate `0x74697865`) | identical; and see the corpus (section 5): all 10,855 files read with the v32 layout |

## 4. The corpus as a conformance check

All numbers are aggregates over `corpus/rvs/`. The corpus cannot identify the recording build, so what follows is "what recorded games look like", with 62 files dated 2022-01, five months before the 2022-06-25 open-source release, that can only come from a closed build.

- **Container**: all 10,855 files are version 3, magic `RPVS`, header padding zero, no trailing bytes, `futureRules` zero, and parse with the v32 layout. 10,830 are `TSU_ONLINE`, 6 `FEVER_ONLINE`, 19 `FEVER15_ONLINE`. All have `feverPower` 100.
- **Message kinds** (5.25 million messages): `m` 3.47 M, `p` 0.74 M, `d` 0.49 M, `n` 0.47 M, `fo` 41 k, `g` 21 k, `l` 6 k, `o` 5 k, `q` 2.7 k, `fc` 136, `fe` 10, `c` 5, `s` 2. No kind outside v32's set, no empty (over-length) entries, no `exit`. Token counts are fixed: `p` 17, `m` 18, `q` 5, `g` 2.
- **Value ranges** match v32 behaviour: `g` amount at most 30; `dropBonus` at most 273 (the cap of 300 is applied on use); the divider is always within 2 to the number of active players; `bonusEq` is always 0 in Tsu; every own `p` has `marginTimer - matchTimer = 1` (259,880 of 260,025, the rest 0), so one tick advances both counters by 1.
- **Timing anchor**: in 5,565 Tsu files the first recorded controller edge is at tick 121 exactly, consistent with a 120-tick `GETREADY` plus one tick (`Player.cpp:868`). This is weak evidence, since it only shows the earliest possible edge.

## 5. RNG oracle over the corpus

I reimplemented only the piece-colour generators from v32's source (the classic pool, and for Fever the Mersenne Twister with the colour mapping, TGMR and the quadruplet redraw) in a throwaway script, seeded from the header seed. For each player stream I compared the colours in successive `p` messages (`color1`, `color2`) with the generated pair sequence.

| Set | Streams | Result |
|---|---|---|
| Tsu online (classic pool; colours 3 for the first two pairs, then the player's colour count) | 21,809 streams, 742,225 turns | **all match exactly**; 12 of them start 1 to 3 pairs late because the recording missed the first `p` messages |
| Fever and Fever(15th) online (MT, TGMR, queue rules) | 50 streams | 32 match as is; 14 match once the initial queue is built with a stale turn counter (`initNextList` runs before `m_turns` is reset, `Player.cpp:352-355`, so a rematch game starts with the previous game's count in the quadruplet check); 4 match once one extra draw is inserted at a single turn (`Player.cpp:1969`, the all-clear fever-chain draw from the piece stream). All 50 are explained by v32's own behaviour |

That is direct confirmation of Build 31's classic pool, seed handling (header seed, same for every player), 3-3-n initial queue, and, for Fever, MT mapping, TGMR and queue construction. The two Fever explanations are consistent with v32 quirks but I did not independently confirm that an all clear happened at those turns.

## 6. What I could not check

- **Phase handler order and per-tick transitions** (`Player::play`, `Player.cpp:583-812`): the constants are identical, but I did not diff the handler order, so a 0-or-1-tick difference in some transition is not excluded. The 121-tick figure above is the only dynamic timing evidence. A real check needs the Puyolib re-simulation over the corpus (out of scope).
- **Chain search, hidden rows, link/pop rules** (`Field::searchChain`, rows 13 and 14, the row-12 rules), **attack and defence resolution** (`startGarbage`, `endGarbage`, accumulators, `forgive`), **garbage cell placement** (only the generator and bag draw were matched, not the cumulative cycle counter), **lose checks**, **fever counter lag (45 ticks)**, **fever chain amount rules**, **`getFeverChain`**: not diffed.
- **Fever chain string order** (only set equality) and the Fever chain indexing.
- **`Game::sendUpdate` (the `spectate|` writer) field list**: only the parser format was confirmed equal, so whether Build 31 shares v32's writer/parser field mismatch is unknown.
- **`m`/`q` parse field order** (writers' format counts match; the receive side only changes the cosmetic mirror).
- **Server behaviour**: nothing about the closed server (login, matchmaking, rating) is visible from the client.
- **x87 control word at run time** (D4) and **x87 versus v32's actual SSE or x87 build**: v32's official binaries may themselves be x86-64 SSE, in which case the community already tolerates the difference.
- **Who recorded the corpus**: no replay field names the build. The 62 files dated 2022-01 are the only ones that must be from a closed build.
- A few `p` messages (about 0.7 %) carry coordinates below -10; I did not look into why.

## 7. Consequences for closed decisions

- **ADR 0005 (capability advertising)**: the FIFO-blocking premise holds for Build 31, and the trailing `rs:<N>` field survives, but `update|` must be emitted in the Build 31 field order and read with the seed gated on the rematching flag (D2). The ADR's mention of `PVSVERSION = 32` needs to become 31 for Build 31 (D1).
- **ADR 0002 and #2**: the "version baked into channel names" mechanism is confirmed, with value 31. The `update|` field order in the #2 note is v32's, not Build 31's.
- **ADR 0004 (16 ms tick)**: confirmed for Build 31 (`0x423360`).
- **ADR 0003, #3, #9, #15 (clean logic, quirks as named rules, conformance)**: the quirk list in #3 holds for Build 31 for everything checked, and the corpus corroborates the RNG quirks (classic pool for Tsu, TGMR, stale `m_turns` in the opening queue, the all-clear draw from the piece stream). The one change is the `f32` formula note (D4): fix it as a conformance test with `feverPower` 192 rather than assuming the `f32` result.
- **#19 (which Legacy build to target)**: v32's code is a faithful reference for the logic, but the wire needs the Build 31 variants D1 and D2, and any further difference in the unchecked areas (section 6) would only show up in a re-simulation.
