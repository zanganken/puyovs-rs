# Upcoming-pair randomizers: Puyo Puyo Tsu vs Puyo Puyo!! 20th Anniversary

Research for [issue 27](https://github.com/zanganken/puyovs-rs/issues/27), 2026-12-14. Question: which upcoming-pair (next-list) randomizer should puyovs-rs implement, the Puyo Puyo Tsu one that Legacy puyovs calls "classic" or the Puyo Puyo!! 20th Anniversary one documented on Puyo Nexus? Primary sources: `puyonexus/puyovs` at commit `13b628cbd8b65126743c165ed37dbb26929f4f39` (GPL-3.0; paths relative to that repo, usually `Puyolib/`), two Puyo Nexus wiki pages, and the ports in `tools/rng_compare.py`. Nothing in puyovs was modified.

## Short answer

- The two are statistically close. 20th is slightly smoother (fewer long colour droughts, fewer 16-puyo windows missing a colour) and has slightly fewer same-colour pairs. Tsu sits between 20th and an independent-uniform baseline on most metrics (not on 5-colour same-colour pairs, see tables).
- The practical difference is colour choice. The 20th generator picks a random colour subset per game, so 3 and 4 colours often include both blue and purple (30% and 60% of games). puyovs "classic" always uses fixed R,Y,G,B,P order, so 3 colours is RYG and 4 is RYGB: blue and purple never appear together below 5 colours.
- 5 colours always contains both blue and purple under every generator. If blue/purple confusability matters, that needs a visual fix (shapes or a colour-blind palette), not a randomizer choice.
- Fixed colours can be combined with the 20th shuffle ("20th-fixed" below). Balance is identical to 20th.
- Caveat: all numbers come from ports in `tools/rng_compare.py`, not from the original games, and neither port is verified against captured game sequences.

## 1. Sources

1. Puyo Nexus, "Puyo Puyo Tsu/Random Number Generator", oldid=5926: https://puyonexus.com/wiki/Puyo_Puyo_Tsu/Random_Number_Generator (read via `index.php?title=...&oldid=5926&action=raw`). Covers only the RNG step, not pool construction.
2. Puyo Nexus, "Puyo Puyo!! 20th Anniversary/Upcoming Pair Randomizer", oldid=200816: https://puyonexus.com/wiki/Puyo_Puyo!!_20th_Anniversary/Upcoming_Pair_Randomizer (same access method). Reverse engineered from the NDS ROM by the page author.
3. puyovs source (https://github.com/puyonexus/puyovs), all under `Puyolib/` (line numbers as of the commit above):
   - `RNG/ClassicRng.h`, `RNG/ClassicRng.cpp`, `RNG/ClassicPool.cpp`, `RNG/ClassicPuyoRng.cpp`, `RNG/LegacyPuyoRng.cpp`, `RNG/PuyoRng.cpp`
   - `Player.cpp`, `Game.cpp`, `RuleSet/RuleSet.cpp`, `Menu.cpp`
4. `tools/rng_compare.py` in this repo (measurement script, ports of 2 and 3).

## 2. How each generator works

### Tsu ("classic" in puyovs)

RNG step, per source 1 ("RNG implementation" section): d0 = old + d0; d0 += stack pointer; rotl 5; d0 += old; d0 += 1; store and return. Boot default value 0x35879DE2. The page's own sample code uses SP 0x00FF7FE8 and comments that "0x00FF7FF4 most likely [is] the sp at generation", so the SP values are the page's guess, not a measurement. puyovs encodes them as constants (`RNG/ClassicRng.h:5-8`; step at `RNG/ClassicRng.cpp:3-12`).

Pool construction is not documented on the wiki page. The only evidence for it is the puyovs code (`RNG/ClassicPool.cpp`). The sample-code comment in source 1 gives d0 inputs: 4 for colour-set shuffling (matches puyovs `ClassicPool.cpp:17`), and for pool randomization "the previous RNG value masked with 0xFFFF00FF, ... initialized to 0x4AD00000". puyovs initialises it to 0x23640000 (`ClassicPool.cpp:29`). These differ, so either the page's initial value is for a different game version or one of the two is wrong. This note does not resolve which.

Whether puyovs "classic" is a faithful Tsu port cannot be confirmed from the sources: source 1 does not describe pool construction. Treat "faithful Tsu port" as the puyovs authors' claim, only partly supported by the wiki (RNG step, d0 = 4, SP guesses).

### 20th Anniversary

All from source 2 unless noted.

- LCG: `seed = seed * 0x5d588b65 + 0x00269ec3`; output `((seed >> 16) * modulo) >> 16`. Initial seed is a uint16, so 65536 possible games.
- Colormap: start with "RGBYP", pop a random element 5 times (moduli 5,4,3,2,1). N-colour games use the first N of the resulting order.
- Pools: three 256-entry pools (3, 4, 5 colours), filled `i % n`, then shuffled in 3 passes. Row length 16, 32, 64; for each pair of adjacent rows, size/2 swaps, each swapping one random element of row r with one random element of row r+1. Swap counts 15*8 + 7*16 + 3*32 = 328 per pool; 1973 RNG calls total.
- RNG state carries from colormap into the 3-colour pool, then the 4-colour, then the 5-colour pool.
- Afterwards the first 4 entries (2 pairs) of the 4- and 5-colour pools are overwritten from the 3-colour pool, so the first 2 pairs use only 3 colours.
- Not described by the page: the alternate shuffle branch at 0x0216FB74 (`>= 0x8000`, "appears to be unused for Tsuu"), whether players share a sequence, and what happens past 256 puyos.
- The page's lead sentence says the algorithm "has been carried forward in nearly every Puyo game since release, including Puyo Puyo Champions". That is the page's claim; no evidence is given on the page.

## 3. puyovs specifics and quirks

Selection: `makePuyoRng` returns `ClassicPuyoRng` for "classic" and `LegacyPuyoRng` for "legacy" (`RNG/PuyoRng.cpp:5-12`). `Player::setRandomSeed` picks "legacy" when `m_legacyRng` is set, else "classic" (`Player.cpp:525-529`).

Classic (`RNG/ClassicPool.cpp`, `RNG/ClassicPuyoRng.cpp`):

- Colour-set shuffle loop calls the RNG 5 times and discards the results (`ClassicPool.cpp:15-19`). The colour set `{Red, Yellow, Green, Blue, Purple}` (`:7-13`) is never permuted, so colours are fixed: 3 = RYG, 4 = RYGB, 5 = RYGBP. The calls still advance the RNG state.
- Pools are filled `colorSet[i % (c + 3)]` for c = 0..2 (`:21-26`).
- Shuffle is a full-array swap: for i from 255 down to 0, step RNG, `x = v & 0xff`, swap `pool[i]` with `pool[x]`, then `v &= 0xffff00ff` (`:30-35`). This differs structurally from the 20th row-neighbour shuffle.
- The first shuffle pass is labelled "(3 color)" but shuffles `m_pool[1]`, the 4-colour pool (`:28-35`). The second pass is labelled "(5 color)" but shuffles `m_pool[0]` and `m_pool[2]` (3- and 5-colour) with the same swap indices (`:37-46`). Before it, `v |= 0xffff` (`:37`). So the 3- and 5-colour pools get identical permutation patterns, and the 4-colour pool has its own pass.
- Opening clobber: pool[1] and pool[2] entries 0-3 are copied from pool[0]; pool[2] entries 4-7 are also copied (`:48-56`). So in 5 colours the first 4 pairs come from the 3-colour pool; in 4 colours the first 2.
- Draw: `m_pool[0|1|2][(m_index++) & 0xFF]` for 3 / 4 (and any other) / 5 colours (`ClassicPuyoRng.cpp:10-20`). Index wraps at 256 puyos, so the sequence repeats every 128 pairs.
- Seed is passed as a `uint32_t` to `ClassicRng`; no 16-bit limit in this code. Actual seed ranges: `Game.cpp:306` `getRandom(100000)`; `Game.cpp:857` `getRandom(10000)` when CPU players are used; menu proposals `Menu.cpp:116` `getRandom(1000000)`.
- Players share the sequence: all players are seeded from the same `m_randomSeedNextList` (`Player.cpp:374`; `Game.cpp:857-872`, lowest online id's proposed seed for online games). Each player has their own index, so they see the same list as long as they draw it identically.
- Inference from code, not stated by any source: `Player::initNextList` draws the first two pairs with `addNewColorPair(3)` (`Player.cpp:378-379`) and the third with `m_colors` (`:381`). Because the index is a single counter shared across pools, the first two pairs already come from the 3-colour pool, so the clobber of entries 0-3 is redundant in puyovs; only entries 4-7 of the 5-colour pool (the clobber at `ClassicPool.cpp:54-56`) change what is drawn. The measurement script ignores this and reads each pool from index 0.
- Draw-pattern rerolls (`m_useDropPattern`, `Player.cpp:1735-1739`) and `checkAllClearStart` (`:386-412`) consume extra RNG output, which shifts the index.

Legacy (`RNG/LegacyPuyoRng.cpp`, `Player.cpp:1722-1770`):

- Mersenne Twister, `init_genrand(seed)`, colour = `int(random() * colors)` mapped 0..4 to Red, Green, Blue, Yellow, Purple (`LegacyPuyoRng.cpp:13-27`). Different colour order from classic.
- On top, `addNewColorPair` applies a TGM-style reroll when `m_legacyRng`: if a colour is among the first 4 entries of the next list, re-draw once (`Player.cpp:1727-1731`, `TGMR` at `:1757-1770`).
- Used by all Fever rulesets (`RuleSet/RuleSet.cpp:565, 758, 949, 1332, 1594, 1821`, each `onSetGame` sets `m_legacyRng = true`) and for replays with version < 3 (`Game.cpp:1278-1290`; version 3 "introduces the pp2 randomizer", per the code comment).

puyovs has no 20th Anniversary generator (checked: `RNG/` contains only Classic, Legacy and MersenneTwister).

## 4. Measurement

Script: `tools/rng_compare.py`. It is stdlib-only Python and ports:

- `tsu`: puyovs `ClassicRng` + `ClassicPool` including the no-op colour-set shuffle, the pool-1 / shared pool-0+2 shuffle and the opening clobber. SP values are the guessed ones.
- `20th`: the wiki algorithm (oldid=200816), random colormap.
- `20th-fixed`: same RNG consumption and pool shuffle as 20th (it still makes the 5 colormap calls) but ignores the result and uses fixed R,Y,G,B,P, like puyovs Tsu. Motivation: a player who struggles to tell blue from purple.
- `uniform`: independent uniform draws (Python `random.Random(seed)`) as baseline.

Each generator is measured over one 256-puyo cycle (128 pairs) for every 16-bit seed 0..65535, in 3, 4 and 5 colours, read from index 0. For `20th`, balance metrics are computed after relabelling the colours actually present, so a random colormap does not affect them. Metrics: same-colour pairs; longest drought (most consecutive puyos without some colour); longest same-colour run; 16-puyo sliding-window spread (max minus min colour count) and share of windows missing a colour (16 puyos = 8 pairs); share of games containing both blue and purple.

Run: `python3 tools/rng_compare.py [--seeds N]` (about 1 minute on 12 cores; uses `multiprocessing.Pool`). Includes sanity asserts on colour sets and the opening clobber.

Results below are the actual output of a full run on 2026-12-14, 65536 seeds. They come from the ports, not the original games.

### 3 colours

| metric | tsu | 20th | 20th-fixed | uniform |
|---|---:|---:|---:|---:|
| same-colour pairs % | 33.0 | 32.6 | 32.6 | 33.3 |
| longest drought, median | 14 | 13 | 13 | 14 |
| longest drought, 99th pct | 23 | 22 | 22 | 24 |
| longest same-colour run, median | 5 | 5 | 5 | 6 |
| 16-puyo window spread (max-min) | 3.77 | 3.70 | 3.70 | 3.89 |
| 16-puyo windows missing a colour % | 0.36 | 0.30 | 0.30 | 0.46 |
| games with blue AND purple % | 0 | 30 | 0 | 0 |
| expected same-colour pairs % (1/n) | 33.3 | 33.3 | 33.3 | 33.3 |

### 4 colours

| metric | tsu | 20th | 20th-fixed | uniform |
|---|---:|---:|---:|---:|
| same-colour pairs % | 24.9 | 24.4 | 24.4 | 25.0 |
| longest drought, median | 19 | 19 | 19 | 20 |
| longest drought, 99th pct | 32 | 31 | 31 | 34 |
| longest same-colour run, median | 5 | 4 | 4 | 5 |
| 16-puyo window spread (max-min) | 3.97 | 3.89 | 3.89 | 4.09 |
| 16-puyo windows missing a colour % | 3.45 | 3.03 | 3.03 | 4.00 |
| games with blue AND purple % | 0 | 60 | 0 | 0 |
| expected same-colour pairs % (1/n) | 25.0 | 25.0 | 25.0 | 25.0 |

### 5 colours

| metric | tsu | 20th | 20th-fixed | uniform |
|---|---:|---:|---:|---:|
| same-colour pairs % | 20.1 | 19.6 | 19.6 | 20.0 |
| longest drought, median | 25 | 24 | 24 | 26 |
| longest drought, 99th pct | 41 | 39 | 39 | 44 |
| longest same-colour run, median | 4 | 4 | 4 | 4 |
| 16-puyo window spread (max-min) | 4.00 | 3.91 | 3.91 | 4.10 |
| 16-puyo windows missing a colour % | 12.52 | 11.34 | 11.34 | 13.80 |
| games with blue AND purple % | 100 | 100 | 100 | 100 |
| expected same-colour pairs % (1/n) | 20.0 | 20.0 | 20.0 | 20.0 |

## 5. Conclusions

What the data supports:

- Balance differences between Tsu and 20th are small. 20th is consistently a little smoother (spread, droughts, windows missing a colour) and has slightly fewer same-colour pairs than 1/n. Tsu is between 20th and uniform on those metrics, except 5-colour same-colour pairs (Tsu 20.1, uniform 20.0, 20th 19.6), where it is marginally above uniform.
- An earlier hypothesis, that 20th's neighbour-row shuffle keeps sequences strongly locally balanced, is not supported: 328 swaps per pool mix almost fully, and 20th lands only a little closer to a perfectly even spread than uniform does.
- `20th-fixed` equals `20th` on every balance metric (as it must, since the colour labels are a relabelling), and equals `tsu` on blue+purple (0% in 3 and 4 colours).
- Practical difference is colour selection: fixed colours avoid blue+purple together in 3 and 4 colours. 5 colours always has both under any generator, so it needs shapes or a colour-blind palette.
- So the choice is mostly about fidelity and features (16-bit seeds and 65536 games vs a 32-bit seed, the colour policy), not play balance. If the goal is just "smooth, no blue+purple in 3-4 colours", 20th-fixed is available at no balance cost.

## 6. Open questions and caveats

- The Tsu port depends on guessed stack-pointer values (source 1 says 0x00FF7FF4 is "most likely"; puyovs uses it for generation and 0x00FF7FE8 for the colour swap). The page and puyovs also disagree on the pool-shuffle initial d0 (0x4AD00000 vs 0x23640000). Pool construction for Tsu is not documented on the wiki at all.
- The 20th port is from the wiki spec (source 2), not the ROM. The alternate shuffle branch at 0x0216FB74 is not modelled.
- Neither port has been checked against captured sequences from the real games. A comparison against recorded openings (the 20th page's own seed search tool could generate candidates) would settle fidelity.
- Unknown from sources: whether the original games share the sequence between players, what happens past 256 puyos (puyovs classic wraps at 256), and whether the Champions claim holds.
- The measurement covers one 256-puyo cycle read from index 0, not puyovs' real draw order (first two pairs from the 3-colour pool, rerolls) and not early-game-only behaviour; no first-N-pairs analysis was done.
- "Drought" and window metrics describe sequence balance, not playability or chain-building outcomes.
