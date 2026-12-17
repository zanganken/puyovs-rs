# Task 26: does Build 31's Fever attack diverge from SSE maths?

Ticket: [Test whether Build 31's Fever attack diverges from SSE maths for feverPower 192](https://github.com/zanganken/puyovs-rs/issues/26).

**Answer: yes.** For every `feverPower` that isn't a multiple of 100 that was tried, Build 31 sometimes computes `m_eq` 1 lower than the Legacy Source's `f32` chain. Rust gets Build 31's result by evaluating the formula in `f64`. The live check (step 2 of the ticket) was skipped, because the static check settles it (see "Residual risk").

## Static check (Build 31 `PuyoVS.exe`, base `0x400000`)

`Player::destroyPuyos`, `0x480ffa`–`0x481083`:

```
fld1 / fld DWORD [ecx+0x24]      ; P = 1.0, or feverPower as a stored f32 (pct/100.0f)
fld DWORD [0x622ae8]             ; 3.0f, or fild (max(2,div)+1)  -> D
fild q                           ; q = currentScore / targetPoint (integer idiv)
fmulp st(2),st                   ; q*P
fxch ; fmul DWORD [0x622ae8]     ; *3.0
fdivrp st(1),st                  ; /D
fldcw (RC=truncate) ; fistp ; fldcw
```

Nothing is stored to memory between `fild q` and `fistp`, so the whole chain runs at the x87 precision control (PC) in force at the time.

What sets the PC:

- `0x4012ab` in the CRT startup calls `0x465310` (`fninit; ret`), MinGW's `_fpreset` from `CRT_fp10`. So the main thread runs at **64-bit** mantissa precision. The only other call is in the SIGFPE handler (`0x464cb2`).
- Windows starts other threads at **53-bit** (`0x27F`).
- Every other `fldcw` in the image (about 20 sites) is the save / set RC=`0xc` / restore pattern for truncation. None changes the precision.
- The imports have no `_controlfp`, `_control87` or `_fpreset` from `msvcrt`. Rendering goes through `QtOpenGL4` and `OPENGL32`, with no Direct3D, and Direct3D 9 is the usual culprit for forcing 24-bit.

## Model (`eq.c`, `chk.c`)

The model computes `trunc(q * P * 3 / D)` with `P = (float)pct / 100.0f` three ways: the `f32` chain (the Legacy Source on SSE), `double` (x87 at 53-bit PC) and `long double` (x87 at 64-bit PC). It covers `q` 1..2000, `D` 3..11 and `pct` 1..1000:

- 53-bit and 64-bit give **identical** results in all 18M cases, so it doesn't matter which PC Build 31 runs at.
- They differ from `f32` in 97,710 cases across 482 of the 1,000 `pct` values (`eq-all.txt`). x87 is always **lower by 1**, never higher.
- Multiples of 100 (100, 200, …, 1000) never differ, so the corpus (all `feverPower` 100) and the Tsu path (P = 1) are unaffected.
- For `feverPower` 192 there are 43 differences in 1,800 cases with q ≤ 200 (`eq-192.txt`). The first is q = 25, D = 3, where x87 gives 47 and `f32` gives 48.
- Computing P itself in x87 and storing it to `f32` gives the same float as `pct/100.0f` for every pct from 1 to 1000, so double rounding never changes P.

## Side finding: Mersenne Twister draws (`mt.c`, `mt2.c`)

`genrand_real1` (`0x4b9d80`: `fild QWORD y; fmul QWORD [1/(2^32-1)]; ret`) returns its result in `st0`, and all three callers (`0x4843c5`, `0x494b38`, `0x4c3186`) multiply by `n` and `fistp` with no store in between. At 64-bit PC this matches the closed form below, checked exhaustively near every integer boundary for n ≤ 64:

```
idx = floor(y*n / (2^32-1)) - (y > 0 && y*n % (2^32-1) == 0 ? 1 : 0)
```

The Legacy Source in `f64` gives plain `floor(y*n / (2^32-1))`, which is `n`, out of range, at y = 2^32−1. The one exception for n ≤ 64 is n = 51, y = 2610666395, where it gives 30 instead of 31. The two differ only when `y*n` is an exact multiple of 2^32−1, about (n+1) in 2^32 draws. At 53-bit PC Build 31 would match the Legacy Source, so this rule assumes the game logic runs on the main thread.

## Residual risk

- A third-party OpenGL driver or injected DLL that forces 24-bit PC would make Build 31 match `f32`. Nothing in the image does that. The first Fever custom-room replay recorded with a `feverPower` that isn't a multiple of 100 confirms the Fever result either way.
- The MT rule depends on the game logic running on the main thread (64-bit PC). This wasn't checked statically.
- The live check was not run, so no replays were recorded.

## Reproduce

```
gcc -O0 -o eq eq.c && ./eq 2000 1 1000   # per-pct difference counts
gcc -O0 -o chk chk.c && ./chk            # PC53 == PC64, sign of differences, P double rounding
gcc -O0 -o mt mt.c && ./mt               # MT differing (n, y)
gcc -O0 -o mt2 mt2.c && ./mt2            # closed-form check for both modes
```

x86-64 Linux, where `long double` is x87 80-bit at 64-bit PC and `double` is SSE2. Build with `-O0` so the `volatile` stores round at every step.
