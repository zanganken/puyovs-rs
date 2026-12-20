//! Legacy's end-of-match menu (`Menu.cpp`): Rematch, Select Character,
//! Quit, drawn inside the local player's field. It opens 120 Ticks after
//! the last Seat stopped playing (`Game::checkEnd`, `Game.cpp:897-916`)
//! and is played with Up, Down and A, one step per Tick.
//!
//! Legacy's B only confirms with `swapABConfirm`, and Start does nothing
//! here (it only gives up a solo game still being played,
//! `Game.cpp:635-639`).

use puyovs_core::game::Buttons;

/// `m_timerEndMatch == 120`: the Tick, counting from 1 on the Tick every
/// Seat is done, on which the menu opens.
pub const END_MENU_AFTER: u32 = 120;
/// An entry not selected is drawn at 0.8 (`Menu.cpp:54`).
pub const IDLE_SCALE: f32 = 0.8;

/// Whether the menu is open after Tick `tick`, every Seat having been done
/// since Tick `settled_at`.
pub fn opens(settled_at: u32, tick: u32) -> bool {
    tick + 1 >= settled_at + END_MENU_AFTER
}

/// The menu's entries, top to bottom (`imgMenu[0..3]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndChoice {
    /// The same game again (`Menu.cpp:94-100`, offline).
    Rematch,
    /// Back to character select (`Menu.cpp:142-145`).
    SelectCharacter,
    /// Leave the game (`Menu.cpp:146-152`).
    Quit,
}

impl EndChoice {
    pub const ALL: [EndChoice; 3] = [
        EndChoice::Rematch,
        EndChoice::SelectCharacter,
        EndChoice::Quit,
    ];
}

/// The open menu: the selected entry and each entry's size.
#[derive(Debug, Clone, PartialEq)]
pub struct EndMenu {
    selected: usize,
    scales: [f32; 3],
}

impl Default for EndMenu {
    /// Opens on Rematch at full size (`m_select = 0`; a sprite starts at
    /// scale 1).
    fn default() -> Self {
        Self {
            selected: 0,
            scales: [1.0, IDLE_SCALE, IDLE_SCALE],
        }
    }
}

impl EndMenu {
    pub fn selected(&self) -> EndChoice {
        EndChoice::ALL[self.selected]
    }

    /// The index of the selected entry.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// Entry `i`'s size, 1 at full size.
    pub fn scale(&self, i: usize) -> f32 {
        self.scales[i]
    }

    /// One Tick (`Menu::play`): sizes first, then Down, Up, and A with the
    /// Buttons first pressed this Tick. Returns the entry chosen.
    pub fn tick(&mut self, fresh: Buttons) -> Option<EndChoice> {
        for (i, scale) in self.scales.iter_mut().enumerate() {
            *scale = if i == self.selected {
                *scale + (1.0 - *scale) / 3.0
            } else {
                IDLE_SCALE
            };
        }
        if fresh.contains(Buttons::DOWN) && self.selected < 2 {
            self.selected += 1;
        }
        if fresh.contains(Buttons::UP) && self.selected > 0 {
            self.selected -= 1;
        }
        if fresh.contains(Buttons::A) {
            let chosen = self.selected();
            self.selected = 0;
            return Some(chosen);
        }
        None
    }
}
