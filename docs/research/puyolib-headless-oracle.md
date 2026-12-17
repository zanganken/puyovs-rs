# Can Legacy Puyolib run headless as a differential test oracle?

Research for [issue 13](https://github.com/zanganken/puyovs-rs/issues/13). Source: `puyonexus/puyovs` (GPL-3.0), local checkout at commit `13b628cbd8b65126743c165ed37dbb26929f4f39`. All paths below are relative to that repo; `Puyolib/` is the game logic, `Client/` is the Qt frontend, `ClientNG/` is an unfinished SDL frontend. Line numbers refer to that commit.

## Verdict

**Feasible, with caveats. Rough effort: 3 to 5 working days for a first useful differential harness, then small ongoing upkeep.**

A throwaway check confirmed the core claim. All 32 Puyolib translation units compile on Linux with plain `g++ -std=c++17` and only zlib (about 3.4 s wall clock on 8 cores at `-O0`, no Qt, no ENet, no SDL). Linking needs just 8 network symbols. A 67-line stub (null `Frontend`, stub `PVS_Client`, a driver loop) ran a 2-player `TSU_ONLINE` match for 1500 ticks, produced `m|` messages, advanced phases, and gave byte-identical output across two runs with different wall-clock seeds. Nothing in `/home/zanganken/projects/puyovs` was modified; the check lived in `/tmp`.

The caveats, in order of importance:

1. Button-for-button parity of the **own** piece is not a goal of the Rust design (issue 9: own-piece movement is a fresh design), so the oracle's value is at the peer-visible level, not the button level. See "How to use it".
2. Several state items (RNG positions, next-list, the fever field) are `private`. They need a `#define private public` trick or a small source patch, or must be inferred from observable output.
3. Puyolib has process-wide globals, so one `Game` per process.
4. It is GPL-3.0 C++ and should stay in a dev-only, never-shipped crate or separate process.

## 1. What Puyolib depends on

### Frontend interfaces (the only real seam)

Everything the logic needs from the outside world is one abstract class in `Puyolib/Frontend.h` (230 lines):

- `FeImage` (`width`, `height`, `pixel`, `error`, `setFilter`), `FeShader`, `FeSound` (`play`, `stop`), `FeText`, `FeFont` (`Frontend.h:56-151`).
- `struct FeInput { bool up, down, left, right, a, b, start; }` (`Frontend.h:153-155`).
- `FeRenderTarget`: image/font/shader loading, matrix stack, blend/depth/alpha state, `drawRect`, `clear`, `swapBuffers` (`Frontend.h:157-209`).
- `Frontend : FeRenderTarget`, adding `loadSound`, `musicEvent`, `musicVolume` and `inputState(int pl)` (`Frontend.h:211-228`).

The game holds a `Frontend*` in `GameData::front` (`global.h:97`). Rendering is entirely separate from the tick: `Game::playGame()` (`Game.cpp:420`) never draws; drawing happens in `Game::renderGame()` (`Game.cpp:689`), and every `->draw(m_data->front)` call is on the render path. So a headless driver simply never calls `renderGame()`.

What the tick path does call on the frontend:

- `inputState(i)` once per local seat per tick (`Game.cpp:427-433`).
- `musicEvent(...)` on fever entry and exit (`Player.cpp:2014`, `Player.cpp:2166`).
- Image/sound/font/shader loading during `initGame`, `Player` construction, and `Animation` setup (`Game.cpp:178-256`, `Player.cpp:192`, `Animation.cpp:407-433`).

### Assets: needed only as non-null handles

`Game::loadImages` dereferences `imgPuyo` without a null check (`Game.cpp:194`), and `AssetManager::loadSound` dereferences the result of `bundle->loadSound` (`AssetManager.cpp:~108-125`). With no bundles loaded it crashes. The fix is to have the stub `Frontend::loadImage/loadSound` always return a dummy object with `error() == false`, and to load one `FolderAssetBundle` (as `ClientNG/Scenes/Game/InGame.cpp:88-89` does). No asset files are required.

Only two logic-adjacent uses of image content exist, and both are cosmetic offsets:

- `quadrupletCenter` is computed from a pixel of `imgPuyo` (`Game.cpp:184-190`) and used only for sprite centers (`NextPuyo.cpp:268`, `MovePuyo.cpp:339`).
- `Player::setFieldImage` picks a sprite (`Player.cpp:570-578`).

Animation XML files (`Animation.cpp:33`) fail softly: `m_error = true` plus a line on stdout. The smoke test ran 1500 ticks with a non-existent asset directory and printed only those "could not be loaded" lines.

### Globals

- `gRng` (`global.cpp:55`), a Mersenne Twister, seeded from `timeGetTime()` in `initGlobal()` (`global.cpp:158`, called from the `Game` constructor, `Game.cpp:31`). Uses: seed proposals (`Menu.cpp:116`, `Game.cpp:306`, `Game.cpp:857`), CPU players (`AI.cpp:45-51`), particle effects (`OtherObjects.cpp:37-87`, `Field.cpp:1292`), and the fever background colour (`Player.cpp:2245`, cosmetic). None of these feed the Online rule sets' simulation state, except the proposed seed, which the driver sets explicitly. Two runs with different clock seeds were byte-identical in the smoke test.
- `activeGame` (set in `Game.cpp:33`), `debugMode`, `useShaders`, `voicePattern*` (`global.h:162,180`, `global.cpp:151-205`). The first makes the library single-instance: one `Game` per process, or at least strictly serial use.
- `GameData` (`global.h:~95-125`) holds `globalTimer` and `matchTimer`. These are tick counters, not clock reads.

### Wall clock

Only three places read the clock, and none is on the logic path when `playGame()` is called directly:

- `timeGetTime()` definition and the `initGlobal` seed (`global.h:19-35`, `global.cpp:158`).
- The frame limiter in `Game::loop()` (`Game.cpp:790-830`), which is not used by either Qt client: `GameWidgetGL::process()` calls `playGame()` itself on a `1000 / 60` ms schedule (`Client/gamewidgetgl.cpp:294-330`), which matches ADR 0004's integer 16 ms tick. `ClientNG` also calls `playGame()` directly (`ClientNG/Scenes/Game/InGame.cpp:70`).

### File I/O

- `AssetBundle.cpp` / `AssetManager.cpp` (`std::filesystem` directory scans for skins, only in listing functions) and `Animation.cpp` (tinyxml `LoadFile`). All avoidable or soft-failing as above.
- `createFolder` (`global.cpp:140-146`), `Game::saveReplay` and `Game::loadReplay` (`Game.cpp:1074`, `Game.cpp:1259`). Replay load is a ready-made driver for `.rvs` files (see "Alternative driver").
- zlib, for replays only (`Puyolib/CMakeLists.txt:35` links `ZLIB::ZLIB`).

### Network classes

Puyolib does not use ENet directly. It uses the concrete class `PVS_Client` from `PVS_ENet/` (not an interface), held as `Game::m_network` (`Game.h:35,89`). The call sites are few and every one is guarded by `m_connected`:

- Outbound: `sendToChannel(CHANNEL_GAME, ...)` for `p|`, `m|`, `q|`, `g|`, `n`, `l`, `fe`, `fc`, `fo`, `d`, `s|`, `c|` (16 sites, e.g. `Field.cpp:717`, `Field.cpp:1510`, `Field.cpp:1521`, `MovePuyo.cpp:445`, `MovePuyo.cpp:1145`, `Player.cpp:1010,1018,1090,1658,1808,2074,2085,2457`), plus `sendToPeer` for `o` (`Player.cpp:2474`) and `sendToServer` for ranked-match traffic (`Player.cpp:1921`, `Game.cpp:1460,1480`).
- Lobby metadata: `channelManager.getChannel/getStatus`, `getPVS_Peer`, `requestChannelDescription` in `Game::checkLowestId` and `Game::sendDescription` (`Game.cpp:975-1043`).
- Inbound is **not** a callback into Puyolib. The Qt `GameManager` calls `Player::addMessage(string)` for the right seat (`Client/gamemanager.cpp:475,536`). That is the injection point for Remote Seats.

The `PVS_ENet` headers compiled without ENet headers present (ENet appears only as forward declarations, `PVS_Client.h:13-17`).

## 2. Stubs a headless build needs

| Stub | What | Size |
|---|---|---|
| Null `Frontend` | Subclass of `Frontend` with all pure virtuals as no-ops. `loadImage/loadSound/loadFont` return dummy non-null objects. `loadShader` returns `nullptr` (it is already guarded by `useShaders`, `Game.cpp:88`). `inputState(pl)` returns scripted `FeInput`. | about 60 lines (plus dummy `FeImage/FeSound/FeText/FeFont`, about 10 lines) |
| `PVS_Client` | Define the 8 undefined symbols that `nm` reports: `sendToChannel` (2 overloads), `sendToServer(const char*)`, `sendToPeer`, `requestChannelDescription`, `getPVS_Peer`, `PVS_ChannelManager::getChannel`, `PVS_ChannelManager::getStatus`, plus ctor/dtor and a concrete subclass because the class has 23 pure virtual `on*` callbacks (`PVS_Client.h:38-58`). `sendToChannel` appends to an outbound log, which is the oracle's message output. | about 25 lines |
| Driver / shim | Build `GameSettings` and `Game`, construct players, bind seats, `resetPlayers`, tick loop, state dump. | about 150 to 250 lines |

Total: roughly 250 to 350 lines of C++ for stubs and driver, versus 21,738 lines of Puyolib. No Qt, Input lib, Audio lib, SDL or ENet code is pulled in.

An alternative to stubbing `PVS_Client` is a small patch that makes `m_network` an interface. The stub approach needs no change to Puyolib and is enough.

## 3. Building from Rust on Linux CI

- **Realistic.** The link check above is concrete: 32 objects, `-lz`, nothing else. Recommended mechanism is the `cc` crate in a dev-only crate's `build.rs` (`cpp(true)`, `-std=c++17`, the file list from `Puyolib/CMakeLists.txt:1-35` minus `main.cpp`, plus the stubs), with a flat `extern "C"` shim. `cxx` is not worth it: the `Frontend` subclass with virtuals is easier to keep entirely on the C++ side, and a flat C ABI (a few functions) is trivial to bind.
- **Vendoring.** Puyolib is not a package; it would be a git submodule or a pinned checkout (the legacy repo is already the reference). Its own `Puyolib/CMakeLists.txt` also works as a standalone target (`add_library(Puyolib STATIC ...)`, needs `ZLIB::ZLIB`), so a plain CMake `add_executable(oracle ...)` outside Rust is equally realistic.
- **Licence.** Puyolib is GPL-3.0 and the Rust project is itself a GPL-3.0 port (`GLOSSARY.md:3`), so linking is not a compatibility problem. Still keep the oracle in a `publish = false` dev crate, excluded from release builds, so no binary distribution question arises.
- **Cost on CI.** About 20 s of CPU to compile at `-O0`; negligible. Needs `g++` and `libz-dev`, both present on standard Linux runners.
- **Preferred shape.** Make the oracle a standalone CLI (CMake target or `cc`-built binary) that reads a scenario file and emits a JSONL trace, one record per tick. A Rust test diffs the Rust trace against it. Benefits: a crash or global state in the C++ cannot affect the Rust test process, parallelism is per-process (needed because of `activeGame`), and golden traces can be generated offline and checked in, so ordinary CI never needs to build the C++ (a nightly or manual job regenerates and compares).

## 4. How the C++ is driven tick by tick

Setup (verified in the smoke test, `RuleSetInfo(Rules::TSU_ONLINE)`, 2 seats):

1. `GameSettings`: `numPlayers`, `numHumans = 1`, `useCpuPlayers = false`, `pickColors = false`, `startWithCharacterSelect = false`, `playSound = false`, `baseAssetDir` anything, `defaultPuyoCharacter`. (`GameSettings.h:44-95`; the Qt path sets the same fields in `Client/gamemanager.cpp:161-196`.)
2. `Game game(settings, dbg); game.initGame(&nullFrontend, assetManager)` (`Game.cpp:295`). `initGame` creates the players via `initPlayers` (`Game.cpp:257-282`): `numHumans` HUMAN seats first, then ONLINE seats (when `useCpuPlayers` is false).
3. Wire the stub network: `game.m_network = &stub; game.m_connected = true; game.m_channelName = "x"`. `m_connected` is the gate for **all** outbound messages and for the Online-only behaviours (confirm stall, `d` replies), so it must be true to get message output.
4. Bind seats: `players[i]->bindPlayer(name, onlineId, true)` (`Player.cpp:2303`, public). Set `players[0]->m_proposedRandomSeed`. `Game::resetPlayers` (`Game.cpp:853-885`) picks the seed from the lowest-id active player (the legacy scan, `Game.cpp:861-871`, starts at `players[0]`) and calls `Player::reset`, which seeds each player's RNGs from `m_randomSeedNextList + m_onlineId` (`Player.cpp:232-238`, `initValues` at `Player.cpp:262-266`). Set `m_currentGameStatus = GameStatus::PLAYING` first.
5. Tick: `game.playGame()` (`Game.cpp:420`). One call is one Tick; every timer counts these calls.

Per-tick injection:

- **Local seat buttons.** `Frontend::inputState(i)` is called each tick for `i < numHumans` (`Game.cpp:427-433`) and feeds `Controller::setState(FeInput, matchTimer)` (`Controller.cpp:22`), which converts levels to held-tick counters (`m_a++` etc.). Control the returned struct from the driver's scripted input. This is the exact analogue of the Rust bitmask.
- **Remote seat messages.** `Player::addMessage(str)` (`Player.cpp:2387`) on the ONLINE seat; `d` and `o` are consumed immediately (`Player.cpp:2399-2409`, matching "consumed on arrival" in issue 9), everything else is appended to `m_messages` and consumed in FIFO order by the phase handlers (head-of-line blocking, e.g. `Field.cpp:674-753` for `p`, `Player.cpp:2439` for `n`/`g`). This exactly mirrors what `Client/gamemanager.cpp:475` does with network traffic.
- **Outbound.** Everything the Local seat would send arrives in the stub `sendToChannel`; capture it as the oracle's output.

Observed in the smoke test: the match runs get-ready (phase 0, 120 ticks) and spawns pieces, emits `n`, then `m|...` position broadcasts every few ticks, drops to `WAITCONFIRMGARBAGE` (phase 46), and then correctly **stalls** after 3 turns because no `d` ever arrives from the remote seat (`Field.cpp:1525-1530` increments the peers' `m_waitForConfirm`; `Player::confirmGarbage` blocks when any peer has more than 3, `Player.cpp:2415-2430`). This is the legacy three-turn confirm stall working as designed, and it means the harness must answer `d` (and `g`/`n`) for the remote seat to progress, exactly as a real peer would.

## 5. Reading per-Tick state

Most of the useful state is already public on `Player` (`Player.h:140-285`):

- Phase: `m_currentPhase` (enum `Phase`, `RuleSet.h:10-42`), `m_loseWin`.
- Score and chain: `m_scoreVal`, `m_currentScore`, `m_chain`, `m_predictedChain`, `m_point`, `m_bonus`, `m_linkBonus`, `m_puyosPopped`, `m_totalGroups`, `m_dropBonus`, `m_divider`, `m_bonusEq`, `m_marginTimer`, `m_turns`, `m_allClear`.
- Garbage: `m_normalGarbage` and `m_feverGarbage` (`GarbageCounter { cq, gq, accumulator }`, `Player.h:27-31`), `m_activeGarbage`, `m_targetGarbage`, `m_attackers`, `m_garbageDropped`, `m_garbageCycle`, `m_eq`, `m_tray`, `m_lastAttacker`, `m_attackState`.
- Fever: `m_feverMode`, `m_feverEnd`, `m_feverGauge`, `m_currentFeverChainAmount`, `m_feverSuccess`, `m_calledRandomFeverChain`.
- Confirm stall and messages: `m_waitForConfirm`, `m_messages` (queue contents), `m_loseConfirm`, `Game::m_stopChaining`.
- Field: `m_activeField->getFieldString()` (`Field.cpp:1615-1640`) dumps the 6 x 15 board (hidden rows included) as digits 0 to 6 (colour+1, nuisance=6) with trailing zeros trimmed. It does not encode hard puyos, fall offsets or links, so it is a settled-board compare, not a pixel-exact one. Field accessors `getColor/getPuyoType/isPuyo/get(x,y)` are public (`Field.h:35-50`), and `Puyo` exposes the fall state (`Puyo.h:~25-45`) for a finer compare if needed.
- Falling piece: `m_movePuyo` (public) for position and orientation.
- Time: `GameData::matchTimer` and `globalTimer`.

What is `private`:

- RNG state. `m_rngNextList`, `m_rngFeverChain`, `m_rngFeverColor`, `m_rngNuisanceDrop`, `m_nuisanceList`, `m_nextList` are in the `private:` block (`Player.h:286-310`). `PuyoRng` has no position accessor (`RNG/PuyoRng.h:18-22`), and `ClassicPuyoRng` keeps `m_pool` and `m_index` private (`RNG/ClassicPuyoRng.h:12-14`).
- `m_fieldNormal`, `m_fieldFever`, `m_fieldTemp` are private, but `m_activeField` is a public pointer to whichever is active; the inactive one needs access trickery.

Options for RNG positions, cheapest first:

1. Compare **consequences** instead of positions: the colours in the `p|` messages (and the next-list via `m_nextPuyo` if exposed), the garbage drop columns and the fever chain fields. A diverged RNG shows up within a few pieces. No source change.
2. Compile the shim's translation unit with `#define private public` before including `Player.h` (technically undefined behaviour, works in practice with GCC/Clang since layout is unchanged), then read `m_nextList`, `m_calledRandomFeverChain` and derive indexes. A cheap probe is to draw one value from a copy of the RNG object, but note the RNG objects are heap pointers with no copy constructor, so reading `ClassicPuyoRng::m_index` this way is the practical route.
3. A 5-line local patch adding `friend struct OracleProbe;` to `Player` and the RNG classes. Cleanest, but it means maintaining a patched vendored copy.

Serialisation: a tiny `dump_state(seat) -> JSON line` function (about 100 lines) emitting the fields above per tick or per placement. The Rust side already has a `Match: Clone + PartialEq + Debug` and a `view()`, so it maps onto the same record.

## 6. How to use it (what the oracle can and cannot prove)

Issue 9 decided that own-piece movement and DAS are a fresh Rust design and only peer-visible behaviour is a Legacy Rule. That shapes the comparisons:

- **Legacy Local seat to Rust Remote seat (strongest, cheapest).** Script buttons for a Legacy HUMAN seat, capture its outbound `p`, `g`/`n`, `l`, `fe`/`fc`, `fo` stream with tick stamps, feed the stream into a Rust Remote Seat, and compare the Rust-re-simulated board, score, garbage counters and fever state against Legacy's own state at each placement and each tick. This tests exactly what every peer re-simulates (issue 3: field evolution, scoring, attack formula, cq/gq/accumulator, garbage placement, fever chains, lose and spawn rules, margin timer, confirm stall).
- **Rust to Legacy ONLINE seat.** Feed Rust-generated messages to a Legacy ONLINE seat via `addMessage` and compare. This checks that Legacy accepts and re-simulates Rust's emitted traffic identically (wire compatibility, ADR 0002).
- **Button-level parity of the own piece is out of scope** and would produce false differences by design.
- **Two-seat attack/offset race.** Drive two Legacy seats (one HUMAN, one fed with a second scripted stream) to exercise garbage offsets, which are the sync-critical part. The same harness covers `Rules::TSU_ONLINE`, `FEVER_ONLINE`, `FEVER15_ONLINE` and `ENDLESSFEVERVS_ONLINE`, the four exact-parity sets from issue 9 (`Game.cpp:343-408`).

Bonus: it also provides the **oracle for the data tables** (24x24 chain bonus, drop patterns, 468 fever chains) and the `legacy_float` module without hand-copied expected values.

### Alternative driver: `.rvs` replays

`Game::loadReplay` (`Game.cpp:1259-1396`) already turns an `.rvs` v3 file into seats with recorded controller edges (`Controller.cpp:93-141`) and tick-stamped messages (`Game.cpp:556-583`), so with the same stubs `playGame()` replays a recorded match. This gives a second way to validate the Rust `ReplayPlayer` against Legacy on any replay, but there is no replay corpus in the repo (issue 3), so generating scenarios from scripted inputs (above) is the practical start.

## 7. Risks and caveats

- **Single instance per process** (`activeGame`, `gRng`, `debugMode`, `useShaders`, `voicePattern*`). Run each scenario in a fresh process (cheap, the binary starts instantly) or strictly serially.
- **Matching setup exactly.** Seed derivation (`m_randomSeedNextList + m_onlineId`, the lowest-id scan, `Player.cpp:232-238`, `Game.cpp:861-871`), the `m_legacyRng` / `m_legacyNuisanceDrop` flags (`Game.h:122-123`, only set by `loadReplay` for v1/v2), and the character (drop pattern and fever damage depend on the chosen character, per issue 3) must be set identically on both sides.
- **State is mutable, non-clonable.** No snapshot or rewind, so every scenario replays from tick 0; fine for tests.
- **Dummy assets hide asset-dependent code.** Nothing found in the exercised paths depends on image or animation content beyond the cosmetic items in section 1, but a full-length Fever or fever-15 run was not tried in the smoke test (only 1500 ticks of Tsu online), so it is unproven that no animation duration gates a fever transition.
- **Floating point.** The Legacy attack formula is `f32`; the oracle's binary should be built with the same default x86-64 SSE settings, no `-ffast-math`. Both sides then use IEEE `f32`/`f64` (matches ADR/issue 9 "standard IEEE `f32`").
- **Upkeep is small.** Legacy is frozen, so the oracle is a one-off asset; upkeep is mostly the scenario generator and comparator on the Rust side.
- **Reproducibility to confirm in the real harness.** The smoke test demonstrated determinism across different clock seeds for one scenario only; the real harness should assert it by running every scenario twice.

## 8. Effort estimate

| Piece | Estimate |
|---|---|
| Null Frontend, `PVS_Client` stub, build (CMake target or `cc` `build.rs`), Linux CI job | 1 day |
| Scenario file format, driver (setup, per-tick input and message injection, outbound capture), JSON state dump (with the `private` access trick) | 1 to 1.5 days |
| Rust-side trace reader and comparator, first Tsu 2-seat scenarios, debug divergences in setup | 1 to 1.5 days |
| Fever rule sets, garbage-race scenarios, scenario generator (random buttons and random remote streams), CI wiring and nightly job | 1 to 2 days |
| **Total first useful version** | **about 3 to 5 days** |

The first day pays off quickly: the smoke test already shows the C++ side works with about 100 lines of stubs, so the risk is concentrated in the Rust-side comparator and in aligning setups, not in getting Puyolib to run.

## Not worth doing

- A pixel-level or render-level comparison (needs a real renderer, no value for parity).
- Driving `Game::loop()` (wall-clock accumulator, `Game.cpp:786-846`) rather than `playGame()`.
- Using `cxx` (virtual-heavy `Frontend`, flat C ABI is simpler).
- Comparing own-piece button movement tick by tick (not a goal, per issue 9).
- Linking the real `PVS_ENet` (needs ENet; the 8-symbol stub is enough).

## Source index

- `Puyolib/Frontend.h`, `Puyolib/global.h`, `Puyolib/global.cpp`
- `Puyolib/Game.h`, `Puyolib/Game.cpp` (`initGame:295`, `setRules:343`, `playGame:420`, `loop:786`, `resetPlayers:853`, `loadReplay:1259`)
- `Puyolib/Player.h`, `Puyolib/Player.cpp` (`reset:200`, `initValues:~258`, `play:583`, `bindPlayer:2303`, `addMessage:2387`, `confirmGarbage:~2415`)
- `Puyolib/Field.cpp` (`p` send/receive `674-753`, garbage send `1507-1530`, `getFieldString:1615`)
- `Puyolib/MovePuyo.cpp` (`m|` and `q|` send/receive), `Puyolib/Controller.cpp` (`setState:22`)
- `Puyolib/AssetManager.cpp`, `Puyolib/AssetBundle.cpp`, `Puyolib/Animation.cpp`, `Puyolib/CMakeLists.txt`
- `PVS_ENet/PVS_Client.h`, `PVS_ENet/PVS_Channel.h`
- `Client/gamemanager.cpp` (`createGame:157`, `addMessage` calls `475`, `536`), `Client/gamewidgetgl.cpp:294-330`
- `ClientNG/Scenes/Game/InGame.cpp:43,70,88`
