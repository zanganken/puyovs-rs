//! Legacy's end-of-match menu in the local player's field
//! ([`crate::end_menu`]): the field dims to half (`Menu.cpp:12-16`) and
//! Rematch, Select Character and Quit (`Data/Menu/menu<i><j>.png`) are
//! drawn centred in it, 40 apart (`Menu.cpp:56-57`), the selected entry
//! from its highlighted image and growing to full size, the others at
//! 0.8. Like Legacy, everything is clipped to the field.
//!
//! Without the art, each entry is a rounded label in the images' colours.
//! A click on an entry chooses it too.

use super::arena::{ArenaRect, ArenaText, FIELD, SeatLayout};
use super::theme;
use crate::end_menu::{EndChoice, IDLE_SCALE};
use crate::i18n::Tr;
use crate::play::{OfflineGame, OfflineRequest};
use crate::skin::ArenaSkin;
use bevy::picking::events::PointerClick;
use bevy::prelude::*;

/// The menu's place in the arena's stack: over the next holders, the
/// lights and READY / GO, under the pause overlay.
pub const END_MENU_Z: ZIndex = ZIndex(4);

/// An entry's image: 200×40.
const ENTRY: Vec2 = Vec2::new(200.0, 40.0);
/// Black at half opacity, as Legacy blends it in sRGB; Bevy blends in
/// linear light, where the same darkening takes 1 - 0.5^2.2 ≈ 0.78.
const DIM: f32 = 0.78;
/// The placeholder entries' colours, after the images.
const SELECTED: Color = Color::srgb_u8(0x5c, 0xc8, 0x1e);
const IDLE: Color = Color::srgb_u8(0x8e, 0x96, 0xf0);

/// The dimmed field holding the menu.
#[derive(Component, Debug, Clone, Copy)]
pub struct EndMenuPanel;

/// Entry `.0`, top to bottom: Rematch, Select Character, Quit.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndMenuEntry(pub usize);

/// Entry `i`'s centre in the field (`offsetY + centerY / 2 - 60 + 40 i`,
/// with `centerY` the field's 336).
fn entry_centre(i: usize) -> Vec2 {
    vec2(FIELD.x / 2.0, FIELD.y / 2.0 - 60.0 + 40.0 * i as f32)
}

fn entry_rect(i: usize, scale: f32) -> ArenaRect {
    let size = ENTRY * scale;
    let min = entry_centre(i) - size / 2.0;
    ArenaRect::new(min.x, min.y, size.x, size.y)
}

/// Adds the (hidden) end menu over the local field of the arena `root`.
pub fn spawn_end_menu(commands: &mut Commands, root: Entity, seats: usize, skin: &ArenaSkin) {
    let l = SeatLayout::of(0, seats.max(1));
    let panel = commands
        .spawn((
            ChildOf(root),
            EndMenuPanel,
            END_MENU_Z,
            ArenaRect::new(l.field.x, l.field.y, FIELD.x, FIELD.y),
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::BLACK.with_alpha(DIM)),
        ))
        .id();
    let labels = ["menu-rematch", "menu-select-character", "menu-quit"];
    for (i, label) in labels.into_iter().enumerate() {
        let scale = if i == 0 { 1.0 } else { IDLE_SCALE };
        let art = &skin.menu[i][0];
        let mut entry = commands.spawn((
            ChildOf(panel),
            EndMenuEntry(i),
            entry_rect(i, scale),
            Node {
                position_type: PositionType::Absolute,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: if art.is_some() {
                    BorderRadius::ZERO
                } else {
                    BorderRadius::all(px(20))
                },
                ..default()
            },
        ));
        if let Some(h) = art {
            entry.insert(ImageNode::new(h.clone()));
        } else {
            entry.insert(BackgroundColor(IDLE)).with_child((
                Tr::new(label),
                ArenaText(18.0),
                theme::font_weight(18.0, theme::BOLD),
                TextColor(Color::WHITE),
                UiTransform::IDENTITY,
                Pickable::IGNORE,
            ));
        }
        entry.observe(
            move |_: On<PointerClick>, mut requests: MessageWriter<OfflineRequest>| {
                requests.write(match EndChoice::ALL[i] {
                    EndChoice::Rematch => OfflineRequest::Play,
                    EndChoice::SelectCharacter => OfflineRequest::ChooseCharacters,
                    EndChoice::Quit => OfflineRequest::Quit,
                });
            },
        );
    }
}

/// Shows the menu once open, with each entry's image and size.
#[allow(clippy::type_complexity)]
fn draw_end_menu(
    game: Option<Res<OfflineGame>>,
    skin: Res<ArenaSkin>,
    mut panels: Query<&mut Node, With<EndMenuPanel>>,
    mut entries: Query<(
        &EndMenuEntry,
        &mut ArenaRect,
        Option<&mut ImageNode>,
        Option<&mut BackgroundColor>,
        Option<&Children>,
    )>,
    mut texts: Query<&mut UiTransform, With<Tr>>,
) {
    let menu = game.as_ref().and_then(|g| g.end_menu.as_ref());
    let display = if menu.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    let Some(menu) = menu else { return };
    for (entry, mut rect, image, back, children) in &mut entries {
        let i = entry.0;
        let selected = menu.selected_index() == i;
        let scale = menu.scale(i);
        rect.set_if_neq(entry_rect(i, scale));
        if let (Some(mut image), Some(h)) = (image, &skin.menu[i][usize::from(selected)])
            && image.image != *h
        {
            image.image = h.clone();
        }
        // Nodes always carry a background colour: only the placeholder
        // look paints it.
        if let Some(mut back) = back.filter(|_| skin.menu[i][0].is_none()) {
            let color = if selected { SELECTED } else { IDLE };
            if back.0 != color {
                back.0 = color;
            }
        }
        for child in children.into_iter().flatten() {
            if let Ok(mut t) = texts.get_mut(*child) {
                let s = Vec2::splat(scale);
                if t.scale != s {
                    t.scale = s;
                }
            }
        }
    }
}

pub(crate) struct EndMenuPlugin;

impl Plugin for EndMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            draw_end_menu
                .before(super::arena::apply_arena_rects)
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}
