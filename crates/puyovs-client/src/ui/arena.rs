//! The arena: Legacy's 640×480 game layout, drawn like Build 31 and scaled
//! as one block to fit its area (prototype `arena()`, `fitArenas`).
//!
//! [`spawn_arena`] builds the arena for a number of Seats inside an
//! [`ArenaFit`] area; every frame it draws the [`ArenaMatch`]: fields
//! (background, death cross, linked puyo sprites, the falling piece),
//! borders, next-piece holders, garbage trays, score digits and win/lose
//! art. Falling, squash and bounce are interpolated between Ticks with the
//! fixed timestep's overstep. Without the built-in skin the reference
//! prototype's placeholder look is drawn instead.
//!
//! Every position is in arena units (the 640×480 block); [`ArenaRect`]
//! turns them into pixels at the current scale. A screen adds its own
//! overlays (pause, catching up, character select) as children of
//! [`ArenaRoot`] with an [`ArenaRect`], and arena-scaled text with
//! [`ArenaText`].

use super::theme;
use crate::play::{ArenaMatch, Cue};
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

/// One of the next pair's and next-next pair's puyos.
#[derive(Component, Debug, Clone, Copy)]
struct NextSprite(usize, usize);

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
            commands.spawn((
                ChildOf(root),
                sprite(l.at(-13.0, -19.0, 218.0, 374.0)),
                ImageNode::new(border.clone()),
            ));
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
        for i in 0..4 {
            commands.spawn((
                ChildOf(holder),
                NextSprite(seat, i),
                sprite(ArenaRect::new(0.0, 0.0, 0.0, 0.0)),
            ));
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
/// Ticks a popped group stays on screen (`m_chainPopSpeed` in Tsu).
const POP_TICKS: f32 = 24.0;

impl ArenaAnimations {
    fn take(&mut self, cues: Vec<(u32, Cue)>, m: &Match) {
        for (tick, cue) in cues {
            match cue {
                Cue::Landed { seat, x, y } => self.land(m.view().seat(seat), seat, x, y, tick),
                Cue::Event(Event::Popped { seat, groups, .. }) => {
                    for g in groups {
                        for (x, y) in g.cells {
                            self.pops.push(Pop {
                                seat,
                                x,
                                y,
                                color: g.color,
                                start: tick,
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
            .filter(|(e, _)| *e < POP_TICKS)
    }

    fn expire(&mut self, time: f32) {
        self.bounces
            .retain(|b| 2.0 + 2.0 * (time - b.start as f32) < BOUNCE_END);
        self.pops.retain(|p| time - (p.start as f32) < POP_TICKS);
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
            1.3 - 1.3 * (e - 10.0) / 25.0
        };
        let bottom = row_bottom(y as f32) - ROW / 2.0 + PUYO * scale / 2.0;
        return Some(Look {
            rect: puyo_rect(l, cx, bottom, scale, scale),
            tile: Some(pop_tile(pop.color)),
            kind: Some(PuyoKind::Color(pop.color)),
        });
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
    let landed = |nx: i32, ny: i32| {
        (0..VISIBLE_ROWS).contains(&ny)
            && view
                .cell(nx, ny)
                .is_some_and(|n| n.kind == p.kind && n.rise == 0)
            && anims.bounce_at(seat, nx, ny, moment.time).is_none()
    };
    let links = if p.rise == 0 && bounce.is_none() && matches!(p.kind, PuyoKind::Color(_)) {
        u32::from(landed(x, y - 1))
            + 2 * u32::from(landed(x, y + 1))
            + 4 * u32::from(landed(x + 1, y))
            + 8 * u32::from(landed(x - 1, y))
    } else {
        0
    };
    Some(Look {
        rect: puyo_rect(l, cx, row_bottom(y as f32) - rise / 4.0 + dy, sx, sy),
        tile: Some(puyo_tile(p.kind, links)),
        kind: Some(p.kind),
    })
}

/// The falling piece's puyos: each cell, eased down between Ticks.
fn piece_looks(moment: &Moment, l: &SeatLayout, seat: usize) -> Vec<Look> {
    let view = moment.current.view().seat(seat);
    let Some(piece) = view.piece() else {
        return Vec::new();
    };
    // Rows above the cell the piece is drawn at: 1 as it enters a row, 0
    // once its fall counter is full (`MovePuyo::setSpriteY`).
    let lift = |fall: i32| (100 - fall.clamp(0, 100)) as f32 / 100.0;
    let height = |p: &puyovs_core::game::PieceView| p.cells[0].1 as f32 + lift(p.fall_counter);
    let mut offset = lift(piece.fall_counter);
    let before = moment.previous.view().seat(seat);
    if let Some(old) = before.piece()
        && before.turns() == view.turns()
    {
        let (from, to) = (height(&old), height(&piece));
        offset += (from - to) * (1.0 - moment.alpha);
    }
    piece
        .cells
        .iter()
        .copied()
        .chain(piece.more.iter().flatten().copied())
        .map(|(x, y, color)| {
            let cx = COLUMN * x as f32 + COLUMN / 2.0;
            let bottom = row_bottom(y as f32) - offset * ROW;
            Look {
                rect: puyo_rect(l, cx, bottom, 1.0, 1.0),
                tile: Some(puyo_tile(PuyoKind::Color(color), 0)),
                kind: Some(PuyoKind::Color(color)),
            }
        })
        .collect()
}

/// The next pair at full size and the next-next pair at 22 px
/// (`NextPuyo`): centres measured from Build 31.
fn next_looks(view: &SeatView, l: &SeatLayout) -> Vec<Look> {
    let pairs = view.next_pairs();
    let (bx, sx) = if l.local { (25.0, 47.0) } else { (40.0, 18.0) };
    let s = l.scale;
    let mut out = Vec::new();
    let mut put = |color: PuyoColor, cx: f32, cy: f32, size: f32| {
        let kind = PuyoKind::Color(color);
        out.push(Look {
            rect: ArenaRect::new(
                (cx - size / 2.0) * s,
                (cy - size / 2.0) * s,
                size * s,
                size * s,
            ),
            tile: Some(puyo_tile(kind, 0)),
            kind: Some(kind),
        });
    };
    // The second puyo above the axis, as the piece comes in.
    if let Some(&(axis, second)) = pairs.first() {
        put(second, bx, 26.0, PUYO);
        put(axis, bx, 58.0, PUYO);
    }
    if let Some(&(axis, second)) = pairs.get(1) {
        put(second, sx, 86.0, 22.0);
        put(axis, sx, 108.0, 22.0);
    }
    out
}

/// Applies `look` to a sprite, or hides it.
fn show(
    (mut rect, mut node, mut image, mut fill): SpriteParts,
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
    for (c, rect, node, image, fill) in &mut cells {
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
        show((rect, node, image, fill), look, &skin.puyo);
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
        .map(|seat| piece_looks(&moment, &SeatLayout::of(seat, seats), seat))
        .collect();
    for (p, rect, node, image, fill) in &mut pieces {
        let look = looks.get(p.0).and_then(|l| l.get(p.1)).map(Look::clone);
        show((rect, node, image, fill), look, &skin.puyo);
    }
}

fn draw_next(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut nexts: SpriteQuery<NextSprite>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    for (n, rect, node, image, fill) in &mut nexts {
        if n.0 >= seats {
            continue;
        }
        let look = next_looks(&view.seat(n.0), &SeatLayout::of(n.0, seats))
            .into_iter()
            .nth(n.1);
        show((rect, node, image, fill), look, &skin.puyo);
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
    for (t, rect, node, image, fill) in &mut trays {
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
                Look {
                    rect,
                    tile: Some(tile),
                    kind: Some(PuyoKind::Nuisance),
                }
            });
        show((rect, node, image, fill), look, &skin.puyo);
    }
}

fn draw_scores(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut digits: SpriteQuery<ScoreDigit>,
    mut texts: Query<(&ScoreText, &mut Text)>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    for (d, rect, node, image, fill) in &mut digits {
        if d.0 >= seats {
            continue;
        }
        let score = view.seat(d.0).score().max(0) as u64;
        let digit = (score / 10u64.pow((DIGITS - 1 - d.1) as u32)) % 10;
        let x = 20.0 * digit as f32;
        let look = Look {
            rect: SeatLayout::of(d.0, seats).at(
                6.0 + DIGIT.x * d.1 as f32,
                344.0,
                DIGIT.x,
                DIGIT.y,
            ),
            tile: Some(Rect::new(x, 0.0, x + 20.0, 34.0)),
            kind: None,
        };
        show(
            (rect, node, image, fill),
            Some(look),
            &skin.background.score,
        );
    }
    for (score, mut text) in &mut texts {
        if score.0 < seats {
            let value = format!("{:010}", view.seat(score.0).score().max(0));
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

/// Death crosses, and win and lose art.
fn draw_marks(
    arena: Option<Res<ArenaMatch>>,
    mut crosses: Query<(&DeathCross, &mut Node), (Without<LoseArt>, Without<WinArt>)>,
    mut loses: Query<(&LoseArt, &mut Node), Without<WinArt>>,
    mut wins: Query<(&WinArt, &mut Node), Without<LoseArt>>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    // Every Rule Set but Tsu also loses on the cell right of the spawn cell
    // (`m_doubleSpawn`), and Legacy marks it too.
    let double_spawn = view.rule_set() != RuleSetKind::Tsu;
    for (cross, mut node) in &mut crosses {
        set_display(&mut node, cross.0 < seats && (cross.1 == 0 || double_spawn));
    }
    for (art, mut node) in &mut loses {
        set_display(&mut node, art.0 < seats && view.seat(art.0).lost());
    }
    for (art, mut node) in &mut wins {
        set_display(&mut node, art.0 < seats && view.seat(art.0).won());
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
                ),
                apply_arena_rects,
            )
                .chain()
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}
