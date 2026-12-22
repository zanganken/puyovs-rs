//! Scrolling. Whatever may be taller than its box is a node with
//! `overflow: Overflow::scroll_y()` and [`ScrollArea`]. That gets it:
//! - the wheel and the touchpad, for the innermost area under the pointer;
//! - a thin scrollbar over its right edge, shown only while there is more to
//!   see, which can be dragged;
//! - a [`ScrollPosition`] that stays within its content.
//!
//! [`FollowEnd`] is for lists that grow at the bottom, like the chat. An
//! overlay that covers an area, such as a dialog, is a child of it with
//! [`IgnoreScroll`], so that it stays over what is shown.
//!
//! The scrollbar is a child of the area, so code that despawns an area's
//! children takes it too; it comes back the same frame.

use super::theme::{SCROLLBAR_THUMB, SCROLLBAR_THUMB_HOVER};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::{IgnoreScroll, UiSystems};
use bevy::ui_widgets::{ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb};

const WIDTH: f32 = 6.0;
const MIN_THUMB: f32 = 24.0;

/// Keeps a [`ScrollArea`] at its end while its content grows, until the
/// player scrolls up; scrolling back down to the end resumes.
#[derive(Component, Debug, Clone, Copy)]
pub struct FollowEnd {
    following: bool,
    /// Where this left the area, to tell when the player has moved it.
    last: f32,
}

impl Default for FollowEnd {
    fn default() -> Self {
        Self {
            following: true,
            last: 0.0,
        }
    }
}

/// How far `area` can scroll down, in logical pixels.
fn range(area: &ComputedNode) -> f32 {
    ((area.content_size().y - area.size().y) * area.inverse_scale_factor).max(0.0)
}

/// Gives each scroll area its scrollbar.
fn add_scrollbars(
    areas: Query<(Entity, Option<&Children>), With<ScrollArea>>,
    bars: Query<(), With<Scrollbar>>,
    mut commands: Commands,
) {
    for (area, children) in &areas {
        if children.is_some_and(|c| c.iter().any(|c| bars.contains(c))) {
            continue;
        }
        commands.spawn((
            ChildOf(area),
            Scrollbar::new(area, ControlOrientation::Vertical, MIN_THUMB),
            Node {
                position_type: PositionType::Absolute,
                top: px(0),
                bottom: px(0),
                right: px(1),
                width: px(WIDTH),
                ..default()
            },
            IgnoreScroll(BVec2::TRUE),
            ZIndex(1),
            Visibility::Hidden,
            children![(
                ScrollbarThumb {
                    border_radius: BorderRadius::all(px(WIDTH / 2.0)),
                    ..default()
                },
                BackgroundColor(SCROLLBAR_THUMB),
            )],
        ));
    }
}

/// Brings each area back within its content after a layout (the window grew,
/// a list got shorter), and keeps [`FollowEnd`] areas at their end.
fn keep_in_range(
    mut areas: Query<
        (&ComputedNode, &mut ScrollPosition, Option<&mut FollowEnd>),
        With<ScrollArea>,
    >,
) {
    for (node, mut scroll, follow) in &mut areas {
        // A hidden area isn't laid out: its position is kept for later.
        if node.size() == Vec2::ZERO {
            continue;
        }
        let max = range(node);
        let mut y = scroll.y;
        if let Some(mut follow) = follow {
            if y != follow.last {
                follow.following = y >= max - 1.0;
            }
            if follow.following {
                y = max;
            }
            y = y.clamp(0.0, max);
            follow.last = y;
        }
        y = y.clamp(0.0, max);
        if scroll.y != y {
            scroll.y = y;
        }
    }
}

/// Shows each scrollbar while its area has more than it shows, and brightens
/// its thumb while the pointer is over the area.
fn show_scrollbars(
    areas: Query<(&ComputedNode, &Hovered), With<ScrollArea>>,
    mut bars: Query<(&Scrollbar, &mut Visibility, &Children)>,
    mut thumbs: Query<&mut BackgroundColor, With<ScrollbarThumb>>,
) {
    for (bar, mut visibility, children) in &mut bars {
        let Ok((area, hovered)) = areas.get(bar.target) else {
            continue;
        };
        visibility.set_if_neq(if range(area) > 0.5 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        for child in children {
            if let Ok(mut fill) = thumbs.get_mut(*child) {
                fill.set_if_neq(BackgroundColor(if hovered.0 {
                    SCROLLBAR_THUMB_HOVER
                } else {
                    SCROLLBAR_THUMB
                }));
            }
        }
    }
}

pub(crate) struct ScrollPlugin;

impl Plugin for ScrollPlugin {
    fn build(&self, app: &mut App) {
        app.register_required_components::<ScrollArea, Hovered>()
            .add_systems(
                PostUpdate,
                (
                    add_scrollbars.before(UiSystems::Prepare),
                    (keep_in_range, show_scrollbars)
                        .after(UiSystems::Layout)
                        .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
                ),
            );
    }
}
