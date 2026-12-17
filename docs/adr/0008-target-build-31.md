# Target Build 31, with the open-source v32 as the reference

Players on the live server (bayoen.fr) run Build 31, a closed-source client, not the open-source version 32 in puyonexus/puyovs. The Rust Client therefore claims version 31 on the wire (`PVSL0031`-style channel names, `new|31|` and `getrankedcount|31`) and matches Build 31's behaviour. The server's ranked queue never pairs 31 with 32, so a Rust Client claiming 32 would have almost nobody to play.

We can't read Build 31's code, so the open-source v32 (the **Legacy Source**) is the reference: we read it, and run its Puyolib headless as the test oracle, wherever a comparison found the two equal ([How does Build 31 differ from the open-source v32?](https://github.com/zanganken/puyovs-rs/issues/18)). The known differences are handled outside Puyolib: the `update|` message uses Build 31's field order (`character|rematching|seed|wins`, seed read only when rematching is 1) as the codec's only format, and the server list comes from Build 31's `servers.txt`. When the v32 oracle and a recorded replay disagree, the replay wins, and the disagreement is investigated as a possible unknown Build 31 difference.

The version is one constant. If the community moves to a newer build, switching is a new decision, not a setting.

## Considered Options

- **Claim version 32**: matches the code we can read exactly, but leaves Rust Client players alone in their own lobby and ranked queue.
- **A setting for 31 or 32**: splits a small community, and every difference has to be built and tested twice.

## Consequences

- Build 31 is a 32-bit x87 build that keeps intermediates in 80-bit registers ([Test whether Build 31's Fever attack diverges from SSE maths for feverPower 192](https://github.com/zanganken/puyovs-rs/issues/26)). Two Legacy Rules emulate this, and the v32 oracle disagrees with both:
  - **Fever attack**: `m_eq` is computed in `f64`, not as the Legacy Source's `f32` chain. For `feverPower` values that aren't a multiple of 100, it sometimes comes out 1 lower. Multiples of 100, including every corpus replay, are unaffected.
  - **Mersenne Twister draw**: `getRandom(n)` is `floor(y·n / (2³²−1))`, minus 1 when `y > 0` and the division is exact. This happens about once in a billion draws, and it also keeps `y = 2³²−1` in range.
