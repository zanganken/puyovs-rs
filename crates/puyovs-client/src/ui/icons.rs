//! The shell's icons, drawn once at startup from signed distance functions
//! into white images that UI nodes tint (`ImageNode::color`).
//!
//! The prototype stands emoji in for the rail's icons (▶ 💬 ⟲ ☖ ⚙), which
//! neither bundled font has. Each icon here is drawn after its glyph, on a
//! 24-unit grid, at 48 px so it stays sharp on high-DPI screens.

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// ▶ Play.
    Play,
    /// 💬 Rooms.
    Chat,
    /// ⟲ Replays.
    Replays,
    /// ☖ Offline.
    Offline,
    /// ⚙ Settings.
    Settings,
    /// The select's down chevron.
    Chevron,
    /// A checkbox's tick.
    Check,
}

impl Icon {
    pub const ALL: [Icon; 7] = [
        Icon::Play,
        Icon::Chat,
        Icon::Replays,
        Icon::Offline,
        Icon::Settings,
        Icon::Chevron,
        Icon::Check,
    ];

    /// Signed distance from `p` (24-unit grid, y down) to the icon's ink.
    fn distance(self, p: Vec2) -> f32 {
        match self {
            Icon::Play => polygon(p, &[vec2(7.0, 4.0), vec2(20.0, 12.0), vec2(7.0, 20.0)]),
            Icon::Chat => {
                let body = rounded_box(p - vec2(12.0, 10.0), vec2(9.0, 6.5), 4.0);
                let tail = polygon(p, &[vec2(7.0, 15.0), vec2(12.0, 15.0), vec2(6.5, 21.0)]);
                body.min(tail)
            }
            Icon::Replays => {
                let c = vec2(12.0, 12.5);
                let d = p - c;
                // A ring with a gap from 10 to 12 o'clock (the arrow's start).
                let angle = d.y.atan2(d.x); // 0 = east, positive = clockwise (y down)
                let ring = (d.length() - 7.5).abs() - 1.2;
                let in_gap = (-PI * 0.95..-PI * 0.55).contains(&angle);
                let ring = if in_gap { f32::MAX } else { ring };
                let tip = c + Vec2::from_angle(-PI * 0.95) * 7.5;
                let head = polygon(
                    p,
                    &[
                        tip + vec2(-3.8, -0.6),
                        tip + vec2(3.4, -0.6),
                        tip + vec2(-0.2, 4.2),
                    ],
                );
                ring.min(head)
            }
            Icon::Offline => {
                let piece = [
                    vec2(12.0, 3.0),
                    vec2(18.5, 6.5),
                    vec2(20.0, 21.0),
                    vec2(4.0, 21.0),
                    vec2(5.5, 6.5),
                ];
                polygon(p, &piece).abs() - 1.1
            }
            Icon::Settings => {
                let d = p - vec2(12.0, 12.0);
                let teeth = 8.0;
                let sector = TAU / teeth;
                let a = d.y.atan2(d.x).rem_euclid(sector) - sector / 2.0;
                let local = Vec2::from_angle(a) * d.length();
                let tooth = rounded_box(local - vec2(8.5, 0.0), vec2(2.2, 1.9), 0.6);
                let wheel = d.length() - 7.0;
                let hole = 3.0 - d.length();
                wheel.min(tooth).max(hole)
            }
            Icon::Chevron => {
                polyline(p, &[vec2(6.0, 9.0), vec2(12.0, 15.0), vec2(18.0, 9.0)]) - 1.4
            }
            Icon::Check => polyline(p, &[vec2(5.0, 12.5), vec2(10.0, 17.5), vec2(19.0, 7.0)]) - 1.6,
        }
    }

    /// The icon as a white image with antialiased alpha.
    pub fn image(self) -> Image {
        const SIZE: u32 = 48;
        let scale = SIZE as f32 / 24.0;
        let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let p = vec2(x as f32 + 0.5, y as f32 + 0.5) / scale;
                let coverage = (0.5 - self.distance(p) * scale).clamp(0.0, 1.0);
                data.extend_from_slice(&[255, 255, 255, (coverage * 255.0).round() as u8]);
            }
        }
        Image::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }
}

/// Distance to a rounded box centred at the origin.
fn rounded_box(p: Vec2, half: Vec2, r: f32) -> f32 {
    let q = p.abs() - half + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r
}

fn segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (pa, ba) = (p - a, b - a);
    let h = (pa.dot(ba) / ba.dot(ba)).clamp(0.0, 1.0);
    (pa - ba * h).length()
}

fn polyline(p: Vec2, points: &[Vec2]) -> f32 {
    points
        .windows(2)
        .map(|w| segment(p, w[0], w[1]))
        .fold(f32::MAX, f32::min)
}

/// Signed distance to a closed polygon: negative inside.
fn polygon(p: Vec2, v: &[Vec2]) -> f32 {
    let mut d = (p - v[0]).length_squared();
    let mut sign = 1.0;
    let mut j = v.len() - 1;
    for i in 0..v.len() {
        let e = v[j] - v[i];
        let w = p - v[i];
        let b = w - e * (w.dot(e) / e.dot(e)).clamp(0.0, 1.0);
        d = d.min(b.length_squared());
        let c = [p.y >= v[i].y, p.y < v[j].y, e.x * w.y > e.y * w.x];
        if c.iter().all(|&x| x) || c.iter().all(|&x| !x) {
            sign = -sign;
        }
        j = i;
    }
    sign * d.sqrt()
}

/// Every icon's image.
#[derive(Resource, Debug, Clone)]
pub struct Icons(HashMap<Icon, Handle<Image>>);

impl Icons {
    pub fn get(&self, icon: Icon) -> Handle<Image> {
        self.0[&icon].clone()
    }
}

pub(crate) fn draw_icons(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let icons = Icon::ALL
        .iter()
        .map(|&icon| (icon, images.add(icon.image())))
        .collect();
    commands.insert_resource(Icons(icons));
}
