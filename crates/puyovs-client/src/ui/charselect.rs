//! Character select drawn in the arena, as Legacy draws it
//! (`CharacterSelect::draw`, prototype `csArena`, screenshot 19): the 8×3
//! grid of Character Slots sliding in, a numbered cursor for each player,
//! and along the bottom edge each player's portrait, caption, drop pattern
//! and name banner. With more than 4 players only the banners show, in a
//! grid. A slot without a character Bundle is drawn as a placeholder: a
//! silhouette, and the slot's name in the banner and the grid.
//!
//! [`spawn_char_select`] builds it under an [`ArenaRoot`](super::arena::ArenaRoot);
//! every frame it follows the [`CharacterSelect`].

use super::arena::{ArenaRect, ArenaText};
use super::theme;
use crate::charselect::{CHOOSE_AFTER, CharacterSelect, GRID_COLUMNS, ORDER};
use crate::i18n::{Strings, Tr};
use crate::skin::CharSelectArt;
use bevy::picking::events::PointerClick;
use bevy::prelude::*;
use puyovs_core::game::{PieceShape, drop_pattern};

/// The UI string naming each Character Slot.
pub const SLOT_NAMES: [&str; 24] = [
    "slot-accord",
    "slot-amitie",
    "slot-arle",
    "slot-dongurigaeru",
    "slot-draco",
    "slot-carbuncle",
    "slot-ecolo",
    "slot-feli",
    "slot-klug",
    "slot-lemres",
    "slot-maguro",
    "slot-ocean-prince",
    "slot-oshare-bones",
    "slot-raffine",
    "slot-rider",
    "slot-risukuma",
    "slot-ringo",
    "slot-rulue",
    "slot-satan",
    "slot-schezo",
    "slot-sig",
    "slot-suketoudara",
    "slot-witch",
    "slot-yu-rei",
];

/// A slot's name.
pub fn slot_name(slot: u8) -> &'static str {
    SLOT_NAMES[usize::from(slot).min(SLOT_NAMES.len() - 1)]
}

const CELL_PITCH: Vec2 = Vec2::new(66.0, 52.0);
const GRID_ORIGIN: Vec2 = Vec2::new(64.0, 64.0);
/// A cell's frame and a cursor (`charHolder.png`, `charSelect.png`).
const FRAME: Vec2 = Vec2::new(67.0, 56.0);
/// The placeholder cell, without the frame art.
const PLACEHOLDER_CELL: Vec2 = Vec2::new(60.0, 46.0);
const NAME_HOLDER: Vec2 = Vec2::new(256.0, 48.0);
const DROP_ROW: f32 = 24.0;
/// The portrait placeholder: 60 % of the side's width, 200 high.
const SILHOUETTE: Vec2 = Vec2::new(256.0 * 0.6, 200.0);

const fn rgb(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
const CELL_BG: Color = rgb(0x23408a);
const CELL_LIT: Color = rgb(0x4a74d8);
const CELL_BORDER: Color = rgb(0x3d6ae0);
const BANNER_BG: Color = rgb(0x8d9be8);
const BANNER_TEXT: Color = rgb(0x1c2a7a);
const CHOSEN: Color = rgb(0xffe066);

/// Bevy blends in linear light: the alpha that darkens as much as `a`
/// does blended in sRGB (as Legacy and the prototype blend).
fn linear_alpha(a: f32) -> f32 {
    1.0 - (1.0 - a).powf(2.2)
}

/// Legacy's `interpolate("exponential", 1, 0, t, alpha)`.
fn exponential(t: f32, alpha: f32) -> f32 {
    let k = -1.0 / (alpha.exp() - 1.0);
    k * (alpha * t).exp() + 1.0 - k
}

/// Legacy's `interpolate("elastic", 1, 0, t, alpha, beta)`.
fn elastic(t: f32, alpha: f32, beta: f32) -> f32 {
    let k = -1.0 / (alpha.exp() - 1.0);
    k * (beta * t * std::f32::consts::TAU).cos() * (alpha * t).exp() + 1.0 - k
}

/// How far (0-1 of the arena's width) grid cell `k` still is to the right
/// at `timer`.
fn cell_slide(timer: u32, k: usize) -> f32 {
    if timer > 80 {
        return 0.0;
    }
    exponential(timer as f32 / 20.0 - k as f32 / 12.0, -2.0).clamp(0.0, 1.0)
}

/// How far below its place player `i` of `n`'s name banner is at `timer`.
fn banner_slide(timer: u32, i: usize, n: usize) -> f32 {
    let t = timer.min(160) as f32 / 30.0 - i as f32 / n as f32;
    let m = elastic(t, -5.0, 0.5);
    2.0 + 320.0 * if m.abs() < 0.001 { 0.0 } else { m }
}

/// Where player `i` of `n` stands along the bottom (Legacy `posX`, `posY`)
/// and at what scale.
pub fn side_of(i: usize, n: usize) -> (Vec2, f32) {
    if n > 4 {
        let width = (n as f32).sqrt().ceil();
        let scale = 2.0 / width;
        let w = width as usize;
        let x = 640.0 / (2.0 * width) * (2.0 * (i % w) as f32 + 1.0);
        (vec2(x, 480.0 - (i / w) as f32 * 128.0 * scale), scale)
    } else {
        let x = 640.0 / (2 * n) as f32 * (2 * i + 1) as f32;
        (vec2(x, 480.0), (2.0 / n as f32).min(1.0))
    }
}

fn cell_origin(k: usize) -> Vec2 {
    GRID_ORIGIN + CELL_PITCH * vec2((k % GRID_COLUMNS) as f32, (k / GRID_COLUMNS) as f32)
}

/// The overlay: the whole arena.
#[derive(Component, Debug, Clone, Copy)]
pub struct CharSelectOverlay;

/// The dimming over the background.
#[derive(Component, Debug, Clone, Copy)]
struct Dim;

/// Grid cell `k` (0-23, row-major), holding slot `ORDER[k]`.
#[derive(Component, Debug, Clone, Copy)]
pub struct GridCell(pub usize);

/// A grid cell's slot name (the placeholder for the slot's icon).
#[derive(Component, Debug, Clone, Copy)]
pub struct CellLabel(pub usize);

/// Player `i`'s cursor.
#[derive(Component, Debug, Clone, Copy)]
pub struct Cursor(pub usize);

/// Player `i`'s number by the cursor ("1P"), trailing it.
#[derive(Component, Debug, Clone, Copy)]
struct CursorNumber {
    player: usize,
    pos: Vec2,
}

/// Player `i`'s portrait (with 4 players or fewer).
#[derive(Component, Debug, Clone, Copy)]
pub struct Portrait(pub usize);

/// Player `i`'s caption over the drop pattern: number, who, ✓ once chosen.
#[derive(Component, Debug, Clone)]
struct Caption {
    player: usize,
    label: Tr,
}

/// Player `i`'s name banner.
#[derive(Component, Debug, Clone, Copy)]
pub struct NameBanner(pub usize);

/// The slot name in player `i`'s banner.
#[derive(Component, Debug, Clone, Copy)]
struct BannerName(usize);

/// Piece `j` of player `i`'s drop pattern.
#[derive(Component, Debug, Clone, Copy)]
struct DropPiece(usize, usize);

/// A click on a grid cell: pick this slot.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotClicked(pub u8);

fn absolute() -> Node {
    Node {
        position_type: PositionType::Absolute,
        ..default()
    }
}

/// An image of the art, or a fallback fill.
fn image_or(image: &Option<Handle<Image>>, fallback: Color) -> (ImageNode, BackgroundColor) {
    match image {
        Some(h) => (ImageNode::new(h.clone()), BackgroundColor(Color::NONE)),
        None => (ImageNode::default(), BackgroundColor(fallback)),
    }
}

/// The dropset tile of a piece shape: x, width, advance.
fn drop_tile(shape: PieceShape) -> (f32, f32, f32) {
    match shape {
        PieceShape::Doublet => (0.0, 16.0, 10.0),
        PieceShape::Triplet => (16.0, 24.0, 18.0),
        PieceShape::TripletR => (40.0, 24.0, 18.0),
        PieceShape::Quadruplet => (64.0, 24.0, 18.0),
        PieceShape::Big => (88.0, 24.0, 18.0),
    }
}

/// Builds character select for `labels.len()` players under `root`, an
/// arena. `labels` are the captions' strings ("1P · You"); each gets a
/// `chosen` argument, "yes" or "no".
pub fn spawn_char_select(
    commands: &mut Commands,
    root: Entity,
    labels: Vec<Tr>,
    art: &CharSelectArt,
) {
    let n = labels.len().max(1);
    let overlay = commands
        .spawn((
            ChildOf(root),
            CharSelectOverlay,
            ArenaRect::new(0.0, 0.0, 640.0, 480.0),
            absolute(),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(overlay),
        Dim,
        ArenaRect::new(0.0, 0.0, 640.0, 480.0),
        absolute(),
        BackgroundColor(Color::NONE),
        Pickable::IGNORE,
    ));
    for (k, &slot) in ORDER.iter().enumerate() {
        let o = cell_origin(k);
        let size = if art.holder.is_some() {
            FRAME
        } else {
            PLACEHOLDER_CELL
        };
        let mut cell = commands.spawn((
            ChildOf(overlay),
            GridCell(k),
            ArenaRect::new(o.x, o.y, size.x, size.y),
            Node {
                position_type: PositionType::Absolute,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            image_or(&art.holder, CELL_BG),
        ));
        if art.holder.is_none() {
            cell.insert((
                Node {
                    position_type: PositionType::Absolute,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(px(7)),
                    ..default()
                },
                BorderColor::all(CELL_BORDER),
            ));
        }
        cell.observe(
            move |_: On<PointerClick>, mut out: MessageWriter<SlotClicked>| {
                out.write(SlotClicked(slot));
            },
        );
        let cell = cell.id();
        // No character Bundle gives this slot an icon (#64, #65): its name
        // stands in, cut to three letters as in the prototype.
        commands.spawn((
            ChildOf(cell),
            CellLabel(k),
            Text::default(),
            ArenaText(13.0),
            theme::font_weight(13.0, theme::BOLD),
            TextColor(WHITE_DIM),
            Pickable::IGNORE,
        ));
    }
    for (i, label) in labels.into_iter().enumerate() {
        let (pos, scale) = side_of(i, n);
        // The cursor and its number.
        let cell = cell_origin(i % ORDER.len());
        let mut cursor = commands.spawn((
            ChildOf(overlay),
            Cursor(i),
            ArenaRect::new(cell.x - 1.0, cell.y - 1.0, FRAME.x, FRAME.y),
            absolute(),
            image_or(&art.cursor, Color::NONE),
            Pickable::IGNORE,
        ));
        if art.cursor.is_none() {
            cursor.insert((
                Node {
                    position_type: PositionType::Absolute,
                    border: UiRect::all(px(3)),
                    border_radius: BorderRadius::all(px(9)),
                    ..default()
                },
                BorderColor::all(Color::WHITE),
                BoxShadow::new(Color::WHITE.with_alpha(0.5), px(0), px(0), px(0), px(6)),
            ));
        }
        let number = commands
            .spawn((
                ChildOf(overlay),
                CursorNumber {
                    player: i,
                    pos: cell + vec2(6.0, 18.0),
                },
                ArenaRect::new(cell.x, cell.y, 36.0, 16.0),
                absolute(),
                Pickable::IGNORE,
            ))
            .id();
        let digits = format!("{}P", i + 1);
        match &art.player_number {
            Some(sheet) => {
                for (j, ch) in digits.chars().enumerate() {
                    let index = ch.to_digit(10).unwrap_or(10) as f32;
                    commands.spawn((
                        ChildOf(number),
                        ArenaRect::new(10.0 * j as f32 + 4.0, 0.0, 12.0, 16.0),
                        absolute(),
                        ImageNode {
                            rect: Some(Rect::new(24.0 * index, 0.0, 24.0 * index + 24.0, 32.0)),
                            ..ImageNode::new(sheet.clone())
                        },
                        Pickable::IGNORE,
                    ));
                }
            }
            None => {
                commands.spawn((
                    ChildOf(number),
                    Text::new(digits),
                    ArenaText(13.0),
                    theme::font_weight(13.0, 900),
                    TextColor(Color::WHITE),
                    TextShadow {
                        offset: Vec2::splat(1.5),
                        color: BANNER_TEXT,
                    },
                    Pickable::IGNORE,
                ));
            }
        }
        // The name banner, its bottom on the side's bottom edge.
        let banner = NAME_HOLDER * scale;
        let banner_entity = commands
            .spawn((
                ChildOf(overlay),
                NameBanner(i),
                ArenaRect::new(pos.x - banner.x / 2.0, pos.y - banner.y, banner.x, banner.y),
                Node {
                    position_type: PositionType::Absolute,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border_radius: if art.name_holder.is_some() {
                        BorderRadius::ZERO
                    } else {
                        BorderRadius::top(px(6))
                    },
                    ..default()
                },
                image_or(&art.name_holder, BANNER_BG),
                Pickable::IGNORE,
            ))
            .id();
        commands.spawn((
            ChildOf(banner_entity),
            BannerName(i),
            Tr::new(slot_name(ORDER[i % ORDER.len()])),
            ArenaText(18.0 * scale),
            theme::font_weight(18.0 * scale, 900),
            TextColor(BANNER_TEXT),
            Pickable::IGNORE,
        ));
        // The drop pattern along the banner's top edge.
        for j in 0..16 {
            let mut piece = commands.spawn((
                ChildOf(overlay),
                DropPiece(i, j),
                ArenaRect::new(0.0, 0.0, 0.0, 0.0),
                absolute(),
                Pickable::IGNORE,
            ));
            match &art.dropset {
                Some(sheet) => {
                    piece.insert(ImageNode::new(sheet.clone()));
                }
                None => {
                    piece.insert((
                        BackgroundColor(rgb(0xe8ecf5)),
                        BorderColor::all(BANNER_TEXT),
                        Node {
                            position_type: PositionType::Absolute,
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(percent(40)),
                            ..default()
                        },
                    ));
                }
            }
        }
        // The caption over the drop pattern.
        let font = (20.0 * scale).max(11.0);
        let caption_bottom = pos.y - (NAME_HOLDER.y + DROP_ROW) * scale - 2.0;
        commands.spawn((
            ChildOf(overlay),
            ArenaRect::new(
                pos.x - 160.0,
                caption_bottom - font * 1.3,
                320.0,
                font * 1.3,
            ),
            Node {
                position_type: PositionType::Absolute,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            children![(
                Caption {
                    player: i,
                    label: label.clone(),
                },
                label.arg("chosen", "no"),
                ArenaText(font),
                theme::font_weight(font, 900),
                TextColor(Color::WHITE),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: BANNER_TEXT,
                },
                Pickable::IGNORE,
            )],
        ));
        // The portrait: no character Bundle gives one (#64, #65), so the
        // silhouette stands in.
        if n <= 4 {
            let size = SILHOUETTE * scale;
            let bottom = caption_bottom - font * 1.3 - 2.0;
            commands.spawn((
                ChildOf(overlay),
                Portrait(i),
                ArenaRect::new(pos.x - size.x / 2.0, bottom - size.y, size.x, size.y),
                Node {
                    position_type: PositionType::Absolute,
                    border_radius: BorderRadius {
                        top_left: percent(50).into(),
                        top_right: percent(50).into(),
                        bottom_left: px(8).into(),
                        bottom_right: px(8).into(),
                    },
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_bottom(vec![
                    ColorStop::auto(rgb(0x5a6578)),
                    ColorStop::auto(rgb(0x3a424e)),
                ])),
                Pickable::IGNORE,
            ));
        }
    }
}

const WHITE_DIM: Color = Color::srgba(1.0, 1.0, 1.0, 0.376);

fn set_display(node: &mut Node, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

type CellParts<'a> = (
    &'a GridCell,
    &'a mut ArenaRect,
    &'a mut BackgroundColor,
    &'a mut ImageNode,
);

/// The grid slides in and lights the cells under a cursor; the background
/// dims.
fn draw_grid(
    select: Option<Res<CharacterSelect>>,
    strings: Res<Strings>,
    mut dims: Query<&mut BackgroundColor, (With<Dim>, Without<GridCell>)>,
    mut cells: Query<CellParts, Without<Dim>>,
    mut labels: Query<(&CellLabel, &mut Text, &mut TextColor)>,
) {
    let Some(select) = select else { return };
    let timer = select.timer();
    let on: Vec<usize> = select.pickers().iter().map(|p| p.cell).collect();
    for mut dim in &mut dims {
        let a = 0.5 * (timer as f32 / 60.0).min(1.0);
        dim.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(linear_alpha(a))));
    }
    for (cell, mut rect, mut fill, mut image) in &mut cells {
        let o = cell_origin(cell.0) + vec2(640.0 * cell_slide(timer, cell.0), 0.0);
        let r = Rect::from_corners(o, o + rect.0.size());
        if rect.0 != r {
            rect.0 = r;
        }
        let lit = on.contains(&cell.0);
        if image.image == Handle::default() {
            fill.set_if_neq(BackgroundColor(if lit { CELL_LIT } else { CELL_BG }));
        } else {
            // Legacy dims every icon to half brightness but those under a
            // cursor; the frame stays as it is.
            let tint = if lit {
                Color::WHITE
            } else {
                Color::srgb(0.5, 0.5, 0.5)
            };
            if image.color != tint {
                image.color = tint;
            }
        }
    }
    for (label, mut text, mut color) in &mut labels {
        let name = strings.get(slot_name(ORDER[label.0]));
        let short: String = name.chars().take(3).collect();
        if text.0 != short {
            text.0 = short;
        }
        let lit = on.contains(&label.0);
        color.set_if_neq(TextColor(if lit { Color::WHITE } else { WHITE_DIM }));
    }
}

/// Cursors on their cells, shown until their player has chosen.
fn draw_cursors(
    select: Option<Res<CharacterSelect>>,
    mut cursors: Query<(&Cursor, &mut ArenaRect, &mut Node)>,
) {
    let Some(select) = select else { return };
    let shown = select.timer() >= CHOOSE_AFTER;
    for (cursor, mut rect, mut node) in &mut cursors {
        let Some(p) = select.pickers().get(cursor.0) else {
            continue;
        };
        let o = cell_origin(p.cell) - Vec2::ONE;
        let r = Rect::from_corners(o, o + FRAME);
        if rect.0 != r {
            rect.0 = r;
        }
        set_display(&mut node, shown && !p.chosen);
    }
}

/// Name banners rise into place; once choosing opens they name the slot
/// under each cursor.
fn draw_banners(
    select: Option<Res<CharacterSelect>>,
    mut banners: Query<(&NameBanner, &mut ArenaRect)>,
    mut names: Query<(&BannerName, &mut Tr, &mut Node)>,
) {
    let Some(select) = select else { return };
    let timer = select.timer();
    let pickers = select.pickers();
    let n = pickers.len().max(1);
    for (banner, mut rect) in &mut banners {
        let (pos, scale) = side_of(banner.0, n);
        let size = NAME_HOLDER * scale;
        let bottom = pos.y + banner_slide(timer, banner.0, n);
        let r = Rect::new(
            pos.x - size.x / 2.0,
            bottom - size.y,
            pos.x + size.x / 2.0,
            bottom,
        );
        if rect.0 != r {
            rect.0 = r;
        }
    }
    for (name, mut tr, mut node) in &mut names {
        let Some(p) = pickers.get(name.0) else {
            continue;
        };
        tr.set_if_neq(Tr::new(slot_name(p.slot())));
        set_display(&mut node, timer >= CHOOSE_AFTER);
    }
}

/// Each player's drop pattern along the top of their banner
/// (`CharacterSelect::setDropset`).
fn draw_drop_patterns(
    select: Option<Res<CharacterSelect>>,
    mut pieces: Query<(
        &DropPiece,
        &mut ArenaRect,
        &mut Node,
        Option<&mut ImageNode>,
    )>,
) {
    let Some(select) = select else { return };
    let pickers = select.pickers();
    let n = pickers.len().max(1);
    for (piece, mut rect, mut node, image) in &mut pieces {
        let Some(p) = pickers.get(piece.0) else {
            continue;
        };
        let (pos, scale) = side_of(piece.0, n);
        let pattern = drop_pattern(p.slot());
        let x: f32 = pattern[..piece.1].iter().map(|s| drop_tile(*s).2).sum();
        let (tx, w, _) = drop_tile(pattern[piece.1]);
        let bottom = pos.y - NAME_HOLDER.y * scale;
        let left = pos.x + (x - 128.0) * scale;
        let r = match image {
            Some(mut image) if image.image != Handle::default() => {
                let tile = Some(Rect::new(tx, 0.0, tx + w, DROP_ROW));
                if image.rect != tile {
                    image.rect = tile;
                }
                Rect::new(left, bottom - DROP_ROW * scale, left + w * scale, bottom)
            }
            // The placeholder: a pill a little smaller than the tile.
            _ => {
                let h = if pattern[piece.1] == PieceShape::Doublet {
                    20.0
                } else {
                    16.0
                };
                Rect::new(left, bottom - h * scale, left + (w - 4.0) * scale, bottom)
            }
        };
        if rect.0 != r {
            rect.0 = r;
        }
        set_display(&mut node, select.timer() >= CHOOSE_AFTER);
    }
}

/// Captions (✓ and gold once chosen) and portraits.
fn draw_captions(
    select: Option<Res<CharacterSelect>>,
    mut captions: Query<(&Caption, &mut Tr, &mut TextColor, &mut Node)>,
    mut portraits: Query<(&Portrait, &mut Node), Without<Caption>>,
) {
    let Some(select) = select else { return };
    let shown = select.timer() >= CHOOSE_AFTER;
    let pickers = select.pickers();
    for (caption, mut tr, mut color, mut node) in &mut captions {
        let Some(p) = pickers.get(caption.player) else {
            continue;
        };
        let chosen = if p.chosen { "yes" } else { "no" };
        tr.set_if_neq(caption.label.clone().arg("chosen", chosen));
        color.set_if_neq(TextColor(if p.chosen { CHOSEN } else { Color::WHITE }));
        set_display(&mut node, shown);
    }
    for (portrait, mut node) in &mut portraits {
        set_display(&mut node, shown && portrait.0 < pickers.len());
    }
}

/// Each player's number trails its cursor, bobbing (Legacy moves it a
/// third of the way each Tick).
fn trail_numbers(
    select: Option<Res<CharacterSelect>>,
    mut numbers: Query<(&mut CursorNumber, &mut ArenaRect, &mut Node)>,
) {
    let Some(select) = select else { return };
    let timer = select.timer();
    for (mut number, mut rect, mut node) in &mut numbers {
        let Some(p) = select.pickers().get(number.player) else {
            continue;
        };
        let target = cell_origin(p.cell) + vec2(6.0, 18.0);
        let pos = number.pos + (target - number.pos) / 3.0;
        number.pos = pos;
        let bob = (timer as f32 / 30.0 + number.player as f32 * 10.0).sin();
        // The digits' bottom edge sits at `pos`.
        let r = Rect::new(pos.x, pos.y - 16.0 + bob, pos.x + 36.0, pos.y + bob);
        if rect.0 != r {
            rect.0 = r;
        }
        set_display(&mut node, timer >= CHOOSE_AFTER && !p.chosen);
    }
}

pub(crate) struct CharSelectPlugin;

impl Plugin for CharSelectPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SlotClicked>()
            .add_systems(
                Update,
                (
                    draw_grid,
                    draw_cursors,
                    draw_banners,
                    draw_drop_patterns,
                    draw_captions,
                )
                    .run_if(resource_exists::<CharacterSelect>),
            )
            .add_systems(
                FixedUpdate,
                trail_numbers.run_if(resource_exists::<CharacterSelect>),
            );
    }
}
