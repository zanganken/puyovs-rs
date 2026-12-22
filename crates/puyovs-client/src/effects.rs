//! The arena's effects that live beyond the Match's own state, stepped once
//! per Tick as Legacy Build 31 steps them: puyos popping
//! (`Field::popPuyoAnim`), the particles they burst into (`Particle`) and
//! the chain word (`ChainWord`).
//!
//! A Seat has two fields, normal and fever, and only the one in play moves
//! (`m_activeField`), so each keeps its own [`FieldEffects`]. The arena
//! draws a field's effects as one list of [`FieldSprite`]s, back to front
//! ([`SeatEffects::sprites`]); another effect in the field adds its sprites
//! there. What is drawn over the field, like the [`ChainWord`], is state
//! beside them.
//!
//! Presentation only: the randomness is this module's own ([`Rng`]), never
//! the Match's.

use crate::show::{FIELD_SQUEEZE, ROW, cell_left, column_centre, shows_fever_field};
use bevy::math::{Rect, Vec2, vec2};
use puyovs_core::game::{Color, Event, Phase, PoppedGroup, PuyoKind, SeatView};

/// A puyo sprite's size on the sheet.
const PUYO: f32 = 32.0;
/// Rows on screen; the one above them never links, nor pops.
const VISIBLE_ROWS: i32 = 12;

/// `m_chainPopSpeed`: a popped puyo is drawn for that many Ticks; fever's
/// is shorter (`Player::startFever`).
const POP_SPEED: i32 = 25;
const FEVER_POP_SPEED: i32 = 11;

/// Particles a popped colour puyo bursts into (`ColorPuyo::destroyPuyo`).
pub const PARTICLES_PER_PUYO: usize = 3;
/// A particle smaller than this is not drawn (`Particle::play`).
const SMALLEST_PARTICLE: f32 = 0.1;

/// Ticks the chain word rises for, from the Tick after it appears, and
/// how far each time (`ChainWord::move`).
const WORD_RISES: u32 = 14;
pub const WORD_RISE: f32 = 3.0;
/// Ticks the chain word is drawn for.
const WORD_TICKS: u32 = 52;

/// A small random generator (xorshift) for what is only drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rng(u32);

impl Rng {
    /// `salt` keeps two generators of one Seat apart.
    pub(crate) fn new(seat: usize, salt: u32) -> Self {
        let seed = salt ^ (seat as u32).wrapping_mul(0x85eb_ca6b);
        Self(seed.max(1))
    }

    /// Uniform in `0..n` (`getRandom`).
    pub(crate) fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }
}

/// A sprite of a field's effects, from the puyo sheet, in field pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldSprite {
    pub tile: Rect,
    pub centre: Vec2,
    pub size: Vec2,
    /// Its colour, and the size of the circle drawn, without a skin.
    pub kind: PuyoKind,
    pub placeholder: f32,
}

/// A tile of the puyo sheet's 32 px grid.
fn tile(col: u32, row: u32) -> Rect {
    let min = vec2(col as f32, row as f32) * PUYO;
    Rect::from_corners(min, min + Vec2::splat(PUYO))
}

/// A puyo popping (`m_deletedPuyo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Popping {
    pub kind: PuyoKind,
    pub cell: (i32, i32),
    /// `m_destroyTimer`.
    timer: i32,
    speed: i32,
}

impl Popping {
    /// `ColorPuyo::pop`: 1.3, then shrinking from timer 10.
    pub fn scale(&self) -> f32 {
        if self.timer < 10 {
            1.3
        } else {
            1.3 - 1.3 * (self.timer - 10) as f32 / self.speed as f32
        }
    }

    /// It stands on its cell's bottom edge as it grows and shrinks
    /// (`setCenter(kPuyoX / 2, kPuyoY)`; Legacy computes a correction that
    /// would centre it, `m_spriteYsc`, but never uses it).
    fn sprite(&self) -> FieldSprite {
        let size = vec2(PUYO, PUYO * FIELD_SQUEEZE) * self.scale();
        let bottom = ROW * (VISIBLE_ROWS - self.cell.1) as f32;
        FieldSprite {
            tile: match self.kind {
                PuyoKind::Color(c) => tile(2 * (c as u32 / 2), 12 + c as u32 % 2),
                PuyoKind::Nuisance => tile(6, 12),
            },
            centre: vec2(column_centre(self.cell.0), bottom - size.y / 2.0),
            size,
            kind: self.kind,
            placeholder: size.y,
        }
    }
}

/// A ball a popped puyo bursts into (`Particle`, `OtherObjects.cpp:24-65`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub color: Color,
    /// The ball's middle: pixel (11, 10) of its tile.
    pub at: Vec2,
    pub scale: f32,
    /// Pixels a Tick.
    pub speed: Vec2,
    timer: u32,
}

impl Particle {
    const PIVOT: Vec2 = vec2(11.0, 10.0);

    /// One thrown from the middle of `cell`, give or take 5 px. Legacy
    /// throws it from its 32 px grid, up to 7 px off the puyo it draws.
    fn new(color: Color, (x, y): (i32, i32), rng: &mut Rng) -> Self {
        let mut jitter = || rng.below(11) as f32 - 5.0;
        let middle = ROW * (VISIBLE_ROWS - y) as f32 - ROW / 2.0;
        let at = vec2(column_centre(x) + jitter(), middle + jitter());
        Self {
            color,
            at,
            scale: 1.0,
            speed: vec2(
                (rng.below(601) as f32 - 300.0) / 100.0,
                -6.0 + rng.below(333) as f32 / 100.0,
            ),
            timer: 0,
        }
    }

    fn step(&mut self) {
        self.timer += 1;
        self.scale = 1.2 - self.timer as f32 * 0.05;
        self.speed.y += 0.3;
        self.at += self.speed;
    }

    fn sprite(&self) -> FieldSprite {
        FieldSprite {
            tile: tile(5 + self.color as u32, 11),
            centre: self.at + (Vec2::splat(PUYO / 2.0) - Self::PIVOT) * self.scale,
            size: Vec2::splat(PUYO * self.scale),
            kind: PuyoKind::Color(self.color),
            placeholder: PUYO / 2.0 * self.scale,
        }
    }
}

/// The effects in one of a Seat's fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldEffects {
    pub popping: Vec<Popping>,
    pub particles: Vec<Particle>,
}

impl FieldEffects {
    /// `Field::animateParticle`. A particle goes once it is too small to be
    /// drawn; Legacy keeps it, hidden, for 60 Ticks.
    fn play_particles(&mut self) {
        for p in &mut self.particles {
            p.step();
        }
        self.particles.retain(|p| p.scale >= SMALLEST_PARTICLE);
    }

    /// `Field::searchChain`: the link's puyos start to pop, each group from
    /// its last cell, the garbage beside a puyo before the puyo.
    fn pop(&mut self, groups: &[PoppedGroup], before: &SeatView, speed: i32) {
        for g in groups {
            for &(x, y) in g.cells.iter().rev() {
                for (nx, ny) in [(x, y + 1), (x + 1, y), (x, y - 1), (x - 1, y)] {
                    let garbage = ny != VISIBLE_ROWS
                        && before
                            .cell(nx, ny)
                            .is_some_and(|p| p.kind == PuyoKind::Nuisance);
                    if garbage && !self.popping.iter().any(|p| p.cell == (nx, ny)) {
                        self.start(PuyoKind::Nuisance, (nx, ny), speed);
                    }
                }
                self.start(PuyoKind::Color(g.color), (x, y), speed);
            }
        }
    }

    fn start(&mut self, kind: PuyoKind, cell: (i32, i32), speed: i32) {
        self.popping.push(Popping {
            kind,
            cell,
            timer: 0,
            speed,
        });
    }

    /// `Field::popPuyoAnim` (`Field.cpp:1273-1284`): it erases a puyo
    /// inside its loop, so the next one moves into that place and is passed
    /// over until the next Tick. A link so goes in waves, every other puyo
    /// that is left each Tick.
    fn play_pops(&mut self, rng: &mut Rng) {
        let mut i = 0;
        while i < self.popping.len() {
            let p = &mut self.popping[i];
            p.timer += 1;
            if p.timer > p.speed {
                let p = self.popping.remove(i);
                if let PuyoKind::Color(color) = p.kind {
                    for _ in 0..PARTICLES_PER_PUYO {
                        self.particles.push(Particle::new(color, p.cell, rng));
                    }
                }
            }
            i += 1;
        }
    }
}

/// "3 Chain!" over the puyos a link popped (`ChainWord`,
/// `OtherObjects.cpp:120-183`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainWord {
    pub chain: u32,
    /// The highest puyo the link popped.
    pub cell: (i32, i32),
    /// Ticks since it appeared.
    age: u32,
}

impl ChainWord {
    /// The point it is laid out from, field pixels, before it rises: the
    /// left edge of the popped puyo's cell, two rows above it. Its digits
    /// are left of that point and "Chain!" right of it.
    pub fn origin(&self) -> Vec2 {
        vec2(cell_left(self.cell.0), ROW * (9 - self.cell.1) as f32)
    }

    /// How many times it has risen by [`WORD_RISE`].
    pub fn rises(&self) -> u32 {
        self.age.min(WORD_RISES)
    }
}

/// One Seat's effects, stepped once per Tick.
#[derive(Debug, Clone, PartialEq)]
pub struct SeatEffects {
    /// The normal field's and the fever field's.
    fields: [FieldEffects; 2],
    /// Which of them is in play.
    active: usize,
    word: Option<ChainWord>,
    /// The word of the link now popping, shown once its pop is done.
    next_word: Option<ChainWord>,
    rng: Rng,
}

impl SeatEffects {
    pub fn new(view: &SeatView, seat: usize) -> Self {
        Self {
            fields: Default::default(),
            active: usize::from(shows_fever_field(view)),
            word: None,
            next_word: None,
            rng: Rng::new(seat, 0x2545_f491),
        }
    }

    /// The effects in the field in play.
    pub fn field(&self) -> &FieldEffects {
        &self.fields[self.active]
    }

    pub fn word(&self) -> Option<&ChainWord> {
        self.word.as_ref()
    }

    /// One Tick, in `Player::play`'s order: `before` and `after` are the
    /// Seat either side of it, and `events` what the Tick made for it.
    pub fn step(&mut self, before: &SeatView, after: &SeatView, events: &[&Event]) {
        self.fields[self.active].play_particles();
        if let Some(word) = &mut self.word {
            word.age += 1;
        }
        self.word = self.word.filter(|w| w.age < WORD_TICKS);

        self.active = usize::from(shows_fever_field(after));
        let field = &mut self.fields[self.active];
        // `Player::destroyPuyos` shows the word on the Tick the pop's Phase
        // ends, unless something else (a win) ended it.
        if before.phase() == Phase::DestroyPuyo && after.phase() != Phase::DestroyPuyo {
            if let Some(word) = self.next_word.take()
                && !after.won()
                && !after.lost()
            {
                self.word = Some(word);
            }
        }
        for event in events {
            if let Event::Popped { chain, groups, .. } = event {
                let speed = if after.fever().active {
                    FEVER_POP_SPEED
                } else {
                    POP_SPEED
                };
                field.pop(groups, before, speed);
                self.next_word = Some(ChainWord {
                    chain: *chain,
                    cell: crate::show::highest_popped(groups),
                    age: 0,
                });
            }
        }
        field.play_pops(&mut self.rng);
    }

    /// The sprites over the puyos of the field in play, back to front
    /// (`Field::drawField`).
    pub fn sprites(&self) -> impl Iterator<Item = FieldSprite> + '_ {
        let f = self.field();
        f.popping
            .iter()
            .map(Popping::sprite)
            .chain(f.particles.iter().map(Particle::sprite))
    }

    /// The most sprites [`SeatEffects::sprites`] can have before the next
    /// link pops, so that they can be made before they are needed.
    pub fn sprites_ahead(&self) -> usize {
        let f = self.field();
        f.popping.len() * (1 + PARTICLES_PER_PUYO) + f.particles.len()
    }
}
