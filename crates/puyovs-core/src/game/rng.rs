//! The piece sources: the classic Puyo Puyo Tsu pool randomizer for the Tsu
//! Rule Set (`Puyolib/RNG/ClassicRng.cpp`, `ClassicPool.cpp`,
//! `ClassicPuyoRng.cpp`) and the Mersenne Twister for the Fever Rule Sets
//! (`RNG/MersenneTwister.cpp`, `LegacyPuyoRng.cpp`), plus the garbage
//! columns. Integer-only and seeded from the `MatchSetup`.

use super::Color;
use crate::legacy_float;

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
///
/// Legacy Rule `tsu-piece-rng`: in Tsu every Seat's pieces come from the
/// classic Puyo Puyo Tsu pools, shuffled from the Match seed alone, so all
/// Seats get the same pieces. The opening is two 3-colour pairs, then the
/// Seat's colours, and four of one colour stand (no redraw).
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

/// MT19937 (`RNG/MersenneTwister.cpp`), as Legacy seeds it with
/// `init_genrand`. The Tsu Rule Set draws garbage columns from it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct MersenneTwister {
    mt: Box<[u32; 624]>,
    mti: usize,
}

impl std::fmt::Debug for MersenneTwister {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MersenneTwister")
            .field("mti", &self.mti)
            .finish_non_exhaustive()
    }
}

impl MersenneTwister {
    pub(crate) fn new(seed: u32) -> Self {
        let mut mt = Box::new([0u32; 624]);
        mt[0] = seed;
        for i in 1..624 {
            let prev = mt[i - 1];
            mt[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        Self { mt, mti: 624 }
    }

    /// `genrand_int32`.
    pub(crate) fn next_u32(&mut self) -> u32 {
        const UPPER: u32 = 0x8000_0000;
        const LOWER: u32 = 0x7fff_ffff;
        const MATRIX_A: u32 = 0x9908_b0df;
        let mag = |y: u32| if y & 1 == 0 { 0 } else { MATRIX_A };
        if self.mti >= 624 {
            let mt = &mut self.mt;
            for k in 0..624 {
                let y = (mt[k] & UPPER) | (mt[(k + 1) % 624] & LOWER);
                mt[k] = mt[(k + 397) % 624] ^ (y >> 1) ^ mag(y);
            }
            self.mti = 0;
        }
        let mut y = self.mt[self.mti];
        self.mti += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// `LegacyPuyoRng::next(n)`: the next output drawn as a colour among
    /// `n` (see [`legacy_float::mt_colour`]).
    pub(crate) fn colour(&mut self, n: u32) -> Color {
        let y = self.next_u32();
        legacy_float::mt_colour(y, n)
    }
}

/// A Seat's piece colours (`m_rngNextList`), reseeded with the Match seed,
/// the same for every Seat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PieceRng {
    /// The Tsu Rule Set's pools.
    Classic(Box<ClassicPuyoRng>),
    /// The Fever Rule Sets' Mersenne Twister.
    Legacy(MersenneTwister),
}

impl PieceRng {
    pub(crate) fn new(legacy: bool, seed: u32) -> Self {
        if legacy {
            Self::Legacy(MersenneTwister::new(seed))
        } else {
            Self::Classic(Box::new(ClassicPuyoRng::new(seed)))
        }
    }

    /// `getRandom(n, m_rngNextList)`.
    pub(crate) fn next(&mut self, n: u8) -> Color {
        match self {
            Self::Classic(r) => r.next(n),
            Self::Legacy(r) => r.colour(u32::from(n)),
        }
    }
}

/// Legacy Rule `fever-garbage-cycle`: in the Fever Rule Sets garbage falls
/// in the columns 0, 3, 2, 5, 1, 4 in turn, one puyo after another, the
/// cycle carrying on from drop to drop for the whole Match
/// (`nuisanceDropPattern(6, m_garbageCycle)`, `createNuisancePattern`).
pub(crate) fn fever_garbage_column(cycle: u32) -> i32 {
    const CYCLE: [i32; 6] = [0, 3, 2, 5, 1, 4];
    CYCLE[(cycle % 6) as usize]
}

/// Legacy Rule `tsu-garbage-bag`: the Tsu Rule Set's garbage columns
/// (`Player::nuisanceDropPattern`): a bag of the six columns, refilled for
/// every drop and whenever it runs out, from which each garbage puyo takes
/// a column drawn from a Mersenne Twister seeded with the Match seed plus
/// the Seat's peer id; the drawn column swaps with the last, which is
/// removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuisanceBag {
    mt: MersenneTwister,
    columns: Vec<i32>,
}

impl NuisanceBag {
    /// Seeded with the Match seed plus the Seat's peer id.
    pub(crate) fn new(seed: u32) -> Self {
        Self {
            mt: MersenneTwister::new(seed),
            columns: Vec::new(),
        }
    }

    fn refill(&mut self) {
        self.columns = (0..super::BOARD_WIDTH as i32).collect();
    }

    /// `resetNuisanceDropPattern`, at the start of every drop.
    pub(crate) fn reset(&mut self) {
        self.refill();
    }

    /// The next garbage column: the drawn entry swaps with the last, which
    /// is removed.
    pub(crate) fn next(&mut self) -> i32 {
        if self.columns.is_empty() {
            self.refill();
        }
        let y = self.mt.next_u32();
        let i = legacy_float::nuisance_bag_index(y, self.columns.len());
        self.columns.swap_remove(i)
    }
}

#[cfg(test)]
mod tests {
    use super::MersenneTwister;

    #[test]
    fn mersenne_twister_matches_the_reference_output() {
        // mt19937ar.c's init_genrand(5489) default sequence.
        let mut mt = MersenneTwister::new(5489);
        let first: Vec<u32> = (0..3).map(|_| mt.next_u32()).collect();
        assert_eq!(first, [3_499_211_612, 581_869_302, 3_890_346_734]);
        let mut mt = MersenneTwister::new(5489);
        let tenthousandth = (0..10_000).map(|_| mt.next_u32()).last();
        assert_eq!(tenthousandth, Some(4_123_659_995));
    }
}
