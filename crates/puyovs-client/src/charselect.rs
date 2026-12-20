//! Character select, as Legacy runs it (`CharacterSelect.cpp`): an 8×3 grid
//! of the 24 Character Slots, a cursor for each player, and a timer that
//! lets the grid slide in before anyone can move (40 Ticks) or choose (80).
//!
//! Offline, the player picks first and then picks for each CPU in turn
//! (Legacy moves a CPU's cursor with player 1's Buttons); B undoes the
//! last pick. The arena draws it ([`crate::ui::charselect`]).

use bevy::prelude::Resource;
use puyovs_core::game::Buttons;

/// The grid, as Character Slots (Legacy `CharacterSelect::m_order`): Arle,
/// Schezo, Rulue, Draco, Amitie, Raffine, Sig, Rider; Witch, Satan,
/// Suketoudara, Carbuncle, Accord, Klug, Dongurigaeru, Ocean Prince;
/// Ringo, Maguro, Risukuma, Ecolo, Feli, Lemres, Oshare Bones, Yu & Rei.
pub const ORDER: [u8; 24] = [
    2, 19, 17, 4, 1, 13, 20, 14, 22, 18, 21, 5, 0, 8, 3, 11, 16, 10, 15, 6, 7, 9, 12, 23,
];
pub const GRID_COLUMNS: usize = 8;
pub const GRID_ROWS: usize = 3;

/// Ticks before cursors move, and before anyone can choose.
pub const MOVE_AFTER: u32 = 40;
pub const CHOOSE_AFTER: u32 = 80;

/// One player's cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picker {
    /// The grid cell, 0-23 (row-major).
    pub cell: usize,
    pub chosen: bool,
}

impl Picker {
    /// The Character Slot under the cursor.
    pub fn slot(&self) -> u8 {
        ORDER[self.cell]
    }
}

/// What the player asked for with a Tick's Buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectOutcome {
    /// Keep choosing.
    Choosing,
    /// B with nothing chosen: back out.
    Back,
    /// A (or Start) once everyone has chosen: play.
    Play,
}

/// Consecutive Ticks each Button has been held (Legacy's counters).
#[derive(Debug, Clone, Copy, Default)]
struct Held {
    up: u32,
    down: u32,
    left: u32,
    right: u32,
    a: u32,
    b: u32,
    start: u32,
}

impl Held {
    fn sample(&mut self, buttons: Buttons) {
        let count = |c: &mut u32, b| *c = if buttons.contains(b) { *c + 1 } else { 0 };
        count(&mut self.up, Buttons::UP);
        count(&mut self.down, Buttons::DOWN);
        count(&mut self.left, Buttons::LEFT);
        count(&mut self.right, Buttons::RIGHT);
        count(&mut self.a, Buttons::A);
        count(&mut self.b, Buttons::B);
        count(&mut self.start, Buttons::START);
    }
}

/// A held direction moves on its first Tick, then every 3 Ticks after 16.
fn repeats(count: u32) -> bool {
    count == 1 || (count > 16 && count.is_multiple_of(3))
}

/// An offline character select.
#[derive(Resource, Debug, Clone)]
pub struct CharacterSelect {
    pickers: Vec<Picker>,
    timer: u32,
    held: Held,
}

impl CharacterSelect {
    /// A select for `players` players. Each cursor starts on its previous
    /// pick in `previous`, or else on grid cell `i` (Legacy `m_sel[i] = i`).
    pub fn new(players: usize, previous: &[u8]) -> Self {
        let pickers = (0..players)
            .map(|i| Picker {
                cell: previous
                    .get(i)
                    .and_then(|slot| ORDER.iter().position(|s| s == slot))
                    .unwrap_or(i % ORDER.len()),
                chosen: false,
            })
            .collect();
        Self {
            pickers,
            timer: 0,
            held: Held::default(),
        }
    }

    pub fn pickers(&self) -> &[Picker] {
        &self.pickers
    }

    /// Ticks since the select opened.
    pub fn timer(&self) -> u32 {
        self.timer
    }

    /// The player whose pick it is, or `None` once everyone has chosen.
    pub fn choosing(&self) -> Option<usize> {
        self.pickers.iter().position(|p| !p.chosen)
    }

    /// Every player's Character Slot, once all have chosen.
    pub fn picks(&self) -> Option<Vec<u8>> {
        self.choosing()
            .is_none()
            .then(|| self.pickers.iter().map(Picker::slot).collect())
    }

    /// Whether anyone has chosen yet (B undoes, rather than backs out).
    pub fn any_chosen(&self) -> bool {
        self.pickers.iter().any(|p| p.chosen)
    }

    /// One Tick with the player's held Buttons.
    pub fn tick(&mut self, buttons: Buttons) -> SelectOutcome {
        self.timer += 1;
        self.held.sample(buttons);
        let h = self.held;
        if self.timer <= MOVE_AFTER {
            return SelectOutcome::Choosing;
        }
        if h.b == 1 {
            return if self.undo() {
                SelectOutcome::Choosing
            } else {
                SelectOutcome::Back
            };
        }
        let Some(i) = self.choosing() else {
            return if h.a == 1 || h.start == 1 {
                SelectOutcome::Play
            } else {
                SelectOutcome::Choosing
            };
        };
        let cell = self.pickers[i].cell;
        let (mut x, mut y) = ((cell % GRID_COLUMNS) as i32, (cell / GRID_COLUMNS) as i32);
        if repeats(h.right) {
            x += 1;
        }
        if repeats(h.left) {
            x -= 1;
        }
        if repeats(h.down) {
            y += 1;
        }
        if repeats(h.up) {
            y -= 1;
        }
        let (x, y) = (
            x.rem_euclid(GRID_COLUMNS as i32),
            y.rem_euclid(GRID_ROWS as i32),
        );
        self.pickers[i].cell = y as usize * GRID_COLUMNS + x as usize;
        if h.a == 1 && self.timer > CHOOSE_AFTER {
            self.pickers[i].chosen = true;
        }
        SelectOutcome::Choosing
    }

    /// Takes back the last pick; false when nothing was chosen.
    pub fn undo(&mut self) -> bool {
        match self.pickers.iter().rposition(|p| p.chosen) {
            Some(i) => {
                self.pickers[i].chosen = false;
                true
            }
            None => false,
        }
    }

    /// Picks the cell holding `slot` for whoever is choosing (a click on
    /// the grid), once choosing is open.
    pub fn pick(&mut self, slot: u8) {
        if self.timer <= CHOOSE_AFTER {
            return;
        }
        let (Some(i), Some(cell)) = (self.choosing(), ORDER.iter().position(|s| *s == slot)) else {
            return;
        };
        self.pickers[i].cell = cell;
        self.pickers[i].chosen = true;
    }
}
