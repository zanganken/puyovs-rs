//! CPU opponents: Legacy's AI (`AI.cpp`) and its steering
//! (`Player::cpuMove`), outside the core.
//!
//! A [`Cpu`] reads its Seat's `view()` after each Tick and says which
//! Buttons it holds on that Local Seat for the next one, as a player would.
//! When a new piece comes in, it tries every column and rotation, keeps the
//! one whose landing would set off the longest chain, and steers there:
//! Right or Left after 10 Ticks, A every 12 Ticks until the rotation is
//! right, Down after 30 Ticks. When no placement pops anything (and no
//! garbage is due) it picks a random spot, avoiding the middle columns.
//!
//! The port keeps Legacy's quirks (the third puyo of a triplet counted as
//! red, puyos in column 0 projected one row high, rotation given up once
//! the column is reached) except two: the rows above the field read as
//! empty in every column (Legacy reads past its array there), and the CPU
//! lets go of every Button between pieces (Legacy keeps a stale Left or
//! Right counter into the next piece).

use puyovs_core::game::{BOARD_HEIGHT, BOARD_WIDTH, Buttons, Phase, PieceShape, PuyoKind};
use puyovs_core::game::{RoomOptions, SeatView};

const W: i32 = BOARD_WIDTH as i32;
const H: i32 = BOARD_HEIGHT as i32;

/// A cell of the CPU's copy of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Empty,
    Color(u8),
    Nuisance,
}

/// The CPU's copy of a field (Legacy `Field`), row 0 at the bottom.
#[derive(Debug, Clone)]
struct Board {
    cells: [[Cell; BOARD_HEIGHT]; BOARD_WIDTH],
}

impl Board {
    fn of(view: &SeatView) -> Self {
        let mut cells = [[Cell::Empty; BOARD_HEIGHT]; BOARD_WIDTH];
        for (x, column) in cells.iter_mut().enumerate() {
            for (y, cell) in column.iter_mut().enumerate() {
                *cell = match view.cell(x as i32, y as i32).map(|p| p.kind) {
                    None => Cell::Empty,
                    Some(PuyoKind::Nuisance) => Cell::Nuisance,
                    Some(PuyoKind::Color(c)) => Cell::Color(c as u8),
                };
            }
        }
        Self { cells }
    }

    fn get(&self, x: i32, y: i32) -> Option<Cell> {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            Some(self.cells[x as usize][y as usize])
        } else {
            None
        }
    }

    fn set(&mut self, x: i32, y: i32, cell: Cell) {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.cells[x as usize][y as usize] = cell;
        }
    }

    /// `Field::isEmpty`: outside the walls and below the floor is not
    /// empty; above the field is.
    fn is_empty(&self, x: i32, y: i32) -> bool {
        if x < -2 && y < -2 {
            return true;
        }
        if !(0..W).contains(&x) || y < 0 {
            return false;
        }
        self.get(x, y).is_none_or(|c| c == Cell::Empty)
    }

    /// `Field::virtualChain`: the chain the puyos at `at` would set off.
    fn virtual_chain(
        &self,
        at: &mut [(i32, i32); 4],
        n: usize,
        colors: [u8; 4],
        clear: i32,
    ) -> u32 {
        if at[..n].iter().any(|&(x, y)| !self.is_empty(x, y)) {
            return 0;
        }
        let mut board = self.clone();
        for p in at[..n].iter_mut() {
            if p.1 >= H {
                *p = (-1, -1);
            }
        }
        for (i, p) in at[..n].iter_mut().enumerate() {
            if board.is_empty(p.0, p.1) {
                board.set(p.0, p.1, Cell::Color(colors[i]));
            } else {
                *p = (-1, -1);
            }
        }
        board.predict_chain(clear)
    }

    /// `Field::predictChain`: pops and drops until nothing pops.
    fn predict_chain(&mut self, clear: i32) -> u32 {
        let mut chain = 0;
        loop {
            let mut found = false;
            let mut marked = [[false; BOARD_HEIGHT]; BOARD_WIDTH];
            for x in 0..W {
                for y in 0..H - 3 {
                    let group = self.connected(x, y, &mut marked);
                    if group.len() as i32 >= clear.max(1) {
                        found = true;
                        for (px, py) in group {
                            for (nx, ny) in [(px, py + 1), (px + 1, py), (px, py - 1), (px - 1, py)]
                            {
                                if ny == H - 3 && ny == py + 1 {
                                    continue;
                                }
                                if self.get(nx, ny) == Some(Cell::Nuisance) {
                                    self.set(nx, ny, Cell::Empty);
                                }
                            }
                            self.set(px, py, Cell::Empty);
                        }
                    }
                }
            }
            if !found {
                return chain;
            }
            chain += 1;
            self.drop_all();
        }
    }

    /// `Field::findConnected`: the colour group at `(x, y)`, never linking
    /// into row 12.
    fn connected(
        &self,
        x: i32,
        y: i32,
        marked: &mut [[bool; BOARD_HEIGHT]; BOARD_WIDTH],
    ) -> Vec<(i32, i32)> {
        let Some(Cell::Color(c)) = self.get(x, y) else {
            return Vec::new();
        };
        if marked[x as usize][y as usize] {
            return Vec::new();
        }
        let mut group = vec![(x, y)];
        marked[x as usize][y as usize] = true;
        let mut i = 0;
        while i < group.len() {
            let (px, py) = group[i];
            i += 1;
            for (nx, ny) in [(px, py + 1), (px + 1, py), (px, py - 1), (px - 1, py)] {
                if ny != H - 3
                    && self.get(nx, ny) == Some(Cell::Color(c))
                    && !marked[nx as usize][ny as usize]
                {
                    marked[nx as usize][ny as usize] = true;
                    group.push((nx, ny));
                }
            }
        }
        group
    }

    fn drop_all(&mut self) {
        for column in &mut self.cells {
            let kept: Vec<Cell> = column
                .iter()
                .copied()
                .filter(|c| *c != Cell::Empty)
                .collect();
            for (y, cell) in column.iter_mut().enumerate() {
                *cell = kept.get(y).copied().unwrap_or(Cell::Empty);
            }
        }
    }
}

/// `AI::setRotation`: the four positions of a piece with its axis at `axis`.
/// Unused positions stay at (0, 0), as in Legacy.
fn positions(shape: PieceShape, axis: (i32, i32), rotation: u32) -> [(i32, i32); 4] {
    let (x, y) = axis;
    let mut pos = [axis, (0, 0), (0, 0), (0, 0)];
    if matches!(shape, PieceShape::Doublet | PieceShape::Triplet) {
        pos[1] = match rotation {
            0 => (x, y + 1),
            1 => (x + 1, y),
            2 => (x, y - 1),
            _ => (x - 1, y),
        };
    }
    if shape == PieceShape::Triplet {
        pos[2] = match rotation {
            1 => (x, y + 1),
            2 => (x + 1, y),
            3 => (x, y - 1),
            _ => (x - 1, y),
        };
    }
    if matches!(shape, PieceShape::Quadruplet | PieceShape::Big) {
        pos[1] = (x + 1, y);
        pos[2] = (x, y + 1);
        pos[3] = (x + 1, y + 1);
    }
    pos
}

/// A small deterministic random source (SplitMix64) for the CPU's random
/// moves; Legacy draws them from its global Mersenne Twister.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    /// `getRandom(n)`: 0 to `n - 1`.
    fn below(&mut self, n: i32) -> i32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z % n.max(1) as u64) as i32
    }
}

/// Where the CPU wants the current piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Plan {
    /// The axis column.
    column: i32,
    /// The rotation, or a big piece's colour.
    rotation: u32,
}

/// Legacy's button counters, as `cpuMove` sets them.
#[derive(Debug, Clone, Copy, Default)]
struct Counters {
    a: i32,
    left: i32,
    right: i32,
    down: i32,
}

/// One CPU, steering one Local Seat.
#[derive(Debug, Clone)]
pub struct Cpu {
    rng: Rng,
    puyo_to_clear: i32,
    /// The turn the plan is for.
    turn: Option<u32>,
    plan: Plan,
    timer: i32,
    held: Counters,
}

impl Cpu {
    /// A CPU for a Match with `options`; `seed` drives its random moves.
    pub fn new(seed: u64, options: &RoomOptions) -> Self {
        Self {
            rng: Rng(seed),
            puyo_to_clear: options.puyo_to_clear,
            turn: None,
            plan: Plan {
                column: 2,
                rotation: 0,
            },
            timer: 0,
            held: Counters::default(),
        }
    }

    /// The Buttons this CPU holds on its Seat next Tick, from the Seat as
    /// it stands after the last one.
    pub fn buttons(&mut self, view: SeatView) -> Buttons {
        let Some(piece) = view.piece().filter(|_| view.phase() == Phase::Move) else {
            self.held = Counters::default();
            return Buttons::NONE;
        };
        if self.turn != Some(view.turns()) {
            self.turn = Some(view.turns());
            let colors = (piece.cells[0].2 as u8, piece.cells[1].2 as u8);
            let pinch = view.garbage().ready > 0;
            self.plan = self.find_largest(&Board::of(&view), piece.shape, colors, pinch);
            self.timer = 0;
            self.held = Counters::default();
        }
        self.steer(
            piece.cells[0].0,
            piece.shape,
            piece.rotation,
            piece.cells[0].2 as u32,
        );
        let mut out = Buttons::NONE;
        for (count, button) in [
            (self.held.a, Buttons::A),
            (self.held.left, Buttons::LEFT),
            (self.held.right, Buttons::RIGHT),
            (self.held.down, Buttons::DOWN),
        ] {
            if count > 0 {
                out = out | button;
            }
        }
        out
    }

    /// `Player::cpuMove`.
    fn steer(&mut self, x: i32, shape: PieceShape, rotation: u32, big_color: u32) {
        let current = if shape == PieceShape::Big {
            big_color
        } else {
            rotation
        };
        let h = &mut self.held;
        if current != self.plan.rotation {
            h.a = self.timer % 12;
        }
        if self.timer > 30 {
            h.down += 1;
        }
        self.timer += 1;
        if x == self.plan.column {
            h.a = 0;
            h.left = 0;
            h.right = 0;
            return;
        }
        if x < self.plan.column && self.timer > 10 {
            h.right += 1;
        }
        if x > self.plan.column && self.timer > 10 {
            h.left += 1;
        }
        if h.left > 0 && h.right > 0 {
            h.left = 0;
            h.right = 0;
        }
    }

    /// `AI::findLargest`.
    fn find_largest(
        &mut self,
        board: &Board,
        shape: PieceShape,
        colors: (u8, u8),
        pinch: bool,
    ) -> Plan {
        let (mut color1, color2) = colors;
        let mut best = Plan {
            column: 0,
            rotation: 0,
        };
        let mut remember = 0;
        let mut rotation = 0;
        for x in 0..W {
            for j in 0..4u32 {
                if shape == PieceShape::Big {
                    color1 = j as u8;
                } else {
                    rotation = j;
                }
                let pos = positions(shape, (x, H), rotation);
                let chain = self.predict(board, shape, pos, rotation, color1, color2);
                if chain > remember {
                    best = Plan {
                        column: x,
                        rotation: j,
                    };
                    remember = chain;
                }
            }
        }
        if remember <= 1 && !pinch {
            best.column = self.rng.below(W);
            best.rotation = self.rng.below(4) as u32;
            for _ in 0..2 {
                if best.column == 2 || best.column == 3 {
                    best.column = self.rng.below(W);
                }
            }
        }
        best
    }

    /// `AI::predictChain`: drops the piece at `pos` and counts the chain.
    fn predict(
        &self,
        board: &Board,
        shape: PieceShape,
        pos: [(i32, i32); 4],
        rotation: u32,
        color1: u8,
        color2: u8,
    ) -> u32 {
        if pos.iter().any(|&(x, _)| !(0..W).contains(&x)) {
            return 0;
        }
        let n = match shape {
            PieceShape::Triplet | PieceShape::TripletR => 3,
            PieceShape::Quadruplet | PieceShape::Big => 4,
            PieceShape::Doublet => 2,
        };
        let mut temp = [(0, 0); 4];
        for t in temp.iter_mut().skip(n) {
            *t = (-1, -1);
        }
        for k in 0..n {
            let move_up = (1..5).any(|j| {
                let other = pos[(k + j) % 4];
                pos[k].1 > other.1 && pos[k].0 == other.0
            });
            let (x, y) = pos[k];
            let mut i = 0;
            let mut found = false;
            while board.is_empty(x, y - i) && i < H {
                temp[k] = (x, y - i);
                found = true;
                i += 1;
            }
            if !found {
                return 0;
            }
            if move_up {
                temp[k].1 += 1;
            }
        }
        let mut colors = [0u8; 4];
        colors[0] = color1;
        colors[1] = color2;
        match shape {
            PieceShape::TripletR => {
                colors[1] = color1;
                colors[2] = color2;
            }
            PieceShape::Quadruplet => {
                colors = match rotation {
                    0 => [color2, color2, color1, color1],
                    1 => [color2, color1, color2, color1],
                    2 => [color1, color1, color2, color2],
                    _ => [color1, color2, color1, color2],
                };
            }
            PieceShape::Big => colors = [color1; 4],
            _ => {}
        }
        board.virtual_chain(&mut temp, n, colors, self.puyo_to_clear)
    }
}
