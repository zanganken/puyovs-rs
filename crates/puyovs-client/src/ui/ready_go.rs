//! READY / GO over the arena at the start of every round
//! ([`crate::ready_go`]), stepped by the round's Ticks.
//!
//! Legacy draws it over everything, hiding the bottom of the next holders
//! and the next-next pair. Here the same animation, at the same place and
//! scale, is drawn over the fields but under every next holder
//! ([`super::arena::HOLDER_Z`]), so the next pairs stay in view.
//!
//! Without the background's `ready.png` / `go.png` the words are drawn as
//! text.

use super::arena::{ARENA, ArenaRect, ArenaText};
use super::theme;
use crate::play::ArenaMatch;
use crate::ready_go::{self, GO_SIZE, Look, READY_SIZE};
use crate::skin::ArenaSkin;
use bevy::prelude::*;

/// READY / GO's place in the arena's stack: over the fields, under the
/// next holders.
pub const READY_GO_Z: ZIndex = ZIndex(1);

/// The READY or GO sprite.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyGoSprite {
    Ready,
    Go,
}

/// Adds READY / GO to the arena `root`.
pub fn spawn_ready_go(commands: &mut Commands, root: Entity, skin: &ArenaSkin) {
    let layer = commands
        .spawn((
            ChildOf(root),
            READY_GO_Z,
            ArenaRect::new(0.0, 0.0, ARENA.x, ARENA.y),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let bg = &skin.background;
    for (which, image, size, text, color) in [
        (
            ReadyGoSprite::Ready,
            &bg.ready,
            READY_SIZE,
            "READY",
            Color::srgb_u8(0xc8, 0xf0, 0x8a),
        ),
        (
            ReadyGoSprite::Go,
            &bg.go,
            GO_SIZE,
            "GO",
            Color::srgb_u8(0x6a, 0xe0, 0x4a),
        ),
    ] {
        let mut sprite = commands.spawn((
            ChildOf(layer),
            which,
            ArenaRect::new(0.0, 0.0, size.x, size.y),
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ));
        match image {
            Some(h) => {
                sprite.insert(ImageNode::new(h.clone()));
            }
            None => {
                sprite.with_child((
                    Text::new(text),
                    ArenaText(size.y * 0.6),
                    theme::font_weight(size.y * 0.6, 900),
                    TextColor(color),
                    UiTransform::IDENTITY,
                ));
            }
        }
    }
}

/// Places, scales and fades both sprites for the round's current Tick.
#[allow(clippy::type_complexity)]
fn draw_ready_go(
    arena: Option<Res<ArenaMatch>>,
    mut sprites: Query<(
        &ReadyGoSprite,
        &mut Node,
        &mut ArenaRect,
        Option<&mut ImageNode>,
        Option<&Children>,
    )>,
    mut texts: Query<(&mut TextColor, &mut UiTransform)>,
) {
    let frame = arena.and_then(|a| ready_go::at_tick(a.current().view().tick()));
    for (which, mut node, mut rect, image, children) in &mut sprites {
        let look: Option<Look> = frame.map(|f| match which {
            ReadyGoSprite::Ready => f.ready,
            ReadyGoSprite::Go => f.go,
        });
        let look = look.filter(|l| l.alpha > 0.0);
        let display = if look.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let Some(look) = look else { continue };
        let r = match which {
            ReadyGoSprite::Ready => ready_go::ready_rect(&look),
            ReadyGoSprite::Go => ready_go::go_rect(&look),
        };
        rect.set_if_neq(ArenaRect(r));
        if let Some(mut image) = image {
            let c = image.color.with_alpha(look.alpha);
            if image.color != c {
                image.color = c;
            }
        }
        for child in children.into_iter().flatten() {
            if let Ok((mut color, mut transform)) = texts.get_mut(*child) {
                let c = color.0.with_alpha(look.alpha);
                if color.0 != c {
                    color.0 = c;
                }
                if transform.scale != look.scale {
                    transform.scale = look.scale;
                }
            }
        }
    }
}

pub(crate) struct ReadyGoPlugin;

impl Plugin for ReadyGoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            draw_ready_go
                .before(super::arena::apply_arena_rects)
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}
