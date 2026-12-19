//! The Local Seat's falling piece and its Button counters
//! (`Puyolib/MovePuyo.cpp`, `Controller.cpp`).
//!
//! Own-piece movement is free to differ from Legacy wherever peers can't
//! see it. It starts from Legacy's code and constants; the visible parts are
//! the Legacy Rules named on the items below.

use super::field::Field;
use super::{Buttons, Color, PieceShape};
use crate::message::Move;

/// Legacy `RuleSet::m_fastDrop`: fall-counter units added per Tick of soft
/// drop. 100 units are one row.
const FAST_DROP: i32 = 48;
/// Legacy `Player::m_dropSpeed`: fall-counter units added every Tick.
const DROP_SPEED: i32 = 2;
/// DAS: the held count from which a direction repeats (`> 8`), every 2.
const DAS_REPEAT_AFTER: i32 = 8;

/// Spawn cell of the axis puyo: `((gridX - 1) / 2, gridY - 4)`.
pub(crate) const SPAWN: (i32, i32) = (2, 11);
/// Legacy marks the unused coordinates of a doublet or triplet with -10.
const UNUSED: (i32, i32) = (-10, -10);

/// How many consecutive Ticks each Button has been held (`Controller`),
/// 0 when released. A count of 1 is a press.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Controls {
    pub(crate) up: i32,
    pub(crate) down: i32,
    pub(crate) left: i32,
    pub(crate) right: i32,
    pub(crate) a: i32,
    pub(crate) b: i32,
}

impl Controls {
    /// `Controller::setState`, once per Tick before the Seat plays.
    pub(crate) fn sample(&mut self, held: Buttons) {
        fn count(c: &mut i32, on: bool) {
            *c = if on { *c + 1 } else { 0 };
        }
        count(&mut self.up, held.contains(Buttons::UP));
        count(&mut self.down, held.contains(Buttons::DOWN));
        count(&mut self.left, held.contains(Buttons::LEFT));
        count(&mut self.right, held.contains(Buttons::RIGHT));
        count(&mut self.a, held.contains(Buttons::A));
        count(&mut self.b, held.contains(Buttons::B));
    }

    /// `Controller::release`: every Button counts as released, so one still
    /// held is pressed again next Tick.
    pub(crate) fn release(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) shape: PieceShape,
    /// Legacy `m_pos[0..4]`: the axis first.
    pub(crate) pos: [(i32, i32); 4],
    /// 0 up, 1 right, 2 down, 3 left: where the second puyo sits.
    pub(crate) rotation: u32,
    pub(crate) color1: Color,
    pub(crate) color2: Color,
    pub(crate) color_big: Color,
    /// 0..100 towards the next row down.
    pub(crate) fall_counter: i32,
    pub(crate) rotate_counter: i32,
    pub(crate) flip_counter: i32,
    flip: bool,
    drop_counter: i32,
    hold_counter: i32,
}

/// What the movement Tick asks the Seat to do.
pub(crate) struct MoveResult {
    /// Soft drop scored this many points (`m_scoreVal` and `m_dropBonus`).
    pub(crate) drop_points: i32,
    /// The piece locked: end the MOVE Phase.
    pub(crate) locked: bool,
    /// The piece was quick-dropped from these two cells.
    pub(crate) quick_dropped: Option<[(i32, i32); 2]>,
}

impl Piece {
    pub(crate) fn new() -> Self {
        Self {
            shape: PieceShape::Doublet,
            pos: [SPAWN, (0, 0), UNUSED, UNUSED],
            rotation: 0,
            color1: Color::Red,
            color2: Color::Red,
            color_big: Color::Red,
            fall_counter: 0,
            rotate_counter: 0,
            flip_counter: 0,
            flip: false,
            drop_counter: 0,
            hold_counter: 0,
        }
    }

    /// `MovePuyo::prepare`. The second puyo keeps its old cell until the
    /// next `set_rotation`, as in Legacy.
    pub(crate) fn prepare(&mut self, color1: Color, color2: Color) {
        self.shape = PieceShape::Doublet;
        self.rotation = 0;
        self.pos[2] = UNUSED;
        self.pos[3] = UNUSED;
        self.pos[0] = SPAWN;
        self.drop_counter = 0;
        self.fall_counter = 0;
        self.flip_counter = 0;
        self.rotate_counter = 0;
        self.color1 = color1;
        self.color2 = color2;
        self.color_big = color1;
    }

    /// Legacy Rule `own-piece-orientation`: rotation 0 puts the second puyo
    /// above the axis, 1 right, 2 below, 3 left (`MovePuyo::setRotation`).
    fn set_rotation(&mut self) {
        let (x, y) = self.pos[0];
        self.pos[1] = match self.rotation {
            0 => (x, y + 1),
            1 => (x + 1, y),
            2 => (x, y - 1),
            _ => (x - 1, y),
        };
    }

    /// `isAnyTouching`.
    fn touching(&self, field: &Field, dx: i32, dy: i32) -> bool {
        if self
            .pos
            .iter()
            .any(|&(x, y)| !field.is_empty(x + dx, y + dy))
        {
            return true;
        }
        // A sideways move is blocked by a puyo beside the row above until
        // the piece is nearly down a row.
        dx != 0
            && self.fall_counter < 90
            && self
                .pos
                .iter()
                .any(|&(x, y)| !field.is_empty(x + dx, y + 1))
    }

    /// `MovePuyo::move` for a Local Seat: runs every Tick, steering only in
    /// the MOVE Phase.
    pub(crate) fn tick(
        &mut self,
        field: &Field,
        ctl: &mut Controls,
        moving: bool,
        quick_drop: bool,
    ) -> MoveResult {
        let mut drop_points = 0;
        let mut quick_dropped = None;
        if moving {
            self.shift(field, ctl);
            if quick_drop && ctl.up == 1 {
                quick_dropped = Some(self.quick_drop(field));
            }
            drop_points = self.fall(field, ctl);
        }
        if ctl.down == 0 || !moving {
            self.hold_counter = 0;
        }
        if moving {
            self.rotate(field, ctl);
        }
        self.set_rotation();
        self.rotate_counter -= self.rotate_counter.signum();
        self.flip_counter -= self.flip_counter.signum();
        if self.flip_counter == 0 {
            self.flip = false;
        }
        self.arm_flip(field, ctl);

        let mut locked = false;
        if moving {
            if self.fall_counter > 90 && self.touching(field, 0, -1) {
                self.drop_counter += 1;
            }
            locked = self.drop_counter > 90;
        }
        MoveResult {
            drop_points,
            locked,
            quick_dropped,
        }
    }

    /// Legacy Rule `quick-drop`: with the room option on, pressing Up drops
    /// the piece straight to the floor, scoring nothing, and locks it this
    /// Tick. All four of Legacy's cells fall, so a doublet's unused cells
    /// leave (-10, -10) and go below it in its `p`
    /// (`MovePuyo::setSpriteY`). Returns the cells it fell from, for `q`.
    fn quick_drop(&mut self, field: &Field) -> [(i32, i32); 2] {
        self.set_rotation();
        let from = [self.pos[0], self.pos[1]];
        self.drop_counter = 100;
        self.hold_counter = 1;
        for _ in 0..super::BOARD_HEIGHT {
            if !self.touching(field, 0, -1) {
                for p in &mut self.pos {
                    p.1 -= 1;
                }
            }
        }
        from
    }

    /// Legacy Rule `das`: a direction moves on the Tick it is pressed, then
    /// again from the 10th held Tick every 2 Ticks, and only while the
    /// opposite direction is released (`MovePuyo::moveSpriteX`).
    fn shift(&mut self, field: &Field, ctl: &Controls) {
        if ctl.right == 1 && !self.touching(field, 1, 0) {
            self.pos[0].0 += 1;
        }
        if ctl.left == 1 && !self.touching(field, -1, 0) {
            self.pos[0].0 -= 1;
        }
        if ctl.right > DAS_REPEAT_AFTER
            && ctl.right % 2 == 0
            && ctl.left == 0
            && !self.touching(field, 1, 0)
        {
            self.pos[0].0 += 1;
        }
        if ctl.left > DAS_REPEAT_AFTER
            && ctl.left % 2 == 0
            && ctl.right == 0
            && !self.touching(field, -1, 0)
        {
            self.pos[0].0 -= 1;
        }
        self.set_rotation();
    }

    /// Gravity and Legacy Rule `soft-drop` (`MovePuyo::setSpriteY`): Down
    /// adds `fastDrop` per Tick unless Left or Right is held (holding into
    /// a wall or stack still drops fast). Returns the drop points scored.
    fn fall(&mut self, field: &Field, ctl: &Controls) -> i32 {
        let mut points = 0;
        if self.fall_counter < 100 {
            self.fall_counter += DROP_SPEED;
        }
        let below = self.touching(field, 0, -1);
        if ctl.down > 0 && self.fall_counter >= 100 && !below {
            points += 1;
        }
        if self.fall_counter >= 100 && !below {
            self.fall_counter -= 100;
            self.pos[0].1 -= 1;
            self.pos[1].1 -= 1;
        }
        if ctl.down > 0 && self.fall_counter < 100 {
            let fast = match (ctl.left > 0, ctl.right > 0) {
                (false, false) => true,
                (false, true) => self.touching(field, 1, 0),
                (true, false) => self.touching(field, -1, 0),
                (true, true) => false,
            };
            if fast {
                self.fall_counter += FAST_DROP;
            }
        }
        let below = self.touching(field, 0, -1);
        if ctl.down > 0 && self.fall_counter >= 100 && below && self.hold_counter > 0 {
            self.drop_counter = 100;
        }
        if ctl.down > 0 && self.fall_counter >= 100 && below {
            self.fall_counter = 100;
            points += 1;
            self.hold_counter = 1;
        }
        points
    }

    /// Rotations, kicks and the double-tap flip (`MovePuyo::setSpriteAngle`).
    fn rotate(&mut self, field: &Field, ctl: &mut Controls) {
        let empty = |p: &Self, dx: i32, dy: i32| field.is_empty(p.pos[0].0 + dx, p.pos[0].1 + dy);

        // Clockwise: the cell the second puyo turns into must be empty.
        let (dx, dy) = [(1, 0), (0, -1), (-1, 0), (0, 1)][self.rotation as usize];
        if ctl.a == 1 && empty(self, dx, dy) {
            self.rotation = (self.rotation + 1) % 4;
            self.rotate_counter = -8;
            ctl.a += 1;
        }
        let (dx, dy) = [(-1, 0), (0, 1), (1, 0), (0, -1)][self.rotation as usize];
        if ctl.b == 1 && empty(self, dx, dy) {
            self.rotation = (self.rotation + 3) % 4;
            self.rotate_counter = 8;
            ctl.b += 1;
        }

        // Up-kick between two walls (the "7 rule").
        let walled = !empty(self, 1, 0) && !empty(self, -1, 0);
        if ctl.a == 1 && self.rotation == 0 && empty(self, 1, 1) && walled {
            self.pos[0].1 += 1;
            self.rotation = 1;
            self.rotate_counter = -8;
            ctl.a += 1;
            self.kicked_up();
        }
        let walled = !empty(self, 1, 0) && !empty(self, -1, 0);
        if ctl.b == 1 && self.rotation == 0 && empty(self, -1, 1) && walled {
            self.pos[0].1 += 1;
            self.rotation = 3;
            self.rotate_counter = 8;
            ctl.b += 1;
            self.kicked_up();
        }

        // Wall kicks.
        if ctl.a == 1 && self.rotation == 0 && !empty(self, 1, 0) && empty(self, -1, 0) {
            ctl.a += 1;
            self.pos[0].0 -= 1;
            self.rotate_counter = -8;
            self.rotation = 1;
        }
        if ctl.b == 1 && self.rotation == 2 && !empty(self, 1, 0) && empty(self, -1, 0) {
            ctl.b += 1;
            self.pos[0].0 -= 1;
            self.rotate_counter = 8;
            self.rotation = 1;
        }
        if ctl.a == 1 && self.rotation == 2 && empty(self, 1, 0) && !empty(self, -1, 0) {
            ctl.a += 1;
            self.pos[0].0 += 1;
            self.rotate_counter = -8;
            self.rotation = 3;
        }
        if ctl.b == 1 && self.rotation == 0 && empty(self, 1, 0) && !empty(self, -1, 0) {
            ctl.b += 1;
            self.pos[0].0 += 1;
            self.rotate_counter = 8;
            self.rotation = 3;
        }

        // Ground kicks.
        if ctl.a == 1 && self.rotation == 1 && empty(self, 0, 1) && !empty(self, 0, -1) {
            ctl.a += 1;
            self.pos[0].1 += 1;
            self.rotate_counter = -8;
            self.rotation = 2;
            self.kicked_up();
        }
        if ctl.b == 1 && self.rotation == 3 && empty(self, 0, 1) && !empty(self, 0, -1) {
            ctl.b += 1;
            self.pos[0].1 += 1;
            self.rotate_counter = 8;
            self.rotation = 2;
            self.kicked_up();
        }

        // Flip: the second press of a double tap between two walls.
        let walled = !empty(self, 1, 0) && !empty(self, -1, 0);
        if ctl.a == 1 && !self.flip && self.flip_counter > 0 && walled && empty(self, 0, -1) {
            self.flip_counter = -8;
            self.flip = true;
            self.rotation = self.rotation.abs_diff(2);
        }
        if ctl.b == 1 && !self.flip && self.flip_counter < 0 && walled && empty(self, 0, -1) {
            self.flip_counter = 8;
            self.flip = true;
            self.rotation = self.rotation.abs_diff(2);
        }
        // Flip with a ground kick.
        let walled = !empty(self, 1, 0) && !empty(self, -1, 0);
        if ctl.a == 1
            && !self.flip
            && self.rotation == 0
            && self.flip_counter > 0
            && walled
            && !empty(self, 0, -1)
        {
            self.flip_counter = -8;
            self.flip = true;
            self.rotation = self.rotation.abs_diff(2);
            self.pos[0].1 += 1;
            self.kicked_up();
        }
        if ctl.b == 1
            && !self.flip
            && self.rotation == 0
            && self.flip_counter < 0
            && walled
            && !empty(self, 0, -1)
        {
            self.flip_counter = 8;
            self.flip = true;
            self.rotation = self.rotation.abs_diff(2);
            self.pos[0].1 += 1;
            self.kicked_up();
        }
    }

    fn kicked_up(&mut self) {
        self.fall_counter = 60;
        self.drop_counter += 10;
    }

    /// The first tap between two walls arms the flip (runs in every Phase,
    /// as Legacy's does).
    fn arm_flip(&mut self, field: &Field, ctl: &Controls) {
        if self.shape != PieceShape::Doublet || self.drop_counter >= 90 {
            return;
        }
        let (x, y) = self.pos[0];
        let walled = !field.is_empty(x + 1, y) && !field.is_empty(x - 1, y);
        if ctl.a == 1 && !self.flip && self.flip_counter <= 0 && walled {
            self.flip_counter = 20;
        }
        if ctl.b == 1 && !self.flip && self.flip_counter >= 0 && walled {
            self.flip_counter = -20;
        }
    }

    /// A Remote Seat's `m`: the peer's piece as it moves, shown and nothing
    /// else. Peer values are clamped so that a wild one cannot upset the
    /// movement code.
    pub(crate) fn mirror(&mut self, m: &Move) {
        let clamp = |(x, y): (i32, i32)| (x.clamp(-10, 20), y.clamp(-10, 20));
        self.pos = m.positions.map(clamp);
        self.rotation = m.rotation.rem_euclid(4) as u32;
        self.rotate_counter = m.rotate_counter.clamp(-8, 8);
        self.flip_counter = m.flip_counter.clamp(-20, 20);
        self.fall_counter = m.fall_counter.clamp(0, 100);
    }

    /// Cells and colours of the piece as placed by `createPuyo` (doublet).
    pub(crate) fn cells(&self) -> [((i32, i32), Color); 2] {
        [(self.pos[0], self.color1), (self.pos[1], self.color2)]
    }
}
