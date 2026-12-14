#!/usr/bin/env python3
"""Compare upcoming-pair generators: puyovs "classic" (Puyo Puyo Tsu) vs
Puyo Puyo!! 20th Anniversary, plus an independent-uniform baseline.

Ports:
  - Tsu: puyovs Puyolib/RNG/ClassicRng.cpp + ClassicPool.cpp (faithful, incl.
    the no-op colour-set shuffle and the 4/5-colour opening clobber).
  - 20th: puyonexus.com/wiki/Puyo_Puyo!!_20th_Anniversary/Upcoming_Pair_Randomizer
    (oldid=200816). "20th-fixed" keeps the 5 colormap RNG calls (so the pool
    shuffle is unchanged) but ignores the result and uses the fixed order
    R Y G B P, like puyovs Tsu: 3 colours = RYG, 4 = RYGB (no purple).

Every generator is measured over one full 256-puyo cycle (128 pairs) for
each of the 65536 16-bit seeds, in 3, 4 and 5 colours.

Usage: python3 tools/rng_compare.py [--seeds N]
"""

import argparse
import random
from multiprocessing import Pool

M32 = 0xFFFFFFFF
FIXED = "RYGBP"  # puyovs ClassicPool colorSet order
LEN = 256
WIN = 16  # 8 pairs: roughly what you see/plan across a few turns


# --- Puyo Puyo Tsu (puyovs classic) -------------------------------------

SP_COLORSWAP = 0x00FF7FE8
SP_GENERATION = 0x00FF7FF4


def tsu_pools(seed):
    m = seed & M32

    def nxt(d0, sp):
        nonlocal m
        t = m
        m = (m + d0 + sp) & M32
        m = ((m << 5) | (m >> 27)) & M32
        m = (m + t + 1) & M32
        return m

    for _ in range(5):  # "shuffle the colour set": result discarded in puyovs
        nxt(4, SP_COLORSWAP)

    p = [[i % (c + 3) for i in range(LEN)] for c in range(3)]  # 3, 4, 5 colours

    v = 0x23640000
    for i in range(0xFF, -1, -1):
        v = nxt(v, SP_GENERATION)
        x = v & 0xFF
        p[1][i], p[1][x] = p[1][x], p[1][i]
        v &= 0xFFFF00FF

    v |= 0xFFFF
    for i in range(0xFF, -1, -1):
        v = nxt(v, SP_GENERATION)
        x = v & 0xFF
        p[0][i], p[0][x] = p[0][x], p[0][i]
        p[2][i], p[2][x] = p[2][x], p[2][i]
        v &= 0xFFFF00FF

    p[1][0:4] = p[0][0:4]
    p[2][0:4] = p[0][0:4]
    p[2][4:8] = p[0][4:8]

    return {3: "".join(FIXED[c] for c in p[0]),
            4: "".join(FIXED[c] for c in p[1]),
            5: "".join(FIXED[c] for c in p[2])}


# --- Puyo Puyo!! 20th Anniversary ---------------------------------------

def _rand(seed, modulo):
    seed = (seed * 0x5D588B65 + 0x00269EC3) & M32
    return seed, ((seed >> 16) * modulo) >> 16


def _shuffle(seed, n):
    p = [i % n for i in range(LEN)]
    for size in (16, 32, 64):
        for row in range(LEN // size - 1):
            for _ in range(size >> 1):
                seed, a = _rand(seed, size)
                seed, b = _rand(seed, size)
                a += row * size
                b += (row + 1) * size
                p[a], p[b] = p[b], p[a]
    return seed, p


def p20_pools(seed16, fixed_colors):
    seed = seed16
    colors, cmap = list("RGBYP"), ""
    for left in (5, 4, 3, 2, 1):
        seed, i = _rand(seed, left)
        cmap += colors.pop(i)
    if fixed_colors:
        cmap = FIXED
    pools = {}
    for n in (3, 4, 5):
        seed, pools[n] = _shuffle(seed, n)
    pools[4][:4] = pools[3][:4]
    pools[5][:4] = pools[3][:4]
    return {n: "".join(cmap[c] for c in p) for n, p in pools.items()}


# --- Baseline -------------------------------------------------------------

def uniform_pools(seed):
    r = random.Random(seed)
    return {n: "".join(r.choice(FIXED[:n]) for _ in range(LEN)) for n in (3, 4, 5)}


GENERATORS = {
    "tsu": tsu_pools,
    "20th": lambda s: p20_pools(s, False),
    "20th-fixed": lambda s: p20_pools(s, True),
    "uniform": uniform_pools,
}


# --- Metrics --------------------------------------------------------------

def metrics(seq):
    used = sorted(set(seq))
    doubles = sum(seq[2 * k] == seq[2 * k + 1] for k in range(LEN // 2))

    # Longest drought: most consecutive puyos without some colour.
    drought = 0
    for c in used:
        gap = 0
        for x in seq:
            gap = 0 if x == c else gap + 1
            drought = max(drought, gap)

    # Longest run of consecutive same-colour puyos.
    run = best = 1
    for a, b in zip(seq, seq[1:]):
        run = run + 1 if a == b else 1
        best = max(best, run)

    # Sliding 16-puyo windows: spread (max-min colour count) and
    # windows where a colour is missing entirely.
    spread = missing = 0
    windows = LEN - WIN + 1
    for s in range(windows):
        w = seq[s:s + WIN]
        counts = [w.count(c) for c in used]
        spread += max(counts) - min(counts)
        missing += min(counts) == 0

    return {
        "doubles": doubles,
        "drought": drought,
        "run": best,
        "spread": spread / windows,
        "missing": missing / windows,
        "bp": ("B" in seq and "P" in seq),
        "colors": "".join(used),
    }


def run_seed(args):
    name, seed = args
    pools = GENERATORS[name](seed)
    out = {}
    for n, seq in pools.items():
        # For random-colormap generators, measure balance against the colours
        # actually in play, not the fixed RYGBP names.
        if name == "20th":
            remap = {c: FIXED[i] for i, c in enumerate(sorted(set(seq), key=seq.index))}
            m = metrics("".join(remap[c] for c in seq))
            m["bp"] = "B" in seq and "P" in seq
            m["colors"] = "".join(sorted(set(seq)))
        else:
            m = metrics(seq)
        out[n] = m
    return out


def pct(values, q):
    v = sorted(values)
    return v[min(len(v) - 1, int(q * len(v)))]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seeds", type=int, default=0x10000)
    args = ap.parse_args()

    # Sanity checks against known properties.
    t = tsu_pools(0)
    assert set(t[3]) == set("RYG") and set(t[4]) == set("RYGB")
    assert t[4][:4] == t[3][:4] and t[5][:8] == t[3][:8]
    f = p20_pools(0, True)
    assert set(f[4]) == set("RYGB") and f[5][:4] == f[3][:4]
    for g in (t, f):
        for n in (3, 4, 5):
            assert len(set(g[n])) == n

    seeds = range(args.seeds)
    with Pool() as pool:
        results = {name: pool.map(run_seed, [(name, s) for s in seeds], chunksize=256)
                   for name in GENERATORS}

    rows = [
        ("same-colour pairs %", lambda ms: 100 * sum(m["doubles"] for m in ms) / (len(ms) * LEN // 2), "{:.1f}"),
        ("longest drought, median", lambda ms: pct([m["drought"] for m in ms], 0.5), "{}"),
        ("longest drought, 99th pct", lambda ms: pct([m["drought"] for m in ms], 0.99), "{}"),
        ("longest same-colour run, median", lambda ms: pct([m["run"] for m in ms], 0.5), "{}"),
        ("16-puyo window spread (max-min)", lambda ms: sum(m["spread"] for m in ms) / len(ms), "{:.2f}"),
        ("16-puyo windows missing a colour %", lambda ms: 100 * sum(m["missing"] for m in ms) / len(ms), "{:.2f}"),
        ("games with blue AND purple %", lambda ms: 100 * sum(m["bp"] for m in ms) / len(ms), "{:.0f}"),
    ]

    names = list(GENERATORS)
    print(f"{args.seeds} seeds, 256 puyos (128 pairs) per game\n")
    for n in (3, 4, 5):
        print(f"## {n} colours")
        print(f"| metric | " + " | ".join(names) + " |")
        print("|---|" + "---:|" * len(names))
        for label, fn, fmt in rows:
            vals = [fmt.format(fn([r[n] for r in results[name]])) for name in names]
            print(f"| {label} | " + " | ".join(vals) + " |")
        print(f"| expected same-colour pairs % (1/n) | " + " | ".join([f"{100 / n:.1f}"] * len(names)) + " |")
        print()


if __name__ == "__main__":
    main()
