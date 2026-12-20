//! The arena: Legacy's 640×480 game layout, drawn like Build 31 and scaled
//! as one block to fit its area (prototype `arena()`, `fitArenas`).
//!
//! [`spawn_arena`] builds the arena for a number of Seats inside an
//! [`ArenaFit`] area; every frame it draws the [`ArenaMatch`]: fields
//! (background, death cross, linked puyo sprites, the falling piece),
//! borders, next-piece holders, garbage trays, score digits and win/lose
//! art, and in the Fever Rule Sets the fever gauge, fever time and the
//! fever field's background. Falling, squash and bounce, and the
//! animations [`crate::show`] steps per Tick (the next pair's slide, the
//! piece's turn and slide, eyes, the score flash, the field falling away
//! on a loss, the field's turn into fever), are interpolated between Ticks
//! with the fixed timestep's overstep. Without the built-in skin the
//! reference prototype's placeholder look is drawn instead.
//!
//! Every position is in arena units (the 640×480 block); [`ArenaRect`]
//! turns them into pixels at the current scale. A screen adds its own
//! overlays (pause, catching up, character select) as children of
//! [`ArenaRoot`] with an [`ArenaRect`], and arena-scaled text with
//! [`ArenaText`].

use super::theme;
use crate::play::{ArenaMatch, Cue};
use crate::show::{self, SeatShow, SpritePart};
use crate::skin::ArenaSkin;
use bevy::prelude::*;
use puyovs_core::game::{Color as PuyoColor, Event, Match, PuyoKind, RuleSetKind, SeatView};

/// Legacy's arena size.
pub const ARENA: Vec2 = Vec2::new(640.0, 480.0);
/// A field: 6 columns of 32 px, 12 rows of 28 px.
pub const FIELD: Vec2 = Vec2::new(192.0, 336.0);
const COLUMN: f32 = 32.0;
const ROW: f32 = 28.0;
const PUYO: f32 = 32.0;
const NEXT_HOLDER: Vec2 = Vec2::new(65.0, 124.0);
/// Build 31 draws the 20×34 score glyphs at about 0.9 scale, 18 px apart.
const DIGIT: Vec2 = Vec2::new(18.0, 31.0);
const DIGITS: usize = 10;
const TRAY_SPRITES: usize = 6;
const VISIBLE_ROWS: i32 = 12;

/// The area the arena fits in; black around the arena.
#[derive(Component, Debug, Clone, Copy)]
pub struct ArenaFit;

/// The 640×480 block, scaled to fit its [`ArenaFit`].
#[derive(Component, Debug, Clone, Copy)]
pub struct ArenaRoot {
    /// Pixels per arena unit.
    pub scale: f32,
}

/// A node's place in arena units, relative to its parent node.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ArenaRect(pub Rect);

impl ArenaRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self(Rect::new(x, y, x + w, y + h))
    }
}

/// Text sized in arena units.
#[derive(Component, Debug, Clone, Copy)]
pub struct ArenaText(pub f32);

/// Where a Seat's pieces of the arena go (Legacy `Player::playerSetup`):
/// the local player on the left at full size, the others on the right in a
/// square grid, smaller as there are more of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeatLayout {
    /// The field's top-left corner.
    pub field: Vec2,
    /// The next-piece holder's top-left corner.
    pub next: Vec2,
    pub scale: f32,
    /// The local player's layout: holder on the field's right (`nextR`).
    pub local: bool,
}

impl SeatLayout {
    pub fn of(seat: usize, seats: usize) -> Self {
        if seat == 0 {
            return Self {
                field: vec2(48.0, 84.0),
                next: vec2(48.0 + FIELD.x + 10.0, 84.0),
                scale: 1.0,
                local: true,
            };
        }
        let width = ((seats.max(2) - 1) as f32).sqrt().ceil();
        let g = 1.0 / width;
        let (col, row) = (
            ((seat - 1) % width as usize) as f32,
            ((seat - 1) / width as usize) as f32,
        );
        let field = vec2(
            400.0 + col * 320.0 * g - 75.0 * g * (width - 1.0),
            84.0 + row * 438.0 * g - 42.0 * g * (width - 1.0),
        );
        Self {
            field,
            next: vec2(field.x - 75.0 * g, field.y),
            scale: g,
            local: false,
        }
    }

    /// `r` (in this Seat's own units, from the field's corner) in arena units.
    fn at(&self, x: f32, y: f32, w: f32, h: f32) -> ArenaRect {
        let s = self.scale;
        ArenaRect::new(self.field.x + x * s, self.field.y + y * s, w * s, h * s)
    }
}

/// A Seat's field: puyos drawn in it are clipped to it, as in Legacy.
#[derive(Component, Debug, Clone, Copy)]
pub struct FieldNode(pub usize);

/// A death cross: 0 on the spawn cell, 1 right of it (offline Endless).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeathCross(pub usize, pub usize);

/// The sprite for board cell `(x, y)` of a Seat.
#[derive(Component, Debug, Clone, Copy)]
struct CellSprite {
    seat: usize,
    x: i32,
    y: i32,
}

/// One of the falling piece's up to 4 puyos.
#[derive(Component, Debug, Clone, Copy)]
struct PieceSprite(usize, usize);

/// One of the holder's sprites: three pairs of up to two puyos and two
/// eyes each.
#[derive(Component, Debug, Clone, Copy)]
struct NextSprite(usize, usize);

/// Sprites in a holder: 3 pairs × (2 puyos + 2 eyes).
const NEXT_SPRITES: usize = 12;

/// The fever field's background, under a field's puyos.
#[derive(Component, Debug, Clone, Copy)]
pub struct FeverBack(pub usize);

/// One of a Seat's 7 fever gauge lights, or its glow over it.
#[derive(Component, Debug, Clone, Copy)]
pub struct GaugeLight {
    pub seat: usize,
    pub light: usize,
    pub glow: bool,
}

/// One of the fever time's two digits.
#[derive(Component, Debug, Clone, Copy)]
pub struct GaugeDigit(pub usize, pub usize);

#[derive(Component, Debug, Clone, Copy)]
struct TraySprite(usize, usize);

#[derive(Component, Debug, Clone, Copy)]
struct ScoreDigit(usize, usize);

/// The score as text, without the skin's digits.
#[derive(Component, Debug, Clone, Copy)]
struct ScoreText(usize);

/// The background's lose art on a Seat that lost.
#[derive(Component, Debug, Clone, Copy)]
pub struct LoseArt(pub usize);

/// The background's win art on a Seat that won.
#[derive(Component, Debug, Clone, Copy)]
pub struct WinArt(pub usize);

/// Placeholder colours of the puyos (prototype `.c0`-`.c4`).
fn placeholder_color(kind: PuyoKind) -> Color {
    let hex = match kind {
        PuyoKind::Color(PuyoColor::Red) => 0xee3333,
        PuyoKind::Color(PuyoColor::Green) => 0x33cc44,
        PuyoKind::Color(PuyoColor::Blue) => 0x3366ee,
        PuyoKind::Color(PuyoColor::Yellow) => 0xeecc33,
        PuyoKind::Color(PuyoColor::Purple) => 0xaa44dd,
        PuyoKind::Nuisance => 0xdddddd,
    };
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// A 32 px tile of the puyo sheet.
fn tile(col: u32, row: u32) -> Rect {
    let (x, y) = (col as f32 * PUYO, row as f32 * PUYO);
    Rect::new(x, y, x + PUYO, y + PUYO)
}

/// A puyo's tile: a colour puyo by its links (sheet column = down + 2·up +
/// 4·right + 8·left, row = colour), nuisance at (6, 12).
fn puyo_tile(kind: PuyoKind, links: u32) -> Rect {
    match kind {
        PuyoKind::Color(c) => tile(links, c as u32),
        PuyoKind::Nuisance => tile(6, 12),
    }
}

/// A colour puyo's popping tile (`ColorPuyo::updateSprite`).
fn pop_tile(color: PuyoColor) -> Rect {
    let c = color as u32;
    tile(2 * (c / 2), 12 + c % 2)
}

/// The garbage tray's sprites for `amount` (`NuisanceTray::update`): six at
/// most, each the largest value that still fits, with the value it stands
/// for.
pub fn tray_tiles(mut amount: i32) -> Vec<(i32, Rect)> {
    const TRAY: [(i32, u32, u32); 6] = [
        (720, 10, 11),
        (360, 11, 11),
        (180, 12, 11),
        (30, 12, 12),
        (6, 13, 12),
        (1, 14, 12),
    ];
    let mut out = Vec::new();
    while out.len() < TRAY_SPRITES {
        let Some(&(value, col, row)) = TRAY.iter().find(|(v, _, _)| amount >= *v) else {
            break;
        };
        amount -= value;
        out.push((value, tile(col, row)));
    }
    out
}

/// A sprite: an image node that falls back to a coloured (round) box.
fn sprite(rect: ArenaRect) -> impl Bundle {
    (
        rect,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ImageNode::default(),
        BackgroundColor(Color::NONE),
        UiTransform::IDENTITY,
        Pickable::IGNORE,
    )
}

fn image_or(image: &Option<Handle<Image>>, fallback: Color) -> (ImageNode, BackgroundColor) {
    match image {
        Some(h) => (ImageNode::new(h.clone()), BackgroundColor(Color::NONE)),
        None => (ImageNode::default(), BackgroundColor(fallback)),
    }
}

/// Builds the arena for `seats` Seats under `parent`, which becomes its
/// [`ArenaFit`]. Returns the [`ArenaRoot`].
pub fn spawn_arena(
    commands: &mut Commands,
    parent: Entity,
    seats: usize,
    skin: &ArenaSkin,
) -> Entity {
    commands
        .entity(parent)
        .insert((ArenaFit, BackgroundColor(Color::BLACK)));
    let bg = &skin.background;
    let root = commands
        .spawn((
            ChildOf(parent),
            ArenaRoot { scale: 1.0 },
            Node {
                position_type: PositionType::Absolute,
                width: px(ARENA.x),
                height: px(ARENA.y),
                overflow: Overflow::clip(),
                ..default()
            },
            image_or(&bg.back, Color::srgb_u8(0x1c, 0x3a, 0x24)),
            Pickable::IGNORE,
        ))
        .id();
    for seat in 0..seats {
        let l = SeatLayout::of(seat, seats);
        let field_back = if l.local { &bg.field1 } else { &bg.field2 };
        let field = commands
            .spawn((
                ChildOf(root),
                FieldNode(seat),
                sprite(l.at(0.0, 0.0, FIELD.x, FIELD.y)),
            ))
            .insert(Node {
                position_type: PositionType::Absolute,
                overflow: Overflow::clip(),
                ..default()
            })
            .insert(image_or(field_back, Color::BLACK.with_alpha(0.67)))
            .id();
        let s = l.scale;
        let mut back = commands.spawn((
            ChildOf(field),
            FeverBack(seat),
            sprite(ArenaRect::new(0.0, 0.0, FIELD.x * s, FIELD.y * s)),
        ));
        back.insert(Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        });
        if skin.fever_back.is_empty() {
            back.insert(BackgroundColor(Color::srgb_u8(0x20, 0x20, 0x60)));
        }
        for i in 0..2 {
            let mut cross = commands.spawn((
                ChildOf(field),
                DeathCross(seat, i),
                sprite(ArenaRect::new(
                    (64.0 + 32.0 * i as f32) * s,
                    0.0,
                    PUYO * s,
                    PUYO * s,
                )),
            ));
            match &skin.puyo {
                Some(h) => {
                    cross.insert(ImageNode {
                        rect: Some(tile(7, 12)),
                        ..ImageNode::new(h.clone())
                    });
                }
                None => {
                    cross.with_child((
                        Text::new("✕"),
                        ArenaText(30.0),
                        theme::font(30.0),
                        TextColor(placeholder_color(PuyoKind::Color(PuyoColor::Red))),
                        Node {
                            margin: UiRect::horizontal(Val::Auto),
                            ..default()
                        },
                    ));
                }
            }
        }
        for x in 0..6 {
            for y in 0..VISIBLE_ROWS {
                commands.spawn((
                    ChildOf(field),
                    CellSprite { seat, x, y },
                    sprite(ArenaRect::new(0.0, 0.0, 0.0, 0.0)),
                ));
            }
        }
        for i in 0..4 {
            commands.spawn((
                ChildOf(field),
                PieceSprite(seat, i),
                sprite(ArenaRect::new(0.0, 0.0, 0.0, 0.0)),
            ));
        }
        // The border, centred on the field (218×374 around 192×336).
        if let Some(border) = if l.local { &bg.border1 } else { &bg.border2 } {
            commands
                .spawn((ChildOf(root), sprite(l.at(-13.0, -19.0, 218.0, 374.0))))
                .insert(ImageNode::new(border.clone()));
        }
        // The next-piece holder; puyos are clipped to it.
        let holder_image = if l.local { &bg.next_r } else { &bg.next_l };
        let holder = commands
            .spawn((
                ChildOf(root),
                sprite(ArenaRect::new(
                    l.next.x,
                    l.next.y,
                    NEXT_HOLDER.x * s,
                    NEXT_HOLDER.y * s,
                )),
            ))
            .insert(Node {
                position_type: PositionType::Absolute,
                overflow: Overflow::clip(),
                border_radius: if holder_image.is_some() {
                    BorderRadius::ZERO
                } else {
                    BorderRadius::all(px(4))
                },
                ..default()
            })
            .insert(image_or(holder_image, Color::BLACK.with_alpha(0.4)))
            .id();
        for i in 0..NEXT_SPRITES {
            commands.spawn((
                ChildOf(holder),
                NextSprite(seat, i),
                sprite(ArenaRect::new(0.0, 0.0, 0.0, 0.0)),
            ));
        }
        // The fever gauge beside the holder, shown in the Fever Rule Sets.
        for (light, &(at, size, tile)) in show::gauge_lights(l.local).iter().enumerate() {
            for glow in [false, true] {
                let half = 20.0 * size;
                let mut node = commands.spawn((
                    ChildOf(root),
                    GaugeLight { seat, light, glow },
                    sprite(ArenaRect::new(
                        l.next.x + (at.x - half) * s,
                        l.next.y + (at.y - half) * s,
                        2.0 * half * s,
                        2.0 * half * s,
                    )),
                ));
                node.insert(Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    ..default()
                });
                match &bg.fever_gauge {
                    Some(h) => {
                        let row = if glow { 40.0 } else { 0.0 };
                        node.insert(ImageNode {
                            rect: Some(Rect::new(tile.min.x, row, tile.max.x, row + 40.0)),
                            ..ImageNode::new(h.clone())
                        });
                    }
                    None if !glow => {
                        node.insert(Node {
                            position_type: PositionType::Absolute,
                            display: Display::None,
                            border_radius: BorderRadius::all(percent(50)),
                            ..default()
                        });
                    }
                    None => {}
                }
            }
        }
        let at = show::gauge_seconds_at(l.local);
        for i in 0..2 {
            let x = at.x - 10.0 + 20.0 * i as f32;
            let mut digit = commands.spawn((
                ChildOf(root),
                GaugeDigit(seat, i),
                sprite(ArenaRect::new(
                    l.next.x + (x - 10.0) * s,
                    l.next.y + (at.y - 14.0) * s,
                    20.0 * s,
                    28.0 * s,
                )),
            ));
            digit.insert(Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                justify_content: JustifyContent::Center,
                ..default()
            });
            match &bg.fever_counter {
                Some(h) => {
                    digit.insert(ImageNode::new(h.clone()));
                }
                None => {
                    digit.with_child((
                        Text::default(),
                        ArenaText(22.0 * s),
                        theme::font_weight(22.0, theme::BOLD),
                        TextColor(Color::WHITE),
                    ));
                }
            }
        }
        for i in 0..TRAY_SPRITES {
            commands.spawn((
                ChildOf(root),
                TraySprite(seat, i),
                sprite(l.at(32.0 * i as f32, -48.0, PUYO, PUYO)),
            ));
        }
        if bg.score.is_some() {
            for i in 0..DIGITS {
                commands.spawn((
                    ChildOf(root),
                    ScoreDigit(seat, i),
                    sprite(l.at(6.0 + DIGIT.x * i as f32, 344.0, DIGIT.x, DIGIT.y)),
                ));
            }
        } else {
            commands.spawn((
                ChildOf(root),
                ScoreText(seat),
                l.at(0.0, 346.0, FIELD.x, 30.0),
                Node {
                    position_type: PositionType::Absolute,
                    justify_content: JustifyContent::FlexEnd,
                    ..default()
                },
                Pickable::IGNORE,
                children![(
                    ScoreText(seat),
                    Text::default(),
                    ArenaText(22.0 * s),
                    theme::font_weight(22.0, theme::BOLD),
                    TextColor(Color::WHITE),
                )],
            ));
        }
        // Win and lose art, centred at (96, 84) on the field.
        for (lost, image) in [(true, &bg.lose), (false, &bg.win)] {
            let (w, h) = if lost { (128.0, 88.0) } else { (128.0, 61.0) };
            let mut art = commands.spawn((
                ChildOf(root),
                sprite(l.at(96.0 - w / 2.0, 84.0 - h / 2.0, w, h)),
            ));
            art.insert(Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            });
            if lost {
                art.insert(LoseArt(seat));
            } else {
                art.insert(WinArt(seat));
            }
            match image {
                Some(h) => {
                    art.insert(ImageNode::new(h.clone()));
                }
                None => {
                    let (text, color) = if lost {
                        ("Oh!!", 0x2d5fc4)
                    } else {
                        ("Yeah!", 0xe8457a)
                    };
                    art.with_child((
                        Text::new(text),
                        ArenaText(52.0 * s),
                        theme::font_weight(52.0, 900),
                        TextColor(Color::srgb_u8(
                            (color >> 16) as u8,
                            (color >> 8) as u8,
                            color as u8,
                        )),
                    ));
                }
            }
        }
    }
    root
}

/// Scales each arena to fit its area, centred.
fn fit_arenas(
    fits: Query<&ComputedNode, With<ArenaFit>>,
    mut roots: Query<(&ChildOf, &mut ArenaRoot, &mut Node)>,
) {
    for (parent, mut root, mut node) in &mut roots {
        let Ok(fit) = fits.get(parent.parent()) else {
            continue;
        };
        let size = fit.size() * fit.inverse_scale_factor();
        let scale = (size.x / ARENA.x).min(size.y / ARENA.y).max(0.01);
        if (root.scale - scale).abs() > 1e-4 {
            root.scale = scale;
        }
        let (w, h) = (ARENA.x * scale, ARENA.y * scale);
        let (left, top) = (px((size.x - w) / 2.0), px((size.y - h) / 2.0));
        if node.width != px(w) || node.left != left || node.top != top {
            node.width = px(w);
            node.height = px(h);
            node.left = left;
            node.top = top;
        }
    }
}

/// The [`ArenaRoot`] above `entity`.
fn root_scale(
    mut entity: Entity,
    parents: &Query<&ChildOf>,
    roots: &Query<&ArenaRoot>,
) -> Option<f32> {
    loop {
        if let Ok(root) = roots.get(entity) {
            return Some(root.scale);
        }
        entity = parents.get(entity).ok()?.parent();
    }
}

/// Sizes every [`ArenaRect`] and [`ArenaText`] at its arena's scale.
fn apply_arena_rects(
    changed_roots: Query<(), Changed<ArenaRoot>>,
    mut rects: Query<(Entity, Ref<ArenaRect>, &mut Node)>,
    mut texts: Query<(Entity, &ArenaText, &mut TextFont)>,
    parents: Query<&ChildOf>,
    roots: Query<&ArenaRoot>,
) {
    let rescale = !changed_roots.is_empty();
    for (entity, rect, mut node) in &mut rects {
        if !rescale && !rect.is_changed() {
            continue;
        }
        let Some(s) = root_scale(entity, &parents, &roots) else {
            continue;
        };
        let r = rect.0;
        node.left = px(r.min.x * s);
        node.top = px(r.min.y * s);
        node.width = px(r.width() * s);
        node.height = px(r.height() * s);
    }
    if rescale {
        for (entity, text, mut font) in &mut texts {
            if let Some(s) = root_scale(entity, &parents, &roots) {
                font.font_size = bevy::text::FontSize::Px((text.0 * s).max(1.0));
            }
        }
    }
}

/// A bounce of one puyo after it, or one above it, landed
/// (`Field::searchBounce`).
#[derive(Debug, Clone, Copy)]
struct Bounce {
    seat: usize,
    x: i32,
    y: i32,
    /// The Tick it started on.
    start: u32,
    /// 1, 1/2, 1/4, 1/8 down the column from the puyo that landed.
    multiplier: f32,
    /// The nuisance row the bounce stops at (`m_bottomY`).
    bottom: i32,
}

/// A puyo popping.
#[derive(Debug, Clone, Copy)]
struct Pop {
    seat: usize,
    x: i32,
    y: i32,
    color: PuyoColor,
    start: u32,
    /// `m_chainPopSpeed`: 25, or 11 in fever.
    speed: f32,
}

/// What the arena animates beyond the Match's own state.
#[derive(Resource, Debug, Default)]
pub struct ArenaAnimations {
    bounces: Vec<Bounce>,
    pops: Vec<Pop>,
}

/// Legacy's bounce timer: from 2, +2 per Tick (`m_puyoBounceSpeed`), over
/// at 50 (`m_puyoBounceEnd`).
const BOUNCE_END: f32 = 50.0;
/// `m_chainPopSpeed`: a popped group shrinks away over it, one Tick less
/// than it on screen; fever's is shorter (`Player::startFever`).
const POP_SPEED: f32 = 25.0;
const FEVER_POP_SPEED: f32 = 11.0;

impl ArenaAnimations {
    fn take(&mut self, cues: Vec<(u32, Cue)>, m: &Match) {
        for (tick, cue) in cues {
            match cue {
                Cue::Landed { seat, x, y } => self.land(m.view().seat(seat), seat, x, y, tick),
                Cue::Event(Event::Popped { seat, groups, .. }) => {
                    let speed = if m.view().seat(seat).fever().active {
                        FEVER_POP_SPEED
                    } else {
                        POP_SPEED
                    };
                    for g in groups {
                        for (x, y) in g.cells {
                            self.pops.push(Pop {
                                seat,
                                x,
                                y,
                                color: g.color,
                                start: tick,
                                speed,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn land(&mut self, view: SeatView, seat: usize, x: i32, y: i32, tick: u32) {
        self.bounces
            .retain(|b| !(b.seat == seat && b.x == x && b.y <= y && b.y > y - 4));
        let mut bounced = Vec::new();
        let mut bottom = 0;
        for i in 0..4 {
            let row = y - i;
            if row < 0 {
                break;
            }
            match view.cell(x, row) {
                Some(p) if p.kind == PuyoKind::Nuisance => {
                    bottom = row;
                    break;
                }
                Some(_) => bounced.push((row, 1.0 / 2f32.powi(i))),
                None => {}
            }
        }
        for (row, multiplier) in bounced {
            self.bounces.push(Bounce {
                seat,
                x,
                y: row,
                start: tick,
                multiplier,
                bottom,
            });
        }
    }

    /// The bounce timer of `(x, y)` at `time` (in Ticks), if it bounces.
    fn bounce_at(&self, seat: usize, x: i32, y: i32, time: f32) -> Option<(f32, &Bounce)> {
        self.bounces
            .iter()
            .rev()
            .find(|b| b.seat == seat && b.x == x && b.y == y)
            .map(|b| (2.0 + 2.0 * (time - b.start as f32).max(0.0), b))
            .filter(|(t, _)| *t < BOUNCE_END)
    }

    fn pop_at(&self, seat: usize, x: i32, y: i32, time: f32) -> Option<(f32, &Pop)> {
        self.pops
            .iter()
            .find(|p| p.seat == seat && p.x == x && p.y == y)
            .map(|p| ((time - p.start as f32).max(0.0), p))
            .filter(|(e, p)| *e < p.speed - 1.0)
    }

    fn expire(&mut self, time: f32) {
        self.bounces
            .retain(|b| 2.0 + 2.0 * (time - b.start as f32) < BOUNCE_END);
        self.pops
            .retain(|p| time - (p.start as f32) < p.speed - 1.0);
    }
}

/// Squash and bounce at bounce timer `t` (`Puyo::bounce`): x and y scale,
/// and how far down the sprite moves.
fn bounce_shape(t: f32, b: &Bounce) -> (f32, f32, f32) {
    let wave = (-t / 20.0).exp() * ((t * 6.0 - 45.0).to_radians()).cos();
    let (sx, sy) = if t > 2.0 {
        (
            (wave * b.multiplier + 1.05) * (1.0 - 0.5 * (-t / 5.0).exp()),
            -wave * b.multiplier + 1.0 + (-t / 2.0).exp(),
        )
    } else {
        (1.0, 1.0)
    };
    let dy = if b.y > 0 {
        let reach = 1.2 - 0.2 * ((5 - b.y + b.bottom).max(0) + 1) as f32;
        wave * ROW * 1.14 * reach.min(b.multiplier) + 1.0 + (-t / 2.0).exp()
    } else {
        0.0
    };
    (sx, sy, dy)
}

/// Where the Match's display stands: `alpha` of the way from the Tick before
/// to the current one.
struct Moment<'a> {
    previous: &'a Match,
    current: &'a Match,
    alpha: f32,
    /// In Ticks, on the same clock as cues: the previous Tick's count plus
    /// `alpha`.
    time: f32,
}

/// A sprite's look this frame.
#[derive(Debug, Clone)]
struct Look {
    rect: ArenaRect,
    tile: Option<Rect>,
    kind: Option<PuyoKind>,
    /// Degrees clockwise about the rect's centre.
    angle: f32,
}

impl Look {
    fn new(rect: ArenaRect, tile: Option<Rect>, kind: Option<PuyoKind>) -> Self {
        Self {
            rect,
            tile,
            kind,
            angle: 0.0,
        }
    }

    /// A sheet sprite placed in a Seat's own units, offset by `origin`.
    fn part(part: &SpritePart, scale: f32, origin: Vec2) -> Self {
        let size = part.tile.size() * part.scale * scale;
        let c = origin + part.centre() * scale;
        Self {
            rect: ArenaRect::new(c.x - size.x / 2.0, c.y - size.y / 2.0, size.x, size.y),
            tile: Some(part.tile),
            kind: Some(part.kind),
            angle: part.angle,
        }
    }
}

/// The rect of a 32 px puyo whose bottom centre is at `(cx, bottom)`,
/// scaled by `(sx, sy)` about that point, in Seat units.
fn puyo_rect(l: &SeatLayout, cx: f32, bottom: f32, sx: f32, sy: f32) -> ArenaRect {
    let (w, h) = (PUYO * sx, PUYO * sy);
    let s = l.scale;
    ArenaRect::new((cx - w / 2.0) * s, (bottom - h) * s, w * s, h * s)
}

/// The bottom edge of row `y` on the field, in Seat units.
fn row_bottom(y: f32) -> f32 {
    ROW * (VISIBLE_ROWS as f32 - y)
}

fn cell_look(
    moment: &Moment,
    anims: &ArenaAnimations,
    l: &SeatLayout,
    seat: usize,
    x: i32,
    y: i32,
) -> Option<Look> {
    let view = moment.current.view().seat(seat);
    let before = moment.previous.view().seat(seat);
    let cx = COLUMN * x as f32 + COLUMN / 2.0;
    if let Some((e, pop)) = anims.pop_at(seat, x, y, moment.time) {
        let scale = if e < 10.0 {
            1.3
        } else {
            1.3 - 1.3 * (e - 10.0) / pop.speed
        };
        let bottom = row_bottom(y as f32) - ROW / 2.0 + PUYO * scale / 2.0;
        return Some(Look::new(
            puyo_rect(l, cx, bottom, scale, scale),
            Some(pop_tile(pop.color)),
            Some(PuyoKind::Color(pop.color)),
        ));
    }
    let p = view.cell(x, y)?;
    let rise = match before.cell(x, y) {
        Some(q) if q.kind == p.kind && q.rise >= p.rise => {
            q.rise as f32 + (p.rise - q.rise) as f32 * moment.alpha
        }
        _ => p.rise as f32,
    };
    let bounce = if p.rise == 0 {
        anims.bounce_at(seat, x, y, moment.time)
    } else {
        None
    };
    let (sx, sy, dy) = bounce.map_or((1.0, 1.0, 0.0), |(t, b)| bounce_shape(t, b));
    // A lost field falls away, every puyo on its own (`Field::loseDrop`).
    let losing = view.lose_timer() > 0;
    let fallen = if losing {
        let t = show::lerp(
            before.lose_timer() as f32,
            view.lose_timer() as f32,
            moment.alpha,
        );
        show::lose_drop(x, t)
    } else {
        0.0
    };
    let landed = |nx: i32, ny: i32| {
        (0..VISIBLE_ROWS).contains(&ny)
            && view
                .cell(nx, ny)
                .is_some_and(|n| n.kind == p.kind && n.rise == 0)
            && anims.bounce_at(seat, nx, ny, moment.time).is_none()
    };
    let links =
        if !losing && p.rise == 0 && bounce.is_none() && matches!(p.kind, PuyoKind::Color(_)) {
            u32::from(landed(x, y - 1))
                + 2 * u32::from(landed(x, y + 1))
                + 4 * u32::from(landed(x + 1, y))
                + 8 * u32::from(landed(x - 1, y))
        } else {
            0
        };
    Some(Look::new(
        puyo_rect(
            l,
            cx,
            row_bottom(y as f32) - rise / 4.0 + dy + fallen,
            sx,
            sy,
        ),
        Some(puyo_tile(p.kind, links)),
        Some(p.kind),
    ))
}

/// The falling piece's sprites (`MovePuyo::draw`): eased down, sideways
/// and round between Ticks, with a triplet's or quadruplet's eyes.
fn piece_looks(
    moment: &Moment,
    shows: (&SeatShow, &SeatShow),
    l: &SeatLayout,
    seat: usize,
    quad_centre: f32,
) -> Vec<Look> {
    let view = moment.current.view().seat(seat);
    let Some(piece) = view.piece() else {
        return Vec::new();
    };
    // Rows above the cell the piece is drawn at: 1 as it enters a row, 0
    // once its fall counter is full (`MovePuyo::setSpriteY`).
    let lift = |fall: i32| (100 - fall.clamp(0, 100)) as f32 / 100.0;
    let height = |p: &puyovs_core::game::PieceView| p.cells[0].1 as f32 + lift(p.fall_counter);
    let mut offset = lift(piece.fall_counter);
    let mut angle = show::piece_angle(&piece);
    let mut x = shows.1.piece_x;
    let before = moment.previous.view().seat(seat);
    if let Some(old) = before.piece()
        && before.turns() == view.turns()
    {
        let (from, to) = (height(&old), height(&piece));
        offset += (from - to) * (1.0 - moment.alpha);
        angle = show::lerp_angle(show::piece_angle(&old), angle, moment.alpha);
        x = show::lerp(shows.0.piece_x, x, moment.alpha);
    }
    let (_, y, _) = piece.cells[0];
    let axis = vec2(x, row_bottom(y as f32) - offset * ROW - PUYO / 2.0);
    show::piece_sprites(&piece, axis, angle, quad_centre)
        .iter()
        .map(|part| Look::part(part, l.scale, Vec2::ZERO))
        .collect()
}

/// The holder's sprites (`NextPuyo::draw`), eased between Ticks; sprites
/// wholly outside the holder are not drawn.
fn next_looks(
    shows: (&SeatShow, &SeatShow),
    alpha: f32,
    l: &SeatLayout,
    quad_centre: f32,
) -> Vec<Option<Look>> {
    let (before, now) = (&shows.0.next, &shows.1.next);
    let mut next = now.clone();
    if before.pairs == now.pairs {
        next.pair1_y = show::lerp(before.pair1_y, now.pair1_y, alpha);
        next.pair2_x = show::lerp(before.pair2_x, now.pair2_x, alpha);
        next.pair2_y = show::lerp(before.pair2_y, now.pair2_y, alpha);
        next.pair3_y = show::lerp(before.pair3_y, now.pair3_y, alpha);
        next.pair2_scale = show::lerp(before.pair2_scale, now.pair2_scale, alpha);
    }
    let holder = Rect::new(0.0, 0.0, NEXT_HOLDER.x * l.scale, NEXT_HOLDER.y * l.scale);
    show::holder_sprites(&next, l.local, quad_centre)
        .iter()
        .map(|part| {
            let look = Look::part(part, l.scale, Vec2::ZERO);
            (!look.rect.0.intersect(holder).is_empty()).then_some(look)
        })
        .collect()
}

/// Applies `look` to a sprite, or hides it.
fn show(
    (mut rect, mut node, mut image, mut fill, mut transform): SpriteParts,
    look: Option<Look>,
    sheet: &Option<Handle<Image>>,
) {
    let Some(look) = look else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    if node.display != Display::Flex {
        node.display = Display::Flex;
    }
    rect.set_if_neq(look.rect);
    let turn = Rot2::degrees(look.angle);
    if transform.rotation != turn {
        transform.rotation = turn;
    }
    match sheet {
        Some(h) => {
            if image.image != *h || image.rect != look.tile {
                image.image = h.clone();
                image.rect = look.tile;
            }
        }
        None => {
            let color = look.kind.map_or(Color::NONE, placeholder_color);
            fill.set_if_neq(BackgroundColor(color));
            let round = BorderRadius::all(percent(50));
            if node.border_radius != round {
                node.border_radius = round;
            }
        }
    }
}

type SpriteParts<'a> = (
    Mut<'a, ArenaRect>,
    Mut<'a, Node>,
    Mut<'a, ImageNode>,
    Mut<'a, BackgroundColor>,
    Mut<'a, UiTransform>,
);

type SpriteQuery<'w, 's, M> = Query<
    'w,
    's,
    (
        &'static M,
        &'static mut ArenaRect,
        &'static mut Node,
        &'static mut ImageNode,
        &'static mut BackgroundColor,
        &'static mut UiTransform,
    ),
>;

/// Takes in the Ticks played since the last frame.
fn advance_animations(
    arena: Option<ResMut<ArenaMatch>>,
    mut anims: ResMut<ArenaAnimations>,
    fixed: Res<Time<Fixed>>,
) {
    let Some(mut arena) = arena else {
        return;
    };
    if arena.is_added() {
        // A new Match: its Ticks count from 0 again.
        *anims = ArenaAnimations::default();
    }
    let cues = arena.take_cues();
    anims.take(cues, arena.current());
    anims.expire(moment(&arena, &fixed).time);
}

fn moment<'a>(arena: &'a ArenaMatch, fixed: &Time<Fixed>) -> Moment<'a> {
    let alpha = fixed.overstep_fraction().clamp(0.0, 1.0);
    let current = arena.current();
    Moment {
        previous: arena.previous(),
        current,
        alpha,
        time: current.view().tick().saturating_sub(1) as f32 + alpha,
    }
}

fn draw_cells(
    arena: Option<Res<ArenaMatch>>,
    anims: Res<ArenaAnimations>,
    fixed: Res<Time<Fixed>>,
    skin: Res<ArenaSkin>,
    mut cells: SpriteQuery<CellSprite>,
) {
    let Some(arena) = arena else { return };
    let moment = moment(&arena, &fixed);
    let seats = moment.current.view().seat_count();
    for (c, rect, node, image, fill, transform) in &mut cells {
        if c.seat >= seats {
            continue;
        }
        let look = cell_look(
            &moment,
            &anims,
            &SeatLayout::of(c.seat, seats),
            c.seat,
            c.x,
            c.y,
        );
        show((rect, node, image, fill, transform), look, &skin.puyo);
    }
}

fn draw_pieces(
    arena: Option<Res<ArenaMatch>>,
    fixed: Res<Time<Fixed>>,
    skin: Res<ArenaSkin>,
    mut pieces: SpriteQuery<PieceSprite>,
) {
    let Some(arena) = arena else { return };
    let moment = moment(&arena, &fixed);
    let seats = moment.current.view().seat_count();
    let looks: Vec<Vec<Look>> = (0..seats)
        .map(|seat| {
            let shows = (arena.previous_show(seat), arena.show(seat));
            let l = SeatLayout::of(seat, seats);
            piece_looks(&moment, shows, &l, seat, skin.quad_centre)
        })
        .collect();
    for (p, rect, node, image, fill, transform) in &mut pieces {
        let look = looks.get(p.0).and_then(|l| l.get(p.1)).cloned();
        show((rect, node, image, fill, transform), look, &skin.puyo);
    }
}

fn draw_next(
    arena: Option<Res<ArenaMatch>>,
    fixed: Res<Time<Fixed>>,
    skin: Res<ArenaSkin>,
    mut nexts: SpriteQuery<NextSprite>,
) {
    let Some(arena) = arena else { return };
    let seats = arena.current().view().seat_count();
    let alpha = fixed.overstep_fraction().clamp(0.0, 1.0);
    let looks: Vec<Vec<Option<Look>>> = (0..seats)
        .map(|seat| {
            let shows = (arena.previous_show(seat), arena.show(seat));
            next_looks(shows, alpha, &SeatLayout::of(seat, seats), skin.quad_centre)
        })
        .collect();
    for (n, rect, node, image, fill, transform) in &mut nexts {
        let look = looks.get(n.0).and_then(|l| l.get(n.1)).cloned().flatten();
        show((rect, node, image, fill, transform), look, &skin.puyo);
    }
}

fn draw_trays(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut trays: SpriteQuery<TraySprite>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    for (t, rect, node, image, fill, transform) in &mut trays {
        if t.0 >= seats {
            continue;
        }
        let g = view.seat(t.0).garbage();
        let l = SeatLayout::of(t.0, seats);
        let look = tray_tiles((g.ready + g.incoming).max(0))
            .get(t.1)
            .map(|&(value, tile)| {
                let mut rect = l.at(32.0 * t.1 as f32, -48.0, PUYO, PUYO);
                if skin.puyo.is_none() {
                    // Placeholder: smaller circles for smaller values.
                    let size = match value {
                        720 => 30.0,
                        360 => 28.0,
                        180 => 26.0,
                        30 => 22.0,
                        6 => 16.0,
                        _ => 10.0,
                    };
                    let half = size * l.scale / 2.0;
                    let c = rect.0.center();
                    rect = ArenaRect(Rect::new(c.x - half, c.y - half, c.x + half, c.y + half));
                }
                Look::new(rect, Some(tile), Some(PuyoKind::Nuisance))
            });
        show((rect, node, image, fill, transform), look, &skin.puyo);
    }
}

/// Scores, or a link's point × bonus for a while after it.
fn draw_scores(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut digits: SpriteQuery<ScoreDigit>,
    mut texts: Query<(&ScoreText, &mut Text)>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    let glyphs = |seat: usize| {
        arena
            .show(seat)
            .score_glyphs(view.seat(seat).score(), view.tick())
    };
    for (d, rect, node, image, fill, transform) in &mut digits {
        if d.0 >= seats {
            continue;
        }
        let look = glyphs(d.0)[d.1].map(|g| {
            let x = 20.0 * f32::from(g);
            Look::new(
                SeatLayout::of(d.0, seats).at(6.0 + DIGIT.x * d.1 as f32, 344.0, DIGIT.x, DIGIT.y),
                Some(Rect::new(x, 0.0, x + 20.0, 34.0)),
                None,
            )
        });
        show(
            (rect, node, image, fill, transform),
            look,
            &skin.background.score,
        );
    }
    for (score, mut text) in &mut texts {
        if score.0 < seats {
            let value: String = glyphs(score.0)
                .iter()
                .map(|g| match g {
                    None => ' ',
                    Some(show::TIMES_GLYPH) => '×',
                    Some(d) => char::from(b'0' + d),
                })
                .collect();
            if text.0 != value {
                text.0 = value;
            }
        }
    }
}

fn set_display(node: &mut Mut<Node>, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

type CrossOnly = (Without<LoseArt>, Without<WinArt>);

/// Death crosses, and win and lose art: the win art sways up and down from
/// the moment the Seat wins; the lose art shows 60 Ticks into the loss and
/// swells and shrinks (`Player::drawWin`, `drawLose`).
fn draw_marks(
    arena: Option<Res<ArenaMatch>>,
    fixed: Res<Time<Fixed>>,
    mut crosses: Query<(&DeathCross, &mut Node), CrossOnly>,
    mut loses: Query<(&LoseArt, &mut Node, &mut UiTransform), Without<WinArt>>,
    mut wins: Query<(&WinArt, &mut Node, &mut ArenaRect), Without<LoseArt>>,
) {
    let Some(arena) = arena else { return };
    let alpha = fixed.overstep_fraction().clamp(0.0, 1.0);
    let (view, before) = (arena.current().view(), arena.previous().view());
    let seats = view.seat_count();
    // Every Rule Set but Tsu also loses on the cell right of the spawn cell
    // (`m_doubleSpawn`), and Legacy marks it too.
    let double_spawn = view.rule_set() != RuleSetKind::Tsu;
    for (cross, mut node) in &mut crosses {
        set_display(&mut node, cross.0 < seats && (cross.1 == 0 || double_spawn));
    }
    for (art, mut node, mut transform) in &mut loses {
        let scale = (art.0 < seats && view.seat(art.0).lost())
            .then(|| {
                let t = show::lerp(
                    before.seat(art.0).lose_timer() as f32,
                    view.seat(art.0).lose_timer() as f32,
                    alpha,
                );
                show::lose_art_scale(t)
            })
            .flatten();
        set_display(&mut node, scale.is_some());
        let scale = Vec2::splat(scale.unwrap_or(1.0));
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
    for (art, mut node, mut rect) in &mut wins {
        let won = art.0 < seats && view.seat(art.0).won();
        set_display(&mut node, won);
        if won {
            let l = SeatLayout::of(art.0, seats);
            let t = show::lerp(
                arena.previous_show(art.0).won_for as f32,
                arena.show(art.0).won_for as f32,
                alpha,
            );
            let (w, h) = (128.0, 61.0);
            rect.set_if_neq(l.at(96.0 - w / 2.0, 84.0 - h / 2.0 + show::win_art_sway(t), w, h));
        }
    }
}

/// The fever in the arena: the field turning over into and out of fever,
/// the fever background (a new frame every 2 Ticks, tinted by the colour of
/// the fever chain), and in the Fever Rule Sets the gauge and fever time.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_fever(
    arena: Option<Res<ArenaMatch>>,
    fixed: Res<Time<Fixed>>,
    skin: Res<ArenaSkin>,
    mut fields: Query<(&FieldNode, &mut UiTransform, &mut ImageNode), Without<FeverBack>>,
    mut backs: Query<
        (&FeverBack, &mut Node, &mut ImageNode, &mut BackgroundColor),
        (Without<FieldNode>, Without<GaugeLight>, Without<GaugeDigit>),
    >,
    mut lights: Query<
        (&GaugeLight, &mut Node, &mut ImageNode, &mut BackgroundColor),
        (Without<FieldNode>, Without<FeverBack>, Without<GaugeDigit>),
    >,
    mut digits: Query<
        (&GaugeDigit, &mut Node, &mut ImageNode, Option<&Children>),
        (Without<FieldNode>, Without<FeverBack>, Without<GaugeLight>),
    >,
    mut texts: Query<&mut Text>,
) {
    let Some(arena) = arena else { return };
    let alpha = fixed.overstep_fraction().clamp(0.0, 1.0);
    let (view, before) = (arena.current().view(), arena.previous().view());
    let seats = view.seat_count();
    let tick = view.tick();
    let gauge_shown = !matches!(view.rule_set(), RuleSetKind::Tsu | RuleSetKind::Endless);
    for (field, mut transform, mut image) in &mut fields {
        if field.0 >= seats {
            continue;
        }
        let (s, b) = (view.seat(field.0), before.seat(field.0));
        let mut t = s.fever().transition as f32;
        if b.phase() == s.phase() {
            t = show::lerp(b.fever().transition as f32, t, alpha);
        }
        let scale = vec2(show::fever_turn_scale(s.phase(), t), 1.0);
        if transform.scale != scale {
            transform.scale = scale;
        }
        // The normal field's background gives way to the fever one.
        let shown = if show::shows_fever_field(&s) {
            0.0
        } else {
            1.0
        };
        if image.color.alpha() != shown {
            image.color.set_alpha(shown);
        }
    }
    for (back, mut node, mut image, mut fill) in &mut backs {
        let on = back.0 < seats && show::shows_fever_field(&view.seat(back.0));
        set_display(&mut node, on);
        if !on {
            continue;
        }
        let [r, g, b] = arena.show(back.0).fever_tint;
        let tint = Color::srgb(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        if let Some(frame) = skin
            .fever_back
            .get(show::fever_frame(tick) % skin.fever_back.len().max(1))
        {
            if image.image != *frame {
                image.image = frame.clone();
            }
            if image.color != tint {
                image.color = tint;
            }
        } else {
            fill.set_if_neq(BackgroundColor(tint.darker(0.3)));
        }
    }
    for (light, mut node, mut image, mut fill) in &mut lights {
        let on = gauge_shown && light.seat < seats;
        set_display(&mut node, on);
        if !on {
            continue;
        }
        let shown = view.seat(light.seat).fever().shown;
        let [r, g, b] = show::gauge_light_tint(light.light, shown, tick);
        let tint = if light.glow {
            Color::WHITE
        } else {
            Color::srgb(r, g, b)
        };
        if skin.background.fever_gauge.is_some() {
            if image.color != tint {
                image.color = tint;
            }
        } else if !light.glow {
            fill.set_if_neq(BackgroundColor(tint));
        }
    }
    for (digit, mut node, mut image, children) in &mut digits {
        let on = gauge_shown && digit.0 < seats;
        set_display(&mut node, on);
        if !on {
            continue;
        }
        let secs = show::gauge_seconds(view.seat(digit.0).fever().seconds);
        let d = if digit.1 == 0 {
            secs / 10 % 10
        } else {
            secs % 10
        };
        if skin.background.fever_counter.is_some() {
            let x = 20.0 * d as f32;
            let tile = Some(Rect::new(x, 0.0, x + 20.0, 28.0));
            if image.rect != tile {
                image.rect = tile;
            }
        } else if let Some(children) = children {
            for child in children.iter() {
                if let Ok(mut text) = texts.get_mut(child) {
                    let value = d.to_string();
                    if text.0 != value {
                        text.0 = value;
                    }
                }
            }
        }
    }
}

pub(crate) struct ArenaPlugin;

impl Plugin for ArenaPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ArenaAnimations>().add_systems(
            PostUpdate,
            (
                fit_arenas,
                advance_animations,
                (
                    draw_cells,
                    draw_pieces,
                    draw_next,
                    draw_trays,
                    draw_scores,
                    draw_marks,
                    draw_fever,
                ),
                apply_arena_rects,
            )
                .chain()
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}
