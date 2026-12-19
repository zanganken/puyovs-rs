//! The only floating point in `puyovs-core`. Everything else is integer, and
//! the crate's lints (`clippy::float_arithmetic`, and `disallowed-types` for
//! `f32`/`f64` in `crates/puyovs-core/clippy.toml`) reject floats anywhere
//! but here.
//!
//! Each function reproduces one Legacy expression whose rounding peers or
//! replays can see.
#![allow(clippy::float_arithmetic, clippy::disallowed_types)]

/// The attack a link sends, Legacy's `m_eq` outside fever
/// (`Player::destroyPuyos`):
/// `int(float(currentScore / targetPoint) * power * 3.f / float(div + 1))`
/// with `power` 1.
///
/// Build 31 is an x87 build that keeps the intermediates in extended
/// precision, so the expression is evaluated in `f64` (ADR 0008).
pub(crate) fn attack(score_units: i32, divider: i32) -> i32 {
    let power = 1.0_f64;
    (f64::from(score_units) * power * 3.0 / f64::from(divider + 1)) as i32
}
