# Legacy game logic: what must match exactly, and the replay format

Research for ticket #3. Primary source: `puyonexus/puyovs` at commit `13b628cbd8b65126743c165ed37dbb26929f4f39` (main, 2026-05-17), GPL-3.0. Paths are relative to that repo, usually `Puyolib/`. Nothing was built or run. Two throwaway Python snippets (my own, not from the repo) were used only to check arithmetic: the nuisance cycle table and the Mersenne Twister double-to-index mapping.

Builds on `docs/research/legacy-network-protocol.md` (branch `research/legacy-network-protocol`, ticket #2). One claim there is wrong and is corrected in section 1.

## Short answer

- The legacy game is **fully frame-locked and integer-driven**. One `Game::playGame()` call is one tick; every timer is a tick counter; the wall clock only decides how many ticks run (`Client/gamewidgetgl.cpp:291-331`). The tick period is the integer `1000 / 60 = 16 ms`, so the real rate is **62.5 Hz**, not 60.
- Online sync works because every client re-simulates every player from a small set of authoritative messages (`p`, `g`/`n`, `l`, `fe`/`fc`, `fo`, `d`/`o`). Anything the messages do not carry must be recomputed identically by every client. That set is the "surface that must match" (section 2). It is much smaller than "all of Puyolib" but larger than just the RNG.
- **Correction to ticket #2**: the online **Tsu** rule set does *not* use the Mersenne Twister piece RNG. It uses `ClassicPuyoRng` (the Puyo Puyo Tsu pool randomizer) and an MT-based nuisance bag. Only the three Fever online rule sets use MT piece RNG and the fixed nuisance cycle.
- Floating point is rare and mostly harmless. The real hazards are two: the `m_eq` (attack) formula, which is an `f32` expression, and the MT-to-colour mapping, which is an `f64` expression. Both can be copied verbatim in Rust (IEEE-754, no fused ops). Phase durations that look physics-driven reduce to exact integer frame counts (section 2.6).
- Replays (`.rvs` v3) are a zlib+XOR container of (a) per-player controller edge events and (b) per-player network messages, timestamped in ticks. **Playback uses the same simulation as online play**: placement, garbage, lose and fever decisions come from the recorded messages, and everything else is re-simulated. The extra cost beyond online parity is small (container I/O plus a replay-mode driver). The real extra risk is that replays need *tighter* timing parity for the recorded human's own board, and there is no test corpus in the repo (section 6).

## 1. Corrections to ticket #2

| Claim in ticket #2 | Reality |
|---|---|
| "All online rule sets set `m_legacyRng = true`" | `TsuOnlineRuleSet` has no `onSetGame` override (`RuleSet/RuleSet.cpp:1052-1207`), so `Game::m_legacyRng` keeps its default `false` (`Game.h:131`). Only `FeverOnline` (`:1330-1334`), `Fever15Online` (`:1592-1596`) and `EndlessFeverVsOnline` (`:1819-1823`) set it to `true` (as do the offline Fever variants). Tsu online therefore uses `ClassicPuyoRng` (`Player.cpp:525-529`, `RNG/PuyoRng.cpp`) and the MT *bag* nuisance placement (`Field.cpp:1473-1475`). |
| "MT `init_genrand(seed)`, colour = `int(random*colors)`" for all | True for Fever rules only; see section 2.1 for both generators. |

Also worth knowing: on replay load, `m_legacyRng`/`m_legacyNuisanceDrop` are set from the file version (`< 3` means legacy MT and fixed cycle for every rule set, `Game.cpp:1283-1289`), but `setRules()` runs afterwards and the Fever rule sets' `onSetGame` re-enable them. Net effect for v3: Tsu replays use the classic pool, Fever replays use MT. For v1/v2 Tsu replays, MT is used.

## 2. The surface that must match

Legend: **S** = state not carried by any message, so every client must recompute it identically or simulated boards drift (sync-critical). **D** = only affects what a peer displays for you (for example your Next window as seen on their screen), but is still visible to other players. **C** = cosmetic, safe to redesign.

### 2.1 RNG algorithms, seeding, call order

Online play has these generators per player (`Player.h`, `Player.cpp:257-275`, `:372-383`):

| Stream | Algorithm | Seed | Used for |
|---|---|---|---|
| `m_rngNextList` | Tsu online: `ClassicPuyoRng`. Fever online: `LegacyPuyoRng` (MT) | `Game::m_randomSeedNextList`, **same for every player** | piece colours, *and* the all-clear fever-chain type draw (below) |
| `m_rngFeverChain` | `LegacyPuyoRng` (Fever) or classic (Tsu, unused) | `m_randomSeedNextList + onlineId` | fever chain type |
| `m_rngFeverColor` | same kind | `m_randomSeedNextList + onlineId + 1` | fever colour rotation offset |
| `m_rngNuisanceDrop` | raw `MersenneTwister::init_genrand` | `m_randomSeedNextList + onlineId` | Tsu online garbage columns only |
| `ppvs::gRng` / `getRandom()` | MT, seeded from `timeGetTime()` | wall clock | proposed seed, cosmetic effects, `m_feverColor` background. **Never synced; not game logic** (`global.cpp:62-66, 158`) |

`onlineId` is the server-assigned peer id (`Player.h:249`, `Player.cpp:2303-2311`). `m_randomSeedNextList` is the `m_proposedRandomSeed` of the lowest-id **active** player (`Game.cpp:853-886`). Quirk: the "lowest" scan starts from `m_players[0]` even when that player is inactive (`Game.cpp:859-872`), and replays skip the assignment (`:870`). The proposer picks `getRandom(1000000)`, an int in `[0, 1000000]` (`Menu.cpp:116`).

**Mersenne Twister (Fever)**: standard MT19937 (`RNG/MersenneTwister.cpp`). `init_genrand(s)` uses the 2002 initialiser with `s & 0xffffffff` (`:87-102`). Output is `genrand_int32()` standard tempering (`:151-185`). Colour mapping: `LegacyPuyoRng::next(colors)` computes `int(genrand_real1() * colors)` where `genrand_real1() = int32 * (1.0/4294967295.0)` (an `f64`, range `[0,1]` *inclusive*, `:203-206`) and switches `0..4 -> Red, Green, Blue, Yellow, Purple`, `default -> Red` (`RNG/LegacyPuyoRng.cpp:14-27`). I checked the `f64` pipeline against exact integer `floor(x*colors / (2^32-1))` on 6 million random draws and at the exact-integer boundaries for 3 and 5 colours: no disagreement except `x = 2^32-1`, which maps to index `colors`. The edge value has probability about 2^-32 per draw; replicating the expression verbatim in `f64` is the zero-risk route.

**Classic pool (Tsu)** (`RNG/ClassicRng.cpp`, `ClassicPool.cpp`, `ClassicPuyoRng.cpp`): a 32-bit LCG-like generator `v += d0; v += sp; v = rotl(v,5); v += old; v += 1` with fixed `sp` constants. It builds three 256-entry pools (3, 4, 5 colours) by shuffling and "clobbering" the first 2 (4-colour) or 4 (5-colour) pairs with the 3-colour pool. `next(colors)` reads `pool[colors-3][index++ & 0xFF]`, with **one shared index** for all colour counts. This is the Puyo Puyo Tsu randomizer; port it exactly from `ClassicPool.cpp:7-57`. The `index` constructor argument is accepted but not used to skip ahead (`ClassicPuyoRng.cpp:5-8`).

**Call order for the piece stream** (all in `Player.cpp`):

1. `reset()` -> `initValues()` (RNG objects for fever/nuisance created, `onInit` hook runs) -> `initNextList()` (`:372-383`, reseeds `m_rngNextList` from the game seed each time it is called; it is called again after colour picking, `:1083, :1126`).
2. `initNextList`: `addNewColorPair(3)`, `addNewColorPair(3)`, then `checkAllClearStart()` (only when the rule set has `m_allClearStart == false`, which means the Fever rule sets: if all 4 colours in the list are the same, pop the last 2 and add a new 3-colour pair, recursively, `:385-410`), then `addNewColorPair(m_colors)`.
3. `addNewColorPair(n)` (`:1722-1746`): draw `color1`, draw `color2`; **if legacy MT** apply `TGMR` to each, in order `color1` then `color2`; push both. `TGMR` rerolls once (no loop) if the colour equals any of the first 4 entries of the list as it stands *before* the push (`:1758-1771`); so both colours are checked against the same 4. Then, if the character's drop pattern says the piece at `m_turns + 3` is a `QUADRUPLET`, redraw `color2` in a loop while it equals `color1` (no TGMR on those redraws).
4. Each turn, `prepare()` (`:1164-1195`) reads the front pair, calls `addNewColorPair(m_colors)`, then `popColor()` (drops the front pair when the list is longer than 6). One pair is consumed and one generated per turn.
5. **Out-of-band draw**: when a Fever-rule player gets an all clear outside fever mode, `checkFever()` drops a 4-chain using `getRandom(nFeverChains, m_rngNextList)`, **which pulls from the piece stream**, then `getRandom(colors, m_rngFeverColor)` (`Player.cpp:1969`). Fever-mode chains use the dedicated streams (`:2249`).

**Fever chain-type bug (visible)**: `getRandom(n, rng)` returns `rng->next(n)`, a `Piece` enum. With `LegacyPuyoRng`, any raw value 5 or more falls into `default: return Red`. With `m_nFeverChains = 12` (Fever15 online and EndlessFeverVS online, `RuleSet.cpp:1453, 1704`) the chain type is therefore 0 with probability 8/12, types 1-4 with 1/12 each, and **types 5-11 never occur**. With `m_nFeverChains = 4` (Fever online) the mapping is correct. This is a clear "named rule" candidate (section 4).

**Spectator fast-forward** (`Player.cpp:2482-2560`, `Game.cpp:1045-1072`) recreates RNG state by calling `getRandom(0, ...)` `turns * 2` times for the piece stream, ignoring TGMR rerolls, quad redraws and the all-clear draw. Late-joiner state is therefore only approximately right. Only matters if the Rust Client emits or consumes `spectate|...`.

### 2.2 Next-piece queue and piece shapes

- Queue: 3 pairs visible (6 entries). Colours generated as above. **S for the all-clear draw, D for displayed Next windows**: the colours actually placed on the field come from the `p` message, not from the receiver's own RNG (`Field.cpp:730-744` overwrites `color1/color2/colorBig`). A diverging piece RNG would not change the placed field, but would show the wrong Next window for that player on every legacy screen and would shift the all-clear chain type.
- **Shapes**: in Fever rule sets `m_useDropPattern` stays `true`; piece shape (`DOUBLET`, `TRIPLET`, `TRIPLET_R`, `QUADRUPLET`, `BIG`) for turn `t` is `dropPattern[character][t % 16]` (`DropPattern.cpp:14-37, 39-43`, 24 characters x 16 entries). Tsu online sets `m_useDropPattern = false` (`RuleSet.cpp:1129`) so every piece is a doublet. The shape sequence depends on the **character each player selected**, which is visible to all; and for `QUADRUPLET` it changes the number of RNG draws (item 3 above).
- Triplet/quadruplet/big placement from `p` uses the receiver's own local `m_movePuyo` shape and `transpose`/`rotation` to decide which of the four coordinates gets which colour (`Field.cpp:746-798`). The message carries coordinates and rotation-independent colours only, so shape and orientation conventions must match. (`p` carries no `transpose`; for a triplet the receiver derives it from its own `m_movePuyo`, which for ONLINE players is only updated by `m` messages, `MovePuyo.cpp:1027-1059`.) This is a latent legacy fragility; treat triplet/quad/big orientation as part of the surface.

### 2.3 Phase / state machine

`Phase` enum (`RuleSet/RuleSet.h:12-48`), transitions per rule set in `RuleSet::endPhase` overrides (`RuleSet.cpp:1064-1124` Tsu online, `:1222-1328` Fever online, `:1460-1590` Fever15, `:1711-1817` EndlessFeverVS). Common online skeleton:

`GETREADY -> (ONLINE: WAITGARBAGE | HUMAN: DROPGARBAGE) -> FALLGARBAGE -> (HUMAN: WAITCONFIRMGARBAGE) -> CHECKLOSER -> [Fever: CHECKFEVER ->] PREPARE -> MOVE -> CREATEPUYO -> DROPPUYO -> FALLPUYO -> SEARCHCHAIN -> (chain: DESTROYPUYO -> GARBAGE -> DROPPUYO ...) | CHECKALLCLEAR -> (ONLINE: WAITGARBAGE | HUMAN: DROPGARBAGE) ...`

Fever adds `CHECKFEVER/PREPAREFEVER/DROPFEVER` and, when in fever mode after CHECKALLCLEAR, `CHECKENDFEVER` (HUMAN) or `CHECKENDFEVERONLINE` (waits for `fe`/`fc`) then `DROPFEVER` or `ENDFEVER`. Loss goes `CHECKLOSER -> setLose -> LOSEDROP` (HUMAN sends `l`) or `-> WAITLOSE` (ONLINE waits for `l`).

Important: `Player::play()` evaluates handlers **in a fixed code order** (`Player.cpp:583-812`), so several consecutive phases can complete in a single tick (for example `CREATEPUYO -> DROPPUYO -> FALLPUYO -> SEARCHCHAIN` and, when nothing falls, straight on), while others cannot (`GARBAGE -> DROPPUYO` waits a tick because `DROPPUYO` is evaluated earlier in the function). The handler order is part of the frame budget (section 2.6).

### 2.4 Rule-set variants (online only)

| | Tsu (`TSU_ONLINE`) | Fever | Fever (15th) | EndlessFeverVS |
|---|---|---|---|---|
| source | `RuleSet.cpp:1052-1207` | `:1209-1446` | `:1448-1697` | `:1699-1930` |
| piece RNG / nuisance | classic pool / MT bag | MT + TGMR / fixed cycle | same as Fever | same as Fever |
| `m_delayedFall` | false (all fall at once) | true | true | true |
| `m_doubleSpawn` (lose check at x=2 and x=3) | false (x=2 only) | true | true | true |
| `m_allClearStart` | true (no reroll) | false | false | false |
| `m_feverDeath` | n/a | false | true (base default) | true |
| `m_bonusEq` (+1 garbage when offsetting) | false | true | false | false |
| `m_addDropBonus` | true (cap 300) | false | false | false |
| `m_nFeverChains` | n/a | 4 | 12 (bug: only 0-4 reachable) | 12 (same bug) |
| link bonus table | Tsu `{0,0,0,0,2,3,4,5,6,7,10}` | Fever `{0,0,0,0,1,2,3,4,5,6,8}` | Fever | Fever |
| colour bonus | `{0,3,6,12,24}` | `{0,2,4,8,16}` | Fever | Fever |
| chain bonus | Tsu table, `+32/chain` past 16, cap 999 | `chainBonus{Normal,Fever}[character][n]*699/999`, **chain 1 = 0** | same tables, no scaling | same as Fever15 |
| onOffset | clears `forgive` | `forgive=true`, +fever count, +1s to last attacker | `forgive=true`, +fever count | same |
| onAttack | none | none | +60 ticks to attacker's gauge (if not in fever, under 30s) | same |
| specials | uses `puyoToClear` from room | forces `puyoToClear=4` (`:1340`) | forces 4 (`:1602`) | forces 4 (`:1829`), starts with `gq=270`, gauge pre-filled to 7, endless fever timer |
| `targetPoint` default | 70 | 120 | 120 | 120 |

Notes:

- Tables: Tsu bonuses `RuleSet.cpp:12-14`; Fever bonuses `:16-17`; the two 24x24 character chain-bonus tables `:20-72`. Character index is the `PuyoCharacter` enum (`global.h:42-67`). **The chosen character changes damage**, so it is part of the wire-visible surface.
- Bonus lookup edge cases: `getLinkBonus`/`getColorBonus` clamp to the last table entry; chain index past the table returns 999 (fever tables) or `+32*(n-15)` capped at 999 (Tsu, `:1189-1198`). In Fever online, chain index 0 returns 0 before the table, then the "set bonus to 1 if zero" rule fires (`Field.cpp:1233-1235`).
- Room parameters override rule-set defaults: `marginTime`, `targetPoint`, `requiredChain`, `initialFeverCount` (0-7), `feverPower` (percent, stored as `f32`), `puyoToClear` (ignored by Fever rules), `quickDrop`, `colors` (3-5, or 0 meaning "pick colours" via the `s|n`/`c|n` messages) (`Game.cpp:342-409`). They travel in the channel description string (`Game.cpp:1013-1030`, parsed by `Client/common.cpp:61-106`), not in the game messages. The Rust Client must read and write that string and honour the overrides.

### 2.5 Chain detection, scoring, garbage maths

Board: 6 columns x 15 rows (`gridX = 6`, `gridY = 12 + 3`, `Player.cpp:89-90`). Rows 0-11 visible, row 12 is the "13th row" (`gridY - 3`), rows 13-14 hidden. Spawn at x = 2, y = 11 (`MovePuyo.cpp:207-208`).

`Field::searchChain` (`Field.cpp:1103-1271`) per pass:

1. Delete everything in rows 13 and 14 (`:1105-1116`). Rows 13/14 are therefore discarded at the start of every search pass.
2. On the first pass of a turn (`m_chain == 0`) run `predictChain()` on a cloned field (`:503-575`) to get `m_predictedChain`. This number gates attacker de-registration later.
3. Scan columns left-to-right, rows 0..11, flood fill (`findConnected`, order up, right, down, left, `:421-486`). Cells in row 12 never start a group and never join one. `puyoToClear` is the group threshold.
4. For each popping group: neighbours that are nuisance pop too (**except the cell directly above a popped puyo when that cell is in row 12**, `:1155-1157`). `m_point += 10 * size`; `linkBonus += getLinkBonus(size)`; track which colours popped (colour bonus uses the distinct-colour count).
5. `chain++` if anything popped. `bonus = chainBonus + colourBonus + linkBonus`; if `chain == 1 && bonus == 0` then `bonus = 1`. `scoreVal += point*bonus`, `currentScore += point*bonus`; if `m_addDropBonus` (Tsu) then `dropBonus` is capped at 300, added to `currentScore` and zeroed (`:1228-1252`). A Tsu all clear with a pop adds `30 * targetPoint` (`RuleSet.cpp:1132-1140`).

Garbage generation (`Player.cpp:1236-1276`, `destroyPuyos`) at `m_destroyPuyosTimer == m_chainPopSpeed`:

```
if chain >= requiredChain:
    div   = (players > 1) ? max(2, m_divider) : 2          // m_divider from the sender's p message
    power = feverMode ? m_feverPower (f32) : 1.0f
    m_eq  = int( f32(currentScore / targetPoint) * power * 3.f / f32(div + 1) )   // C++ evaluation order, f32
    currentScore -= targetPoint * (currentScore / targetPoint)                    // integer remainder carried over
    if m_bonusEq: m_eq += 1
else: currentScore = 0
```

`m_divider = max(2, activePlayers)` is computed by the **sender** at placement and sent in `p` (`Field.cpp:695`), so receivers use the sender's value.

Attack/defence resolution (`startGarbage` `:1425-1515`, `endGarbage` `:1564-1720`, accumulators `:1341-1394`) is integer logic over four counters per player, `cq` (in flight) and `gq` (ready) for each of normal and fever garbage, plus an "accumulator" list of attackers still chaining. Rules that matter:

- DEF = own cq+gq (both pools) + sum of opponents' in-flight `getAttackSum()` (`eq - max(garbage,0)`, floored at 0). `DEF <= 0 && eq > 0` -> attack; `DEF > 0` -> defend or counter; else no attack.
- An attacker adds itself to each target's accumulator at the start of its attack, adds `eq` to the target's `cq` at the end of the garbage animation, and removes itself only when `m_chain == m_predictedChain` (or a counter-attack after a move). `checkAnyAttacker` moves `cq` into `gq` only when the accumulator is empty (`:1359-1394`). Attackers that have lost or left are purged first.
- Defence reduces `gq` (never letting normal `gq` go negative, with spill into the other pool), and triggers `onOffset` and the `fo` message (`:1650-1660`). A negative total becomes a counter-attack.
- Receiving: `Field::dropGarbage` drops `min(gq, 30)` (at most 5 rows) unless `m_forgiveGarbage` is set. `forgive` is set at piece creation when the active `gq <= 0` outside fever (`Field.cpp:800-806`), at fever-chain drops, and by `onOffset` in Fever rule sets; it is consumed (`:1514-1516`). ONLINE players ignore `forgive` and drop exactly the amount in `g|n` (`:1451-1453`).
- Garbage cell placement: `x = legacyNuisanceDrop ? nuisanceDropPattern(6, cycle) : bag`, `y = gridY - 2`, stacking offset `i / 6` (`:1469-1486`). **Fever rule sets**: the fixed cycle `[0,3,2,5,1,4]` indexed by `m_garbageCycle % 6`, where `m_garbageCycle` increments per garbage puyo for the whole game and is reset only by `initValues` (`DropPattern.cpp:45-85` generator; verified by hand for width 6; `Player.cpp:329`). **Tsu rule set**: a per-drop bag of columns `0..5` seeded with MT (`resetNuisanceDropPattern` per drop; each puyo draws `idx = int(size * genrand_real1())`, swaps with last, pops, refilling when empty, `Player.cpp:1396-1423`). The `genrand_real1` inclusive range means `idx == size` can occur with probability about 2^-32 (out-of-bounds read in the legacy code; define it as "clamp").
- Margin time: `targetPoint` used for the *next* piece is `getTargetFromMargin(rule.targetPoint, rule.marginTime*60, marginTimer)` evaluated at `CREATEPUYO` (`Player.cpp:701`, `RuleSet.cpp:74-96`): constant until the margin elapses, then a 14-step halving schedule every `16*60` ticks (alternating `*3/4` and `/2`, using `pow(2.,step)`; exact, so integer shifts reproduce it). `m_marginTimer++` every tick except in `PICKCOLORS`/`IDLE` (`Player.cpp:2266-2269`). A `p` message sets `marginTimer = received` iff `own + 1200 >= received` (`Field.cpp:746-749`).
- Fever (`Player.cpp:1937-2255`): gauge `realCount` increments on offsets (`addFeverCount`, driven by `fo` for ONLINE players); fever starts only when the *displayed* count reaches 7, which lags `realCount` by 45 ticks (`FeverCounter.cpp:87-99`, `FeverCounter.h:13-14`). In fever: pop wait 11 ticks, garbage speed 8.0 / end 80, bounce end 40 (`Player.cpp:1997-2001`). Chain amount update rules and clamp 3..15 are in `checkEndFever` (`:2062-2135`); time bonuses `(predicted-2)*30` ticks, all clear +5 s and +2 chain amount. Fever chains are looked up in `feverChains[type 0-11][colours 3-5][length 3-15]` (468 strings, all present, `DropPattern.cpp:90-610`), colour-rotated per cell by `(d + offset) % colours + 1`, dropped bottom-up mirrored (`getFeverChain` `:616-640`, `Field::dropField` `Field.cpp:1556-1580`). The fever timer (900 ticks default, max 30 s) is tracked by the owner only; others learn the outcome from `fe`/`fc`.

### 2.6 Tick and frame timing: frame-locked

- Everything runs from `Game::playGame()` (`Game.cpp:420-700`) once per tick; there is no delta time anywhere in the simulation. `matchTimer` and `marginTimer` are tick counters.
- Scheduler: `GameWidgetGL::process()` runs `playGame()` when `now >= nextFrame`, `nextFrame += 1000/60` (integer ms = 16, `Client/gamewidgetgl.cpp:301-331`), then extra catch-up `playGame()` calls while `now > nextFrame` (frame skipping). The outer loop polls every 8 ms (`Client/gamemanager.cpp:721-745`). Real rate: **62.5 ticks/s**. This affects real-time speed of fever (900 ticks = 14.4 s real), margin escalation (`16*60` ticks = 15.36 s real), and the pop/garbage/readygo timings.
- Durations that determine chain pacing are exact integers:
  - `SEARCHCHAIN -> DESTROYPUYO`: `m_destroyPuyosTimer` starts at 1 and ends at `m_chainPopSpeed` (25 normal, 11 fever): 24 / 10 ticks.
  - `GARBAGE` phase: `m_garbageTimer += 4.8f` per tick from 0 until `> 100`: 21 ticks (4.8 x 21 = 100.8; x 20 = 96, no tie risk). Fever: `+= 8.0` until `> 80`: 11 ticks (`Player.cpp:1517-1552`).
  - `FALLPUYO`: puyo `accelerationY += 0.5` per tick, `spriteY += accelerationY` (`Puyo.cpp:86-90`, `Player.cpp:295`), release gated by `m_sweepFall += 0.5` per tick vs `fallDelay` (Fever only; Tsu releases all at once), landing when `spriteY > targetY`, then the bounce timer must reach `> 50` (fever 40) in steps of 2 (`Puyo.cpp:223-253`, `Field.cpp:877-975`). All quantities are multiples of 0.25 in `f32`, so exactly representable; the phase ends when no puyo is falling or bouncing (`Field.cpp:1076-1101`). The `exp`/`cos` bounce curves only drive sprite scale and offset, not logic.
  - `GETREADY`: 120 ticks (`Player.cpp:865-890`). Loss drop animation and `LOSEWAIT` are tick-driven (`:1870-1927`).
- Phase handler order inside `Player::play()` decides whether a transition costs 0 or 1 extra tick. Reproduce as "tick order".
- Cross-player timing coupling: because each client simulates every player locally, relative timing between an attacker's chain and a defender's piece decides the attack/offset result in each client's own view. The victim's real client is authoritative for what it drops (`g`), but the amount it computes depends on simulating the attacker's chain with the same tick counts. So tick-exact phase durations are **S**, not just cosmetic.
- `Game::m_stopChaining` (global, not per player): set when any peer's `m_waitForConfirm > 3`, and while set `garbagePhase()` returns early for **every** player (`Player.cpp:1517-1522, 2415-2431`). Named rule: "three-turn confirm stall".

### 2.7 Floating point threats

| Where | Type | Risk | Recommendation |
|---|---|---|---|
| `m_eq` formula (`Player.cpp:1263`) | `f32` mul/mul/div/trunc, `m_feverPower = pct / 100.0f` (`Game.cpp:390`) | different rounding if reordered or done in `f64`/integers | copy the exact `f32` expression and evaluation order; add unit tests. Rust does not fuse mul-add implicitly. The legacy Windows client may have been a 32-bit x87 build (not checked), which could differ from SSE; treat the SSE result as canonical and test |
| MT to colour (`MersenneTwister.cpp:203-206`) | `f64` | none if copied verbatim (checked); edge value maps to index `colors` | copy as `(x as f64 * (1.0/4294967295.0)) * colors as f64` then truncate; keep the `default -> Red` switch |
| nuisance bag index (`Player.cpp:1413-1416`) | `f64` | `idx == size` edge | same expression, clamp edge |
| `getTargetFromMargin` | `f64 pow(2., step)` | exact; integer shifts are equivalent | integers |
| fall/bounce/pop timing | `f32`, multiples of 0.25 | exact | integer frame counts, with a test that derives the counts from the legacy loop |
| gravity/bounce curves, particles, scale | `f32`, `exp`, `cos` | none for logic | free |

### 2.8 Everything in tick order (what a message does to one simulated opponent)

See section 3.

## 3. How each opponent's game advances

On every tick, each `Player` object (own, or `ONLINE` for a remote peer) runs `Player::play()` (`Player.cpp:583`). For `ONLINE` players, `processMessage()` runs first (`:2368-2385`) and then phase handlers run in code order. Messages arrive into `m_messages` (FIFO) via `Player::addMessage` (`:2387-2413`). `d` and `o` are consumed immediately on arrival; everything else is queued and each phase pops only what it expects, so unexpected messages block the queue head. The recorded replay stream is identical to this queue (section 6).

| Phase | Consumes | Effect on the simulated player |
|---|---|---|
| `PICKCOLORS` | `s|n`, `c|n` | spice menu selection and final colour count (3,3,4,5,5 for indices 0-4) (`Player.cpp:1000-1130`) |
| `GETREADY`/`WAITGARBAGE` | `n` or `g|n` | initial garbage handshake; replies `d`; then `FALLGARBAGE` |
| `MOVE` | `m` (cosmetic mirror, applied only if `turns` matches), `q` (snap and quick-drop), `p` | `m` sets coordinates, rotation, counters (`MovePuyo.cpp:1022-1060`); `q` drops the pair (`:1062-1098`); `p` ends `MOVE` (`placePuyos` `:1198-1224`) and increments `m_turns` |
| `CREATEPUYO` | `p` payload | places 2-4 puyos at the coordinates in `p`, adopts `scoreVal`, `dropBonus`, `divider`, `bonusEq`, and `marginTimer` (rule above) (`Field.cpp:657-798`). Colours come from `p`, not the local RNG |
| `DROPPUYO` ... `GARBAGE` | none | fully **local simulation**: gravity, chain search, popping, score, EQ, attack/defence against all other players in this client's view |
| `CHECKALLCLEAR` | none | all-clear check, then routes by rule set |
| `CHECKENDFEVERONLINE` | `fe`, `fc` | `fe` ends fever (`m_feverEnd`, optional fever-death lose check), `fc` continues |
| `WAITGARBAGE` | `g|n`, `n` | drops exactly `n` nuisance puyos (cells from the placement rule, section 2.5), replies `d` |
| `CHECKLOSER` | none | if the spawn cell(s) are occupied: ONLINE players go to `WAITLOSE` |
| `WAITLOSE` | `l` | `setLose`, reply `o` to the sender only (`:2463-2480`); all other messages are discarded while waiting |
| any (head of queue) | `fo` | `onOffset`: forgive garbage, +1 fever count, +1 s to the last attacker (rule-set dependent) |

The own player (`HUMAN`) is simulated by the same code but takes input from the controller, decides placement itself, and sends `p`, `g`/`n`, `l`, `fe`/`fc`, `fo`. After each of its own garbage drops it increments `m_waitForConfirm` on every other active player object, and decrements when `d` arrives (`Field.cpp:1522-1531`, `Player.cpp:2399-2403`). In `WAITCONFIRMGARBAGE` it stalls while any peer is more than 3 drops behind (`:2415-2431`).

Per-peer simulation state that the Rust Client must therefore keep for every opponent: a full board (normal and fever), the two garbage counters pairs and accumulator, fever gauge/time/chain amount, `m_turns`, `m_chain`/`m_predictedChain`, margin timer, `m_allClear`, `m_forgiveGarbage`, the piece queue and all RNG streams, the garbage cycle counter, and the message FIFO.

## 4. Candidate list of legacy quirks other players or replays can see

Each should become a named, documented, tested rule in the Rust design. Where a quirk is a plain bug nobody could have relied on, the entry says so and the recommendation column proposes keeping or dropping it.

| # | Candidate rule name | Where | Why it matters | Verdict |
|---|---|---|---|---|
| 1 | Tsu uses classic pool randomizer, Fever uses MT | `RuleSet.cpp:1052`, `:1330`; `Player.cpp:525-529`; `RNG/*` | determines everyone's Next windows and pieces | keep (S/D) |
| 2 | RNG colour mapping `int(real1*colors)`, default Red | `LegacyPuyoRng.cpp:14-27` | colours; `x=0xFFFFFFFF` edge | keep verbatim |
| 3 | TGMR single reroll vs first 4 list entries, both colours checked before push | `Player.cpp:1722-1771` | piece sequence, RNG call count | keep |
| 4 | Quadruplet colour-2 redraw loop | `Player.cpp:1736-1740` | RNG call count (Fever) | keep |
| 5 | Initial queue 3,3,m colours + all-clear-start reroll | `Player.cpp:372-410` | opening queue | keep |
| 6 | Same seed for every player's piece stream; fever/nuisance seeds `seed + peerId` (+1 for fever colour) | `Player.cpp:76-82, 240, 257-275` | fairness and cross-client determinism | keep |
| 7 | Lowest-id seed proposer (starts from `players[0]` even if inactive) | `Game.cpp:859-872` | who supplies the seed | keep or fix: an inactive `players[0]` with the lowest id would be chosen by legacy |
| 8 | All-clear (outside fever) draws chain type from the **piece** stream | `Player.cpp:1969` | desyncs the Next queue after the all clear; visible field | keep (S) |
| 9 | Fever chain type > 4 collapses to type 0 (Fever15, EndlessFeverVS) | `LegacyPuyoRng.cpp:25-26`, `RuleSet.cpp:1453, 1704` | 8/12 of fever chains are the type-0 Stairs; types 5-11 unreachable | keep for wire parity; could be a room-level opt-in fix later |
| 10 | Per-character drop pattern (shape sequence) | `DropPattern.cpp:14-43` | board shapes and damage tables depend on character | keep (S) |
| 11 | Per-character chain bonus tables, `*699/999` in Fever online, chain-1 bonus 0 there | `RuleSet.cpp:20-72, 1423-1445` | attack strength | keep (S) |
| 12 | Fixed nuisance cycle `[0,3,2,5,1,4]` with per-game cumulative counter (Fever) vs MT bag (Tsu) | `Field.cpp:1469-1486`, `DropPattern.cpp:45-85`, `Player.cpp:1396-1423` | where garbage lands, so chain sims | keep (S) |
| 13 | Max 30 garbage puyos per drop | `Field.cpp:1466, 1499` | pacing, wire (`g|n`) | keep (S) |
| 14 | Hidden-row rules: row 12 never links, rows 13-14 wiped every search, nuisance directly above a popped puyo in row 12 survives | `Field.cpp:1105-1116, 440-486, 1155-1157` | chain outcomes with tall stacks | keep (S) |
| 15 | Lose when spawn cell (x=2,y=11) occupied; second cell x=3 in Fever; fever-death toggle | `Player.cpp:1789-1817`, `RuleSet.cpp:1213, 1452` | who loses and when | keep (S) |
| 16 | Predicted-chain-gated attacker de-registration | `Player.cpp:1517-1720`, `Field.cpp:503-575` | exactly when garbage turns from "in flight" to "arrives" | keep (S) |
| 17 | `forgiveGarbage` | `Field.cpp:800-806, 1514-1516`, `RuleSet.cpp:611, 1202, 1385` | whether garbage drops this turn | keep (S) |
| 18 | `m_eq` `f32` formula, `divider = max(2, activePlayers)` sent by sender, bonus-EQ `+1`, leftover score carried | `Player.cpp:1236-1276`, `Field.cpp:694` | attack amounts | keep verbatim (S) |
| 19 | Margin-time schedule and "adopt if `own + 1200 >= received`" | `RuleSet.cpp:74-96`, `Field.cpp:746-749`, `Player.cpp:2266` | target points over time | keep (S) |
| 20 | Drop bonus: cap 300, Tsu only, applied once, taken from the sender's `p` | `Field.cpp:1245-1252`, `MovePuyo.cpp:472-505` | attack strength in Tsu | keep the cap and one-shot application (S); the soft-drop accrual itself is own-play (the receiver trusts `p`) and could change |
| 21 | 16 ms tick (62.5 Hz) | `Client/gamewidgetgl.cpp:301-331` | real-time feel of fever (15 s), margin steps, chain speed, mixed-room fairness | **decision needed**: keep 62.5 Hz tick for sim parity, or 60 Hz |
| 22 | Phase durations (24/21 normal, 10/11 fever; fall/bounce counts; 120-tick GETREADY) | section 2.6 | cross-player timing of offsets | keep (S) |
| 23 | Fever gauge light delay (45 ticks before the displayed 7 triggers fever) | `FeverCounter.cpp:87-99` | when fever starts, and what chain was in progress | keep (S) |
| 24 | Fever chain amount rules, clamp 3..15, `getFeverChain` out-of-range maps to 15, time bonuses | `Player.cpp:2062-2135`, `DropPattern.cpp:616-640` | fever field contents | keep (S) |
| 25 | Three-turn confirm stall (global `m_stopChaining`) | `Player.cpp:1517-1522, 2415-2431` | stalls all local sims | keep |
| 26 | `PICKCOLORS` spice mapping 3,3,4,5,5 | `Player.cpp:1030-1045` | room option `colors=0` | keep |
| 27 | EndlessFeverVS: initial 270 garbage, endless fever | `RuleSet.cpp:1825-1836` | variant behaviour | keep if that rule set is supported |
| 28 | `puyoToClear` forced to 4 in Fever rule sets, honoured in Tsu | `RuleSet.cpp:1340, 1602, 1829` | room options | keep |
| 29 | Room description string format and client defaults (`feverPower` default 192, `targetPoint` default 70 in custom rooms) | `Client/common.cpp:61-126`, `Client/gamemanager.cpp:98-142` | what other clients display and run | keep format (S) |
| 30 | Replay: messages of 64 chars or more are written as empty; empty messages block replay playback | `Player.cpp:2387-2396`, `Field.cpp:719-727` | legacy replays with long `m`/`p` lines may stall | reader must skip empty messages (not a rule to copy) |
| 31 | `spectate|...` field list mismatch and approximate RNG fast-forward | `Game.cpp:1045-1072`, `Player.cpp:2482-2560` | late joiners | only if the Rust Client plays host to late joiners |

## 5. What can safely be dropped or redesigned

Safe (nobody else's simulation depends on it, or it is cosmetic):

- Everything graphical and audio: sprites, bounce/squash curves, particles, light effects, character animations and voices, chain words, tray rendering (`Puyo.cpp` bounce math, `OtherObjects.cpp`, `Animation.cpp`, `Sprite.cpp`, `Sound.cpp`).
- Own-piece movement physics and input handling: rotation/flip/wall-kick feel, DAS/ARR (`MovePuyo.cpp:380-520`), soft-drop speed constants (`m_dropSpeed = 2`, `m_fastDrop = 48`), quick-drop feel. Peers only see the final coordinates in `p` (and optionally mirrored `m`/`q`). Constraints that remain: emit legal landed coordinates, a valid `p` for the shape/orientation the peers will interpret, and keep `m_turns` consistent. The legacy code does not validate `p` (invalid coordinates simply fail to place), so the Rust Client should be strict on receive but must not crash.
- `m` messages (cosmetic mirror) may be sent sparsely or not at all, and may be ignored on receive; legacy peers tolerate their absence. `m` is also what bloats replays.
- Soft-drop bonus accrual rate in Tsu (the receiver trusts `dropBonus` in `p`); only the 300 cap and the one-shot application must match.
- Spectator-join machinery (`spectate|`, `update|`) apart from the minimum needed to receive; the legacy version is lossy anyway.
- AI/CPU players, offline rule sets (Endless, Tsu offline, Excavation, EndlessFever), offline replays of those rule sets.
- Global RNG usage (`getRandom`), proposed-seed generator (any uniform source in `[0, 1e6)`).
- Dead code and duplicate assignments (`m_puyoBounceEnd` set twice, `Player.cpp:2147-2148`; deprecated `searchFallDelay`).
- C++ memory-management details (leaked RNG objects, raw arrays, `nuisanceDropPattern` array allocation).
- Internal structure: this design is free to use a clean data model (for example one explicit tick-driven state machine per player, integer frame counts) as long as externally visible outputs and timings match.

Redesign candidates that need an explicit decision rather than a silent change: tick rate (62.5 vs 60 Hz), fixing the fever-chain-type collapse, the all-clear piece-stream draw, inactive-`players[0]` seed selection.

## 6. `.rvs` v3 replay format

Source: `Game.cpp:18-23` (XOR), `:1074-1257` (`saveReplay`), `:1259-1395` (`loadReplay`), `Game.h:33-47`, `Player.h:45-63`, `GameSettings.h:28-41`, `Controller.h`, `Controller.cpp`. All integers are little-endian (host order on x86), structs are written raw with C/C++ padding, so offsets below assume the standard x86-64 and x86 MSVC/GCC layout (padding computed by hand; not compiled).

### 6.1 File layout

```
[ReplayHeader        40 bytes]
[ReplayRuleSetHeader 76 bytes]
for each player (numPlayers from rules header, in player-slot order):
    [ReplayPlayerHeader 64 bytes]
    [movement blob   : vectorSizeCompressedMovement bytes]
    [message blob    : vectorSizeCompressedMessage  bytes]
```

No magic beyond `RPVS`, no checksum, no total length. The reader seeks by cumulative offsets (`Game.cpp:1319-1327`) and does not check read results.

`ReplayHeader` (40 bytes):

| offset | size | field |
|---|---|---|
| 0 | 4 | `mw` = `'R','P','V','S'` (not validated on load) |
| 4 | 2 | `versionNumber` (i16) = 3; load rejects files with a higher version than 3 (`:1276`) |
| 6 | 11 | `date` `"YYYY/MM/DD"` + NUL |
| 17 | 9 | `time` `"HH:MM:SS"` + NUL |
| 26 | 2 | padding |
| 28 | 4 | `duration` (i32), final `matchTimer` in ticks |
| 32 | 1 | `numberOfActivePlayers` (i8) |
| 33 | 3 | padding |
| 36 | 4 | `randomSeed` (u32) = `m_randomSeedNextList` |

`ReplayRuleSetHeader` (76 bytes, 19 x i32): `ruleSetType` (`Rules` enum as int: 0 ENDLESS, 1 TSU, 2 FEVER, 3 ENDLESSFEVER, 4 ENDLESSFEVERVS, 5 TSU_ONLINE, 6 FEVER_ONLINE, 7 FEVER15_ONLINE, 8 ENDLESSFEVERVS_ONLINE, 9 EXCAVATION, `RuleSet.h:50-61`), `marginTime` (seconds), `targetPoint`, `requiredChain`, `initialFeverCount`, `feverPower`, `puyoToClear`, `numPlayers`, `quickDrop`, then `futureRules[10]` (written as zeros). Note `colors` is **not** stored here; it is stored per player.

`ReplayPlayerHeader` (64 bytes):

| offset | size | field |
|---|---|---|
| 0 | 32 | `name` (NUL-terminated, up to 31 chars) |
| 32 | 2 | `currentWins` (i16) |
| 34 | 2 | padding |
| 36 | 4 | `onlineId` (u32 peer id; **needed to derive fever and nuisance seeds**) |
| 40 | 1 | `playerNum` |
| 41 | 1 | `playerType` (0 `HUMAN`, 1 `CPU`, 2 `ONLINE`) |
| 42 | 1 | `character` (`PuyoCharacter`, 0-23) |
| 43 | 1 | `active` (active at start) |
| 44 | 1 | `colors` |
| 45 | 3 | padding |
| 48 | 4 | `vectorSizeMovement` (uncompressed bytes) |
| 52 | 4 | `vectorSizeMessage` (uncompressed bytes) |
| 56 | 4 | `vectorSizeCompressedMovement` |
| 60 | 4 | `vectorSizeCompressedMessage` |

Blobs: each is `zlib compress()` (zlib wrapper with default level) of a packed array, then **XOR-ed in place with the repeating ASCII key `pvs2424`** (`Game.cpp:18-23`; the key restarts at each blob). A size of 0 means the blob is absent (no bytes written). Compress buffer is `1.1*len + 12`.

- Movement blob: array of `ControllerEvent { i32 time; i8 ev; 3 bytes padding }` = **8 bytes each**. `ev` is a button edge: 0/1 up press/release, 2/3 down, 4/5 left, 6/7 right, 8/9 A, 10/11 B (`Controller.cpp:3-16`). `time` is the `matchTimer` tick at which the edge occurred. Padding bytes are uninitialised in the writer (`ControllerEvent` constructor sets only the two fields), so files can differ in those bytes; readers must ignore them.
- Message blob: array of `MessageEvent { i32 time; char message[64]; }` = **68 bytes each**. `time` is the local `matchTimer` tick when the message was **received** (or, for the recorded human's own `p`, sent). `message` is the exact game-channel text, NUL padded, in the same format as on the wire (`p|...`, `m|...`, `g|n`, `n`, `d`, `fo`, `fe`, `fc`, `l`, `q|...`, `s|n`, `c|n`), plus the pseudo-message `exit` (a player left) added by `unbindPlayer` (`Player.cpp:2328-2331`). Messages of 64 characters or more are stored as an empty string (`Player.cpp:2391-2396`, `Field.cpp:719-727`).

### 6.2 What is recorded, and from whose point of view

Recording is from the **local viewer** (the player who pressed record, or the spectator). `m_recordMessages` is appended in `Player::addMessage` for every network message received for an `ONLINE` player (`Player.cpp:2387-2396`), and for the local human in only one place: its own `p` message, at send time (`Field.cpp:719-727`). The local human's `g`, `n`, `l`, `fe`, `fc`, `fo` and `m`/`q` are **not** recorded; its own controller edges are, as movement events (`Controller::record`, `Controller.cpp:201-250`, only on frames with `t > 0`). Files are saved by whichever player's `checkWinner` fires (`Player.cpp:1819-1835`), including `ONLINE` players in the local simulation, so loser-side clients also save. Filename: `User/Replays/<opp name or NNp or Spectator>/<date>/<RULES>_(<HHMMSS>)_<A>_vs_<B>_<score>.rvs` (`Game.cpp:1097-1136`).

### 6.3 Playback and the exact-simulation question

- `loadReplay` rebuilds the rule set from the file, sets `m_randomSeedNextList` from the header, restores per-player name, id, wins, type, character, active and colours (`Game.cpp:1287-1394`), then calls the normal `resetPlayers`. RNG seeding therefore uses the stored `onlineId`s; the lowest-id seed selection is skipped (`:870`).
- Each tick (`Game.cpp:559-580`): messages whose `time == matchTimer` are pushed into that player's queue (skipping `s...`/`c...` colour-select messages); controller edges drive the local human's input (`Controller.cpp:85-155`). `ONLINE` players are simulated exactly as in a live game.
- For the recorded **human**, `p` messages come from the recorded stream and end `MOVE` (`MovePuyo.cpp:1198-1224`, `Field.cpp:673-675, 730`), so its **placement does not depend on re-simulating movement**: the controller edges only animate the falling pair. But its garbage drops, losses and fever end/continue are **not** recorded: they are recomputed by the local simulation (`HUMAN` takes the non-waiting branches in every rule set's `endPhase`). Its outcome therefore depends on the simulation timing matching the recording machine's.
- Therefore: **replay playback needs the same exact simulation as online play**, and for the recorded human's own board it needs *more* than online play does: at the recorded timing, incoming garbage amount and arrival tick, fever timer expiry, and loss must come out identically. Online, those decisions are made once by the real owner and shipped; in a replay they are recomputed, and any divergence snowballs because the recorded `p` coordinates assume the board the original produced. The opponents' sides are as exact as online play requires, because their `g`/`l`/`fe` are recorded.
- Version differences: `< 3` replays set legacy MT and fixed-cycle nuisance for all rule sets (`Game.cpp:1283-1289`); `<= 1` replays use `getColorBonus(0)` instead of the real colour bonus (`Field.cpp:1225-1228`). Version 3 is current.
- Rewind and fast-forward are implemented by **re-simulating from the start** to the target tick (`Game.cpp:644-678, 680-690`), which is only valid because the simulation is deterministic given the recorded inputs and seeds. A Rust design built on a pure tick function gets this for free.

### 6.4 Estimated extra cost beyond online play

Assuming the online Client already has an exact, tick-driven simulation and the legacy game-channel message codec:

| Item | Extra effort | Notes |
|---|---|---|
| Container read/write (struct layout, zlib, XOR, padding-agnostic parsing) | small (days) | straightforward; test against real files |
| Replay driver (inject messages by tick, human-as-recorded mode, pause, fast-forward, rewind by re-sim) | small to medium | reuses the live simulation; needs "human player whose placement comes from `p` and everything else is local" mode, which is the same code path as `ONLINE` plus local garbage/fever |
| Recording (collect received messages with tick stamps, own `p`) | small | message log already exists for the sim |
| Parity on the recorded human's own board (timing exactness beyond what online needs) | **the real extra cost and risk** | if the simulation is tick-exact for opponents it is mostly done, but the remaining gaps (own-board garbage arrival tick, fever expiry tick, the 62.5 Hz scheduler, handler order) get exercised |
| Version 1/2 support | optional, medium | extra legacy flags; recommend v3 only |
| Test corpus | blocker for confidence | the repo has no `.rvs` fixtures; need real community replays and an oracle |

Rough size: container plus driver is around 10 to 20 percent of the effort of the online simulation; the exactness risk is shared with online play, not additional, with the caveat that replays turn *every* timing assumption into a visible failure instead of a silent drift. If online parity is reached with a regression suite, read-only v3 playback is almost free. If parity is hard, replay is the first thing to cut, which matches the decided policy. Suggested staging: read-only v3 playback first (it doubles as a conformance test, see below), recording later, and only support writing `.rvs` if Legacy clients should be able to watch Rust replays.

**Replays as a conformance oracle**: a recorded `g|n` for an `ONLINE` victim is that victim's real client's decision. Running the Rust simulation over a recorded replay and comparing its own computed incoming garbage for that victim with the recorded `g|n` gives a per-turn pass/fail check for the whole attack/defence, chain, scoring, margin and nuisance logic using real data, with no need to run the legacy client.

## 7. Open questions and unverified points

- Whether public community replays exist in sufficient volume to build a corpus (not searched).
- Whether the shipped Windows legacy client was an x86-32 (x87 `FLT_EVAL_METHOD`) build, which would affect only the `m_eq` `f32` expression. Not determinable from source.
- Struct padding offsets in section 6.1 are computed by hand from the declarations (standard alignment); a real `.rvs` file should be used to confirm before writing a parser. Replay version 3 files from old builds may contain different padding bytes.
- The `p` and `m` message lengths relative to the 63-character recording limit were estimated by hand (typical `p` is about 54 characters, `m` can approach or exceed 63), not measured.
- Triplet/quad/big orientation reconstruction on the receiver (section 2.2) was read but not exercised; fever-rule rooms with long-tail character patterns should be tested against a legacy client.
- Behaviour of the closed server with respect to room description strings is unknown (ticket #2).
