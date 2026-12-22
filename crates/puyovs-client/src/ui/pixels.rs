//! Keeps neighbouring puyo sheet sprites meeting at any scale: node edges
//! on whole screen pixels, and sampling that stays inside each tile. Both
//! work on whatever sheet the skin loaded.

use super::arena::EffectSprite;
use crate::skin::ArenaSkin;
use bevy::prelude::*;

/// `rect`, in units of `scale` logical pixels, as logical pixels with every
/// edge on a whole screen pixel (`dpi` screen pixels per logical one).
/// Sprites that share an edge still share it afterwards: each edge is
/// rounded on its own, not from a rounded position plus a rounded size.
pub(crate) fn snap(rect: Rect, scale: f32, dpi: f32) -> Rect {
    // The nudge keeps two float routes to one edge from rounding apart.
    let edge = |v: f32| (v * scale * dpi + 1.0 / 128.0).round() / dpi;
    Rect {
        min: vec2(edge(rect.min.x), edge(rect.min.y)),
        max: vec2(edge(rect.max.x), edge(rect.max.y)),
    }
}

/// [`snap`] for a puyo on the field: its top edge is rounded up, never
/// down, so that rounding only ever adds to how far it reaches under the
/// puyo above ([`LINK_REACH`]).
pub(crate) fn snap_puyo(rect: Rect, scale: f32, dpi: f32) -> Rect {
    let mut out = snap(rect, scale, dpi);
    out.min.y = (rect.min.y * scale * dpi + 1.0 / 128.0).floor() / dpi;
    out
}

/// How far a puyo linked upwards reaches under the one above it, in field
/// pixels. The art leaves the two top rows of such a tile empty, so
/// Legacy's 2 px overlap only just covers them, and any rounding shows the
/// background between the two.
pub(crate) const LINK_REACH: f32 = 2.6;

/// The part of the sheet to draw `tile` from on a node `size` screen pixels
/// big, so that linear sampling never mixes in the neighbouring tile: an
/// enlarged tile's outermost screen pixels read its outermost texels'
/// centres. The inset is under half a texel, and none at the tile's size.
pub(crate) fn within_tile(tile: Rect, size: Vec2) -> Rect {
    let inset = |texels: f32, pixels: f32| {
        if pixels > texels {
            0.5 * (pixels - texels) / (pixels - 1.0)
        } else {
            0.0
        }
    };
    let by = vec2(inset(tile.width(), size.x), inset(tile.height(), size.y));
    Rect {
        min: tile.min + by,
        max: tile.max - by,
    }
}

/// The whole tile a [`within_tile`] rect was made from (sheet tiles lie on
/// whole texels).
pub(crate) fn logical_tile(rect: Rect) -> Rect {
    Rect {
        min: rect.min.round(),
        max: rect.max.round(),
    }
}

/// Keeps every sprite of the puyo sheet, the score's digits and the chain
/// word sampling within its tile, at the size it is drawn. The field
/// effects see to their own, as their transform sets their size.
pub(crate) fn keep_sampling_in_tiles(
    skin: Res<ArenaSkin>,
    mut sprites: Query<(&Node, &ComputedNode, &mut ImageNode), Without<EffectSprite>>,
) {
    let background = &skin.background;
    let sheets = [&skin.puyo, &background.score, &background.chain];
    if sheets.iter().all(|s| s.is_none()) {
        return;
    }
    for (node, computed, mut image) in &mut sprites {
        let (Val::Px(w), Val::Px(h)) = (node.width, node.height) else {
            continue;
        };
        let Some(rect) = image
            .rect
            .filter(|_| sheets.iter().any(|s| s.as_ref() == Some(&image.image)))
        else {
            continue;
        };
        let size = vec2(w, h) / computed.inverse_scale_factor();
        let inside = within_tile(logical_tile(rect), size);
        if rect != inside {
            image.rect = Some(inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Arena scales and display scale factors, mostly fractional.
    const SCALES: [f32; 6] = [1.0, 1.4083333, 1.4583334, 1.6, 2.25, 0.33333334];
    const DPI: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

    /// Field puyos are 32 by about 30 units, 30 apart across and 28 down:
    /// neighbours overlap by about 2 units, and never leave a pixel between
    /// them, down to an eighth of the arena's size.
    #[test]
    fn neighbouring_puyos_overlap_at_every_scale() {
        for s in SCALES.into_iter().chain([0.125, 0.2]) {
            for dpi in DPI {
                for i in 0..11 {
                    let cell = |c: i32| {
                        let (x, bottom) = (5.0 + 30.0 * c as f32, 28.0 * (12 - c) as f32);
                        snap(Rect::new(x, bottom - 30.015, x + 32.0, bottom), s, dpi)
                    };
                    let (a, b) = (cell(i), cell(i + 1));
                    let across = (a.max.x - b.min.x) * dpi;
                    let down = (b.max.y - a.min.y) * dpi;
                    for overlap in [across, down] {
                        assert!(
                            overlap > -1e-3 && (overlap - 2.0 * s * dpi).abs() < 1.1,
                            "scale {s} dpi {dpi} cell {i}: {overlap}"
                        );
                    }
                    let px = a.max.x * dpi;
                    assert!((px - px.round()).abs() < 1e-3, "{px}");
                }
            }
        }
    }

    /// A tile linked upwards may be empty in its first two rows (red's,
    /// yellow's and purple's are). Below the upper puyo's bottom edge the
    /// first screen row must read a full row: texel 2.5 or further down.
    #[test]
    fn linked_puyos_join_down_a_column_at_every_scale() {
        for scale in SCALES {
            for seat in [1.0, 1.0 / 2.0, 1.0 / 3.0] {
                for dpi in DPI {
                    for row in 1..12 {
                        let edge = 28.0 * row as f32 * seat;
                        let lower = Rect::new(
                            0.0,
                            edge - LINK_REACH * seat,
                            32.0 * seat,
                            edge + 28.0 * seat,
                        );
                        let lower = snap_puyo(lower, scale, dpi);
                        let upper = snap(Rect::new(0.0, 0.0, 1.0, edge), scale, dpi);
                        let height = lower.height() * dpi;
                        let tile = Rect::new(0.0, 0.0, 32.0, 32.0);
                        let read = within_tile(tile, Vec2::splat(height));
                        let k = (upper.max.y - lower.min.y) * dpi;
                        let texel = read.min.y + (k + 0.5) * read.height() / height;
                        assert!(
                            texel > 2.49,
                            "scale {scale} seat {seat} dpi {dpi} row {row}: {texel}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn edge_pixels_sample_no_further_out_than_the_edge_texels_centres() {
        let tile = Rect::new(128.0, 0.0, 160.0, 32.0);
        for width in [33.0, 45.0, 51.0, 52.0, 72.0, 144.0] {
            let r = within_tile(tile, Vec2::splat(width));
            // The texel the first and last screen pixel's centre reads.
            let first = r.min.x + 0.5 * r.width() / width;
            let last = r.max.x - 0.5 * r.width() / width;
            assert!((first - 128.5).abs() < 1e-3, "{width}: {first}");
            assert!((last - 159.5).abs() < 1e-3, "{width}: {last}");
            // The inset is under half a texel, so the tile can be read back.
            assert_eq!(logical_tile(r), tile, "{width}");
        }
    }

    #[test]
    fn a_sprite_drawn_at_its_own_size_or_smaller_is_left_alone() {
        let tile = Rect::new(0.0, 0.0, 32.0, 32.0);
        for width in [0.0, 1.0, 16.0, 32.0] {
            assert_eq!(within_tile(tile, Vec2::splat(width)), tile);
        }
    }
}
