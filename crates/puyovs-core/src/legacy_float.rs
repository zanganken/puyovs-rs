//! The only floating point in `puyovs-core`. Everything else is integer, and
//! the crate's lints (`clippy::float_arithmetic`, and `disallowed-types` for
//! `f32`/`f64` in `crates/puyovs-core/clippy.toml`) reject floats anywhere
//! but here.
//!
//! Each function reproduces one Legacy expression whose rounding peers or
//! replays can see. Build 31 is a 32-bit x87 build (ADR 0008): it keeps
//! intermediates in extended precision, so its results are not always the
//! Legacy Source's `float` ones. Some are evaluated here in `f64`, as the
//! spec decides; the Mersenne Twister draw has an exact integer form, which
//! is used instead of floats, so that no platform can round it differently.
#![allow(clippy::float_arithmetic, clippy::disallowed_types)]

use crate::game::Color;

/// Legacy Rule `fever-attack-f64`: the attack a link sends, Legacy's
/// `m_eq` (`Player::destroyPuyos`):
/// `int(float(currentScore / targetPoint) * power * 3.f / float(div + 1))`.
///
/// `power` is 1 outside fever. In fever it is the Room's fever power,
/// stored by Legacy as the `float` `percent / 100.0f` (`Game::setRules`), so
/// 192 % is 1.91999996 and not 1.92. Build 31 evaluates the rest in x87
/// registers with no intermediate store; here that is `f64`, where the
/// Legacy Source's `float` chain would round 25 units at 192 % up to 48
/// instead of down to 47.
pub(crate) fn attack(score_units: i32, divider: i32, power_percent: i32) -> i32 {
    let power = f64::from(power_percent as f32 / 100.0_f32);
    (f64::from(score_units) * power * 3.0 / f64::from(divider + 1)) as i32
}

/// Legacy Rule `x87-mt-draw`: `int(n * genrand_real1())` for the Mersenne
/// Twister output `y`, an index below `n`.
///
/// `genrand_real1` is `y * (1.0 / 4294967295.0)`, a number in [0, 1]. In
/// `f64` the product with `n` comes out at exactly `y * n / (2^32 - 1)`,
/// rounded to the nearest representable value; Build 31's x87 code keeps
/// the reciprocal's rounding error in extended precision, so when the
/// division is exact (`y * n` a multiple of 2^32 - 1, `y > 0`) it lands just
/// below the whole number and truncates to one less. That gives
/// `floor(y * n / (2^32 - 1))`, minus 1 in that case, computed here without
/// floats. It also means the draw never reaches `n`.
pub(crate) fn mt_draw(y: u32, n: u32) -> u32 {
    const MAX: u64 = 0xffff_ffff;
    let p = u64::from(y) * u64::from(n);
    let q = (p / MAX) as u32;
    if y > 0 && p % MAX == 0 { q - 1 } else { q }
}

/// `LegacyPuyoRng::next(n)`: the x87 draw as a puyo colour, Red, Green,
/// Blue, Yellow, Purple for 0-4, and Red for anything larger. The fever
/// chain type is drawn this way too (see `fever-chain-type-collapse`).
pub(crate) fn mt_colour(y: u32, n: u32) -> Color {
    match mt_draw(y, n) {
        1 => Color::Green,
        2 => Color::Blue,
        3 => Color::Yellow,
        4 => Color::Purple,
        _ => Color::Red,
    }
}

/// `Player::nuisanceDropPattern`: the index into the Tsu garbage column bag
/// of `len` columns.
pub(crate) fn nuisance_bag_index(y: u32, len: usize) -> usize {
    mt_draw(y, len as u32) as usize
}
