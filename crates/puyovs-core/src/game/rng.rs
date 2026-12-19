//! The classic Puyo Puyo Tsu pool randomizer, the Tsu Rule Set's piece
//! source (`Puyolib/RNG/ClassicRng.cpp`, `ClassicPool.cpp`,
//! `ClassicPuyoRng.cpp`). Integer-only and seeded from the `MatchSetup`.

use super::Color;

const SP_COLORSWAP: u32 = 0x00FF_7FE8;
const SP_GENERATION: u32 = 0x00FF_7FF4;

/// `ClassicRng`: one 32-bit state stepped with a per-call `sp` constant.
struct ClassicRng(u32);

impl ClassicRng {
    fn next(&mut self, d0: &mut u32, sp: u32) {
        let old = self.0;
        let mut v = self.0.wrapping_add(*d0).wrapping_add(sp);
        v = v.rotate_left(5);
        v = v.wrapping_add(old).wrapping_add(1);
        self.0 = v;
        *d0 = v;
    }
}

/// Three 256-entry colour pools (3, 4 and 5 colours) read with one shared
/// index, as `ClassicPuyoRng` does.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ClassicPuyoRng {
    pool: [[Color; 256]; 3],
    index: u8,
}

impl std::fmt::Debug for ClassicPuyoRng {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClassicPuyoRng")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl ClassicPuyoRng {
    pub(crate) fn new(seed: u32) -> Self {
        const SET: [Color; 5] = [
            Color::Red,
            Color::Yellow,
            Color::Green,
            Color::Blue,
            Color::Purple,
        ];
        let mut rng = ClassicRng(seed);
        // Legacy's "shuffle the colour set" only advances the state.
        for _ in 0..5 {
            let mut v = 4;
            rng.next(&mut v, SP_COLORSWAP);
        }
        let mut pool = [[Color::Red; 256]; 3];
        for (c, row) in pool.iter_mut().enumerate() {
            for (i, cell) in row.iter_mut().enumerate() {
                *cell = SET[i % (c + 3)];
            }
        }
        let mut v: u32 = 0x2364_0000;
        for i in (0..256).rev() {
            rng.next(&mut v, SP_GENERATION);
            let x = (v & 0xff) as usize;
            pool[1].swap(i, x);
            v &= 0xffff_00ff;
        }
        v |= 0xffff;
        for i in (0..256).rev() {
            rng.next(&mut v, SP_GENERATION);
            let x = (v & 0xff) as usize;
            pool[0].swap(i, x);
            pool[2].swap(i, x);
            v &= 0xffff_00ff;
        }
        for i in 0..4 {
            pool[1][i] = pool[0][i];
            pool[2][i] = pool[0][i];
        }
        for i in 4..8 {
            pool[2][i] = pool[0][i];
        }
        Self { pool, index: 0 }
    }

    /// `ClassicPuyoRng::next(colors)`: 3 and 5 pick their pools, anything
    /// else reads the 4-colour pool.
    pub(crate) fn next(&mut self, colors: u8) -> Color {
        let pool = match colors {
            3 => 0,
            5 => 2,
            _ => 1,
        };
        let c = self.pool[pool][usize::from(self.index)];
        self.index = self.index.wrapping_add(1);
        c
    }
}
