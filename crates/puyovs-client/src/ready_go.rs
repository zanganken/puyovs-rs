//! Legacy's READY / GO at the start of every round: the background
//! folder's `ready.xml` (`readygo`), which Legacy loads at the arena's
//! centre (`Game.cpp:323`), restarts whenever the players are reset
//! (`Player.cpp:252`), plays one step per Tick (`Game.cpp:553`) and draws
//! over the fields (`Game.cpp:725`).
//!
//! The script is fixed here rather than read from the XML: READY fades in
//! over 10 Ticks while dropping 240 px onto the centre with an elastic
//! wobble (40 Ticks), squashes flat from Tick 80, and at Tick 100 gives way
//! to GO, which springs in (60 Ticks) and fades out from Tick 170. The
//! animation is over after 180 Ticks (`3 * 60`). The first piece comes
//! after the core's 120 Ticks of get-ready, as in Legacy.

use bevy::math::{Rect, Vec2, vec2};
use std::f64::consts::PI;

/// Where the animation is drawn: the 640×480 arena's centre.
pub const CENTRE: Vec2 = Vec2::new(320.0, 240.0);
/// `ready.png`: 280×148, centred on (140, 74).
pub const READY_SIZE: Vec2 = Vec2::new(280.0, 148.0);
pub const READY_CENTRE: Vec2 = Vec2::new(140.0, 74.0);
/// `go.png`: 197×112, centred on (100, 56).
pub const GO_SIZE: Vec2 = Vec2::new(197.0, 112.0);
pub const GO_CENTRE: Vec2 = Vec2::new(100.0, 56.0);
/// The animation's length in Ticks (`Game.cpp:323`, `3 * 60`).
pub const READY_GO_TICKS: u32 = 180;

/// One sprite's state: opacity, offset from [`CENTRE`] (the path
/// position) and scale about its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub alpha: f32,
    pub offset: Vec2,
    pub scale: Vec2,
}

impl Look {
    /// `Animation::resetSprites`: transparent, unmoved, unscaled.
    const RESET: Look = Look {
        alpha: 0.0,
        offset: Vec2::ZERO,
        scale: Vec2::ONE,
    };
}

/// Both sprites at one moment of the animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub ready: Look,
    pub go: Look,
}

/// The script's two sounds (`ready.wav`, `go.wav` in the same folder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyGoSound {
    Ready,
    Go,
}

/// `Animation::getLocalTimer`'s tween types used by `ready.xml`.
enum Tween {
    Linear,
    Cubic,
    Elastic { alpha: f64, beta: f64 },
}

/// One animated property: from `start` for `duration` Ticks.
struct Key {
    start: u32,
    duration: u32,
    tween: Tween,
    from: f64,
    to: f64,
}

impl Key {
    /// The value at `t`, if the key has started; it holds its end value
    /// once over (Legacy skips finished keys, keeping the last one set).
    fn at(&self, t: u32) -> Option<f32> {
        if t < self.start {
            return None;
        }
        let u =
            (f64::from(t.min(self.start + self.duration) - self.start)) / f64::from(self.duration);
        let (s, e) = (self.from, self.to);
        let v = match self.tween {
            Tween::Linear => (e - s) * u + s,
            Tween::Cubic => (e - s) * u * u * u + s,
            Tween::Elastic { alpha, beta } => {
                let k = (e - s) / (alpha.exp() - 1.0);
                k * (beta * u * 2.0 * PI).cos() * (alpha * u).exp() + s - k
            }
        };
        Some(v as f32)
    }
}

/// The last started key's value, or `reset`.
fn apply(keys: &[Key], t: u32, reset: f32) -> f32 {
    keys.iter().rev().find_map(|k| k.at(t)).unwrap_or(reset)
}

const fn key(start: u32, duration: u32, tween: Tween, from: f64, to: f64) -> Key {
    Key {
        start,
        duration,
        tween,
        from,
        to,
    }
}

/// The animation at time `t` (0 to 179), or `None` once it is over.
pub fn frame(t: u32) -> Option<Frame> {
    if t >= READY_GO_TICKS {
        return None;
    }
    use Tween::*;
    let ready_alpha = [key(0, 10, Linear, 0.0, 1.0), key(100, 1, Linear, 1.0, 0.0)];
    // `move` along "movedown", (0, -240) to (0, 0); Legacy extrapolates the
    // path past its ends, so the overshoot goes below the centre.
    let ready_drop = [key(
        0,
        40,
        Elastic {
            alpha: -4.0,
            beta: 1.0,
        },
        0.0,
        1.0,
    )];
    let ready_sx = [key(80, 20, Cubic, 1.0, 2.0)];
    let ready_sy = [key(80, 20, Cubic, 1.0, 0.0)];
    let go_alpha = [
        key(100, 10, Linear, 0.0, 1.0),
        key(170, 10, Linear, 1.0, 0.0),
    ];
    let go_sx = [key(
        100,
        60,
        Elastic {
            alpha: -3.0,
            beta: 2.0,
        },
        2.0,
        1.0,
    )];
    let go_sy = [key(
        100,
        60,
        Elastic {
            alpha: -3.0,
            beta: 2.0,
        },
        0.0,
        1.0,
    )];
    let drop = ready_drop.iter().rev().find_map(|k| k.at(t));
    let ready = Look {
        alpha: apply(&ready_alpha, t, Look::RESET.alpha),
        offset: drop.map_or(Vec2::ZERO, |x| vec2(0.0, -240.0 + 240.0 * x)),
        scale: vec2(apply(&ready_sx, t, 1.0), apply(&ready_sy, t, 1.0)),
    };
    let go = Look {
        alpha: apply(&go_alpha, t, Look::RESET.alpha),
        offset: Vec2::ZERO,
        scale: vec2(apply(&go_sx, t, 1.0), apply(&go_sy, t, 1.0)),
    };
    Some(Frame { ready, go })
}

/// The animation drawn after the round's Tick `tick`: Legacy prepares it
/// and plays its time 0 within the Tick that resets the players.
pub fn at_tick(tick: u32) -> Option<Frame> {
    frame(tick.saturating_sub(1))
}

/// The sound the script starts at time `t`.
pub fn sound(t: u32) -> Option<ReadyGoSound> {
    match t {
        0 => Some(ReadyGoSound::Ready),
        100 => Some(ReadyGoSound::Go),
        _ => None,
    }
}

/// Where a sprite of `size` centred on `centre` is drawn, in arena units.
fn rect(look: &Look, size: Vec2, centre: Vec2) -> Rect {
    let min = CENTRE + look.offset - centre * look.scale;
    Rect::from_corners(min, min + size * look.scale)
}

/// READY's rectangle in arena units.
pub fn ready_rect(look: &Look) -> Rect {
    rect(look, READY_SIZE, READY_CENTRE)
}

/// GO's rectangle in arena units.
pub fn go_rect(look: &Look) -> Rect {
    rect(look, GO_SIZE, GO_CENTRE)
}
