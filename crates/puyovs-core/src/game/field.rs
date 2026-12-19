//! One Seat's board and the per-puyo fall and bounce state that decides how
//! many Ticks a fall takes (`Puyolib/Field.cpp`, `Puyo.cpp`).
//!
//! Legacy moves sprites in `f32` pixels on a 28-pixel grid; every value it
//! uses for timing is a multiple of 0.25, so positions here are integer
//! quarter-pixels and fall delays are integer half-steps.

use super::{BOARD_HEIGHT, BOARD_WIDTH, Color, PuyoKind};

/// Quarter-pixels per board row (Legacy's `gridHeight` of 28 pixels).
pub(crate) const ROW: i32 = 28 * 4;
/// Gravity, in quarter-pixels per Tick per Tick (Legacy `m_gravity = 0.5f`).
const GRAVITY: i32 = 2;
/// The lowest row that never links: Legacy's `gridY - 3`, the 13th row.
pub(crate) const NO_LINK_ROW: i32 = BOARD_HEIGHT as i32 - 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Puyo {
    pub(crate) kind: PuyoKind,
    /// 0 resting, 1 waiting for its fall delay, 2 falling.
    fall_flag: u8,
    /// In half-steps of Legacy's `m_sweepFall`.
    fall_delay: i32,
    /// Top-down screen position, in quarter-pixels.
    sprite_y: i32,
    target_y: i32,
    accel: i32,
    bounce_timer: i32,
    bounce_flag0: bool,
}

impl Puyo {
    fn new(kind: PuyoKind, y: i32) -> Self {
        Self {
            kind,
            fall_flag: 0,
            fall_delay: 0,
            sprite_y: rest_y(y),
            target_y: 0,
            accel: 0,
            bounce_timer: 2,
            bounce_flag0: false,
        }
    }

    /// How far above its resting cell the puyo is drawn, in quarter-pixels.
    pub(crate) fn rise(&self, y: i32) -> i32 {
        if self.fall_flag == 0 {
            0
        } else {
            (rest_y(y) - self.sprite_y).max(0)
        }
    }

    /// A nuisance puyo dropped as garbage: created in the 14th row,
    /// `offset` rows higher on screen per full row already dropped, and
    /// falling at once (`addNuisancePuyo(x, gridY - 2, 1, offset)`).
    fn garbage(offset: i32) -> Self {
        Self {
            fall_flag: 1,
            sprite_y: rest_y(BOARD_HEIGHT as i32 - 2 + offset),
            ..Self::new(PuyoKind::Nuisance, 0)
        }
    }

    /// A puyo of a dropped fever chain: created in the 14th row, `offset`
    /// rows higher on screen per full row before it, and falling once the
    /// sweep reaches `offset` (`dropField`).
    fn dropped(kind: PuyoKind, offset: i32) -> Self {
        Self {
            fall_flag: 1,
            fall_delay: match kind {
                PuyoKind::Color(_) => offset * 2,
                PuyoKind::Nuisance => 0,
            },
            sprite_y: rest_y(BOARD_HEIGHT as i32 - 2 + offset),
            ..Self::new(kind, 0)
        }
    }

    fn land(&mut self) {
        self.fall_flag = 0;
        self.sprite_y = self.target_y;
        self.accel = 0;
        // Colour puyos start bouncing on landing; nuisance does not.
        self.bounce_timer = match self.kind {
            PuyoKind::Color(_) => 2,
            PuyoKind::Nuisance => 0,
        };
    }
}

fn rest_y(y: i32) -> i32 {
    (NO_LINK_ROW - y) * ROW
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    cells: [[Option<Puyo>; BOARD_HEIGHT]; BOARD_WIDTH],
    /// Legacy `m_sweepFall`, in half-steps.
    sweep_fall: i32,
}

/// One group found by a chain search: its colour and cells in Legacy's
/// flood-fill order.
pub(crate) type Group = (Color, Vec<(i32, i32)>);

impl Field {
    pub(crate) fn new() -> Self {
        Self {
            cells: [[None; BOARD_HEIGHT]; BOARD_WIDTH],
            sweep_fall: 0,
        }
    }

    pub(crate) fn get(&self, x: i32, y: i32) -> Option<&Puyo> {
        if in_board(x, y) {
            self.cells[x as usize][y as usize].as_ref()
        } else {
            None
        }
    }

    fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Puyo> {
        if in_board(x, y) {
            self.cells[x as usize][y as usize].as_mut()
        } else {
            None
        }
    }

    fn take(&mut self, x: i32, y: i32) -> Option<Puyo> {
        if in_board(x, y) {
            self.cells[x as usize][y as usize].take()
        } else {
            None
        }
    }

    pub(crate) fn is_puyo(&self, x: i32, y: i32) -> bool {
        self.get(x, y).is_some()
    }

    /// `Field::isEmpty`: outside the walls and below the floor is not empty;
    /// above the board the inner columns stretch out to infinity. Legacy
    /// reads past its array for the outer columns there; they count as
    /// blocked here.
    pub(crate) fn is_empty(&self, x: i32, y: i32) -> bool {
        if x < -2 && y < -2 {
            return true; // Legacy's "uninitialised position" (-10, -10).
        }
        if !(0..BOARD_WIDTH as i32).contains(&x) || y < 0 {
            return false;
        }
        if y >= BOARD_HEIGHT as i32 {
            return x > 0 && x < BOARD_WIDTH as i32 - 1;
        }
        !self.is_puyo(x, y)
    }

    /// `addColorPuyo`: false when the cell is off the board or taken, in
    /// which case nothing is placed.
    pub(crate) fn add(&mut self, x: i32, y: i32, kind: PuyoKind) -> bool {
        if !in_board(x, y) || self.is_puyo(x, y) {
            return false;
        }
        self.cells[x as usize][y as usize] = Some(Puyo::new(kind, y));
        true
    }

    pub(crate) fn count(&self) -> usize {
        self.cells.iter().flatten().flatten().count()
    }

    /// `dropSingle`: moves a puyo down to the lowest empty cell below it.
    fn drop_single(&mut self, x: i32, y: i32) -> Option<i32> {
        if !self.is_puyo(x, y) {
            return None;
        }
        if y == 0 || !self.is_empty(x, y - 1) {
            return Some(y);
        }
        let mut empty_y = y;
        while empty_y >= 1 && self.is_empty(x, empty_y - 1) {
            empty_y -= 1;
        }
        let p = self.take(x, y);
        self.cells[x as usize][empty_y as usize] = p;
        Some(empty_y)
    }

    /// `Field::dropPuyo`: settle every column and mark the movers.
    pub(crate) fn drop_puyos(&mut self) {
        for x in 0..BOARD_WIDTH as i32 {
            let mut delay = 0;
            for y in 0..BOARD_HEIGHT as i32 {
                let Some(new_y) = self.drop_single(x, y) else {
                    continue;
                };
                if new_y != y {
                    let p = self.get_mut(x, new_y).expect("just dropped");
                    p.fall_delay = delay * 2;
                    p.fall_flag = 1;
                    p.target_y = rest_y(new_y);
                    delay += 1;
                }
            }
        }
        self.sweep_fall = 0;
    }

    /// `Field::fallPuyo`, run every Tick whatever the Phase.
    pub(crate) fn fall(&mut self, delayed_fall: bool) {
        if delayed_fall {
            self.sweep_fall += 1;
        } else {
            self.sweep_fall = 200;
        }
        for x in 0..BOARD_WIDTH as i32 {
            for y in 0..BOARD_HEIGHT as i32 {
                let sweep = self.sweep_fall;
                let Some(p) = self.get_mut(x, y) else {
                    continue;
                };
                if p.fall_flag == 1 && p.fall_delay <= sweep {
                    p.fall_flag = 2;
                    p.accel = 0;
                }
                if p.fall_flag == 2 {
                    p.accel += GRAVITY;
                    p.sprite_y += p.accel;
                }
                if p.fall_flag == 0 && !p.bounce_flag0 {
                    p.accel = 0;
                    p.bounce_timer = 2;
                    p.bounce_flag0 = true;
                    self.restart_bounce_below(x, y);
                }
                let p = self.get_mut(x, y).expect("still there");
                if p.fall_flag == 2 && p.sprite_y > p.target_y {
                    p.bounce_flag0 = false;
                    p.land();
                }
            }
        }
    }

    /// `searchBounce`: a landing restarts the bounce of itself and the
    /// three cells below it.
    fn restart_bounce_below(&mut self, x: i32, y: i32) {
        for dy in 0..4 {
            if let Some(p) = self.get_mut(x, y - dy)
                && p.fall_flag == 0
            {
                p.bounce_timer = 2;
            }
        }
    }

    /// `Field::bouncePuyo`, run every Tick whatever the Phase.
    pub(crate) fn bounce(&mut self, bounce_end: i32, bounce_speed: i32) {
        for p in self.cells.iter_mut().flatten().flatten() {
            if p.fall_flag == 0 && p.bounce_timer > 0 {
                p.bounce_timer += bounce_speed;
            }
            if p.bounce_timer > bounce_end {
                p.bounce_timer = 0;
            }
        }
    }

    /// `endFallPuyoPhase`'s test: nothing is falling or bouncing.
    pub(crate) fn is_settled(&self) -> bool {
        self.cells
            .iter()
            .flatten()
            .flatten()
            .all(|p| p.fall_flag == 0 && p.bounce_timer == 0)
    }

    /// `searchChain`'s first step: rows 13 and 14 are wiped every pass.
    pub(crate) fn clear_hidden_rows(&mut self) {
        for x in 0..BOARD_WIDTH as i32 {
            self.take(x, BOARD_HEIGHT as i32 - 1);
            self.take(x, BOARD_HEIGHT as i32 - 2);
        }
    }

    /// `searchChain`'s scan: columns left to right, rows bottom to the 12th,
    /// each group of at least `puyo_to_clear` removed as it is found, with
    /// the nuisance beside it (but not the one above it in the 13th row).
    ///
    /// Legacy Rule `hidden-rows`: a puyo in the 13th row never links, and
    /// the 14th and 15th rows are wiped before every search
    /// ([`Field::clear_hidden_rows`]).
    pub(crate) fn pop_groups(&mut self, puyo_to_clear: i32) -> Vec<Group> {
        let mut marked = [[false; BOARD_HEIGHT]; BOARD_WIDTH];
        let mut groups = Vec::new();
        for x in 0..BOARD_WIDTH as i32 {
            for y in 0..NO_LINK_ROW {
                let Some(Puyo {
                    kind: PuyoKind::Color(color),
                    ..
                }) = self.get(x, y).copied()
                else {
                    continue;
                };
                if marked[x as usize][y as usize] {
                    continue;
                }
                let mut cells = Vec::new();
                self.connect(x, y, color, &mut marked, &mut cells);
                if cells.len() as i32 >= puyo_to_clear {
                    for &(cx, cy) in cells.iter().rev() {
                        for (dx, dy) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
                            let (nx, ny) = (cx + dx, cy + dy);
                            if ny == NO_LINK_ROW {
                                continue;
                            }
                            if matches!(self.get(nx, ny), Some(p) if p.kind == PuyoKind::Nuisance) {
                                self.take(nx, ny);
                            }
                        }
                        self.take(cx, cy);
                    }
                    groups.push((color, cells));
                }
            }
        }
        groups
    }

    /// `predictChain`: how many links the chain set off now will have, run
    /// on a copy with every puyo dropped at once between links.
    pub(crate) fn predict_chain(&self, puyo_to_clear: i32) -> u32 {
        let mut copy = self.clone();
        let mut chain = 0;
        while !copy.pop_groups(puyo_to_clear).is_empty() {
            chain += 1;
            for x in 0..BOARD_WIDTH as i32 {
                for y in 0..BOARD_HEIGHT as i32 {
                    copy.drop_single(x, y);
                }
            }
        }
        chain
    }

    /// One garbage puyo of `Field::dropGarbage`: created in the 14th row of
    /// column `x` unless that cell is taken, then dropped onto the stack.
    /// `offset` is how many full rows were dropped before it.
    pub(crate) fn drop_garbage_puyo(&mut self, x: i32, offset: i32) {
        let y = BOARD_HEIGHT as i32 - 2;
        if !in_board(x, y) || self.is_puyo(x, y) {
            return;
        }
        self.cells[x as usize][y as usize] = Some(Puyo::garbage(offset));
        let new_y = self.drop_single(x, y).expect("just added");
        let p = self.get_mut(x, new_y).expect("just dropped");
        p.target_y = rest_y(new_y);
        self.sweep_fall = 0;
    }

    /// `Field::clearField` and `throwAwayField`: every puyo goes.
    pub(crate) fn clear(&mut self) {
        self.cells = [[None; BOARD_HEIGHT]; BOARD_WIDTH];
    }

    /// `Field::dropField`: a fever chain, one digit per cell from the
    /// bottom row up (0 empty, colour + 1, 6 nuisance), mirrored so that
    /// the last digit is the bottom left cell, dropped onto the field from
    /// the 14th row.
    pub(crate) fn drop_field(&mut self, cells: &str) {
        let digits = cells.as_bytes();
        let width = BOARD_WIDTH as i32;
        for i in 0..digits.len() as i32 {
            let digit = digits[(digits.len() as i32 - 1 - i) as usize];
            let kind = match digit {
                b'1' => PuyoKind::Color(Color::Red),
                b'2' => PuyoKind::Color(Color::Green),
                b'3' => PuyoKind::Color(Color::Blue),
                b'4' => PuyoKind::Color(Color::Yellow),
                b'5' => PuyoKind::Color(Color::Purple),
                b'6' => PuyoKind::Nuisance,
                _ => continue,
            };
            let (x, y) = (width - 1 - i % width, BOARD_HEIGHT as i32 - 2);
            if self.is_puyo(x, y) {
                continue;
            }
            self.cells[x as usize][y as usize] = Some(Puyo::dropped(kind, i / width));
            let new_y = self.drop_single(x, y).expect("just added");
            let p = self.get_mut(x, new_y).expect("just dropped");
            p.target_y = rest_y(new_y);
        }
        self.sweep_fall = 0;
    }

    /// `findConnectedLoop`: depth first, up, right, down, left, never into
    /// the 13th row.
    fn connect(
        &self,
        x: i32,
        y: i32,
        color: Color,
        marked: &mut [[bool; BOARD_HEIGHT]; BOARD_WIDTH],
        cells: &mut Vec<(i32, i32)>,
    ) {
        marked[x as usize][y as usize] = true;
        cells.push((x, y));
        for (dx, dy) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
            let (nx, ny) = (x + dx, y + dy);
            if ny == NO_LINK_ROW {
                continue;
            }
            if let Some(Puyo {
                kind: PuyoKind::Color(c),
                ..
            }) = self.get(nx, ny)
                && *c == color
                && !marked[nx as usize][ny as usize]
            {
                self.connect(nx, ny, color, marked, cells);
            }
        }
    }
}

fn in_board(x: i32, y: i32) -> bool {
    (0..BOARD_WIDTH as i32).contains(&x) && (0..BOARD_HEIGHT as i32).contains(&y)
}
