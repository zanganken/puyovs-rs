//! Keeps neighbouring puyo sheet sprites meeting at any scale: node edges
//! on whole screen pixels, and sampling that stays inside each tile. Both
//! work on whatever sheet the skin loaded.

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

/// The part of the sheet to draw `tile` from on a node `size` screen pixels
/// big, so that linear sampling never mixes in the neighbouring tile: an
/// enlarged tile's outermost screen pixels read its outermost texels'
/// centres. The inset is under half a texel, and none at the tile's size.
fn within_tile(tile: Rect, size: Vec2) -> Rect {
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

/// Keeps every puyo sheet sprite's sampling within its tile, at the size it
/// is drawn.
pub(crate) fn keep_sampling_in_tiles(
    skin: Res<ArenaSkin>,
    mut sprites: Query<(&Node, &ComputedNode, &mut ImageNode)>,
) {
    let Some(sheet) = &skin.puyo else { return };
    for (node, computed, mut image) in &mut sprites {
        let (Val::Px(w), Val::Px(h)) = (node.width, node.height) else {
            continue;
        };
        let Some(rect) = image.rect.filter(|_| image.image == *sheet) else {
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

    #[test]
    fn neighbouring_sprites_share_an_edge_on_a_whole_pixel() {
        for s in SCALES {
            for dpi in DPI {
                for col in 0..5 {
                    let cell = |c: i32| {
                        let x = 32.0 * c as f32 * s;
                        snap(Rect::new(x, 0.0, x + 32.0 * s, 32.0 * s), 1.0, dpi)
                    };
                    let (a, b) = (cell(col), cell(col + 1));
                    assert_eq!(a.max.x, b.min.x, "scale {s} dpi {dpi} col {col}");
                    let px = a.max.x * dpi;
                    assert!((px - px.round()).abs() < 1e-3, "{px}");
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
