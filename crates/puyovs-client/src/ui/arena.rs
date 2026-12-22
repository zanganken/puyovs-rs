//! The arena: Legacy's 640×480 game layout, drawn like Build 31 and scaled
//! as one block to fit its area (prototype `arena()`, `fitArenas`).
//!
//! [`spawn_arena`] builds the arena for a number of Seats inside an
//! [`ArenaFit`] area; every frame it draws the [`ArenaMatch`]: fields
//! (background, death cross, linked puyo sprites, the falling piece),
//! borders, next-piece holders, garbage trays, score digits and win/lose
//! art, popping puyos and their particles, chain words, the attack and defence lights, and in the Fever Rule Sets the fever
//! gauge, fever time and the fever field's background. Falling, squash and
//! bounce, and the animations [`crate::show`] steps per Tick (the next
//! pair's slide, the piece's turn and slide, eyes, the score flash, the
//! field falling away on a loss, the field's turn into fever, the lights),
//! move a step a Tick. Like
//! Legacy, which draws right after each Tick, every frame shows the Tick
//! just played: nothing is eased between Ticks, as that would draw the
//! game a Tick late. Without the built-in skin the reference prototype's
//! placeholder look is drawn instead.
//!
//! Every position is in arena units (the 640×480 block); [`ArenaRect`]
//! turns them into pixels at the current scale. A screen adds its own
//! overlays (pause, catching up, character select) as children of
//! [`ArenaRoot`] with an [`ArenaRect`], and arena-scaled text with
//! [`ArenaText`].

use super::{pixels, theme};
use crate::effects::{self, FieldSprite};
use crate::play::{ArenaMatch, Cue};
use crate::show::{self, ROW, SCORE_DIGITS, SeatShow, SpritePart};
use crate::skin::ArenaSkin;
use bevy::prelude::*;
use puyovs_core::game::{Color as PuyoColor, Match, PuyoKind, PuyoView, RuleSetKind};

/// Legacy's arena size.
pub const ARENA: Vec2 = Vec2::new(640.0, 480.0);
/// A field: 6 columns 30 px apart ([`show::column_centre`]), 12 rows of
/// 28 px.
pub const FIELD: Vec2 = Vec2::new(192.0, 336.0);
const PUYO: f32 = 32.0;
const NEXT_HOLDER: Vec2 = Vec2::new(65.0, 124.0);
/// The score's glyphs, at the art's own size and side by side, as Legacy
/// draws them. Eight fill 0.83 of the field's width; in the official games
/// they fill 0.80.
const DIGIT: Vec2 = Vec2::new(20.0, 34.0);
const SCORE_Y: f32 = 344.0;
/// Space between the score and the field's edge (`ScoreCounter::init`).
const SCORE_MARGIN: f32 = 6.0;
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
    /// Screen pixels per logical pixel.
    pub dpi: f32,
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

/// The score's left edge, in Seat units. With two Seats each score is at
/// the field's inner side, as in the official games; otherwise it is
/// centred, as they do with four.
fn score_x(seat: usize, seats: usize) -> f32 {
    let spare = FIELD.x - DIGIT.x * SCORE_DIGITS as f32;
    match (seats, seat) {
        (2, 0) => spare - SCORE_MARGIN,
        (2, _) => SCORE_MARGIN,
        _ => spare / 2.0,
    }
}

/// A Seat's field: puyos drawn in it are clipped to it, as in Legacy.
#[derive(Component, Debug, Clone, Copy)]
pub struct FieldNode(pub usize);

/// A Seat's next-piece holder. Holders are drawn above the arena's
/// round overlays ([`HOLDER_Z`]), so READY / GO never hides the next pairs.
#[derive(Component, Debug, Clone, Copy)]
pub struct NextHolder(pub usize);

/// The holders' place in the arena's stack: above READY / GO
/// ([`super::ready_go::READY_GO_Z`]), below the lights, the menus and the
/// pause overlay.
pub const HOLDER_Z: ZIndex = ZIndex(2);

/// The lights' place in the arena's stack: over the Seats, holders
/// included, as Legacy draws them after every player (`Game.cpp:715-722`).
pub const LIGHT_Z: ZIndex = ZIndex(3);

/// A death cross: 0 on the spawn cell, 1 right of it (offline Endless).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeathCross(pub usize, pub usize);

/// The sprite for board cell `(x, y)` of a Seat.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct CellSprite {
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

/// Which of a Seat's two garbage trays (`m_normalTray`, `m_feverTray`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayKind {
    Normal,
    Fever,
}

/// Sprite `index` (0-5) of a Seat's garbage tray.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraySprite {
    pub seat: usize,
    pub tray: TrayKind,
    pub index: usize,
}

/// Digit `.1` of Seat `.0`'s score, from the left.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoreDigit(pub usize, pub usize);

/// The node a Seat's field effects are drawn in, over the field's puyos and
/// under the falling piece.
#[derive(Component, Debug, Clone, Copy)]
struct EffectLayer {
    seat: usize,
    /// How many [`EffectSprite`]s it has. They are kept for the arena's
    /// life and hidden while unused.
    slots: usize,
}

/// Sprite `slot` of a Seat's field effects, drawn back to front: it shows
/// whatever is `slot`th in [`effects::SeatEffects::sprites`]. It is moved
/// and sized by its transform alone, which needs no new layout.
#[derive(Component, Debug, Clone, Copy)]
pub struct EffectSprite {
    pub seat: usize,
    pub slot: usize,
}

/// A Seat's chain word, over its field and border.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChainWordNode(pub usize);

/// A sprite of the [`ChainWordNode`] it is a child of.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainWordPart {
    Ones,
    Tens,
    /// "Chain!".
    Word,
}

impl ChainWordPart {
    /// Its place from the word's origin, and its size (`ChainWord::draw`).
    fn rect(self, scale: f32) -> ArenaRect {
        let (x, width) = match self {
            Self::Tens => (-40.0, 20.0),
            Self::Ones => (-20.0, 20.0),
            Self::Word => (6.0, 90.0),
        };
        ArenaRect::new(x * scale, 0.0, width * scale, WORD_HEIGHT * scale)
    }
}

const WORD_HEIGHT: f32 = 42.0;

/// The chain word as text, without the skin's art.
#[derive(Component, Debug, Clone, Copy)]
struct ChainWordText;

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
        // Edges are already on whole pixels ([`pixels::snap`]); Taffy's own
        // rounding can leave a pixel between two sprites.
        LayoutConfig {
            use_rounding: false,
        },
        // Fill the node: by default an image keeps its aspect ratio, which
        // shows a sliver beside a node rounded a pixel off square, and
        // undoes a bounce's squash.
        ImageNode::default().with_mode(NodeImageMode::Stretch),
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
            ArenaRoot {
                scale: 1.0,
                dpi: 1.0,
            },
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
                    show::cell_left(2 + i as i32) * s,
                    0.0,
                    PUYO * s,
                    PUYO * s,
                )),
            ));
            match &skin.puyo {
                Some(h) => {
                    cross.insert(ImageNode {
                        rect: Some(tile(7, 12)),
                        ..ImageNode::new(h.clone()).with_mode(NodeImageMode::Stretch)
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
        let effects = commands
            .spawn((
                ChildOf(field),
                EffectLayer {
                    seat,
                    slots: INITIAL_EFFECT_SLOTS,
                },
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .id();
        for slot in 0..INITIAL_EFFECT_SLOTS {
            spawn_effect_sprite(commands, effects, seat, slot, s);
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
        // The chain word, over the border and under the rest
        // (`Player::draw`); it may hang out of the field.
        spawn_chain_word(commands, root, seat, s, skin);
        // The next-piece holder; puyos are clipped to it.
        let holder_image = if l.local { &bg.next_r } else { &bg.next_l };
        let holder = commands
            .spawn((
                ChildOf(root),
                NextHolder(seat),
                HOLDER_Z,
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
        // The fever tray after the normal one, so that it draws on top
        // (`Player::draw`, `Player.cpp:2626-2627`).
        for tray in [TrayKind::Normal, TrayKind::Fever] {
            for index in 0..TRAY_SPRITES {
                commands.spawn((
                    ChildOf(root),
                    TraySprite { seat, tray, index },
                    sprite(l.at(32.0 * index as f32, -48.0, PUYO, PUYO)),
                ));
            }
        }
        if bg.score.is_some() {
            for i in 0..SCORE_DIGITS {
                commands.spawn((
                    ChildOf(root),
                    ScoreDigit(seat, i),
                    sprite(digit_rect(seat, seats, i)),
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
    // The attack and defence lights, over every Seat's pieces
    // (`Game::renderGame` draws them after all the players).
    let layer = commands
        .spawn((
            ChildOf(root),
            LightLayer,
            LIGHT_Z,
            LightSlots(0),
            ArenaRect::new(0.0, 0.0, ARENA.x, ARENA.y),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for slot in 0..INITIAL_LIGHT_SLOTS {
        spawn_light_slot(commands, layer, slot, skin);
    }
    commands
        .entity(layer)
        .insert(LightSlots(INITIAL_LIGHT_SLOTS));
    root
}

/// Where digit `i` of a Seat's score is.
fn digit_rect(seat: usize, seats: usize, i: usize) -> ArenaRect {
    let x = score_x(seat, seats) + DIGIT.x * i as f32;
    SeatLayout::of(seat, seats).at(x, SCORE_Y, DIGIT.x, DIGIT.y)
}

/// Effect sprites a Seat's field starts with: enough for a link of four
/// puyos and the particles they burst into. A bigger link makes more.
const INITIAL_EFFECT_SLOTS: usize = 16;

fn spawn_effect_sprite(
    commands: &mut Commands,
    layer: Entity,
    seat: usize,
    slot: usize,
    scale: f32,
) {
    commands.spawn((
        ChildOf(layer),
        EffectSprite { seat, slot },
        Visibility::Hidden,
        sprite(ArenaRect::new(0.0, 0.0, PUYO * scale, PUYO * scale)),
    ));
}

fn spawn_chain_word(
    commands: &mut Commands,
    root: Entity,
    seat: usize,
    scale: f32,
    skin: &ArenaSkin,
) {
    let word = commands
        .spawn((
            ChildOf(root),
            ChainWordNode(seat),
            Visibility::Hidden,
            ArenaRect::new(0.0, 0.0, 96.0 * scale, WORD_HEIGHT * scale),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let Some(art) = &skin.background.chain else {
        commands.spawn((
            ChildOf(word),
            ChainWordText,
            Text::default(),
            ArenaText(30.0 * scale),
            theme::font_weight(30.0, 900),
            TextColor(Color::srgb_u8(0xff, 0xf0, 0x40)),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        ));
        return;
    };
    for part in [
        ChainWordPart::Word,
        ChainWordPart::Ones,
        ChainWordPart::Tens,
    ] {
        commands
            .spawn((ChildOf(word), part, sprite(part.rect(scale))))
            .insert(ImageNode {
                rect: Some(Rect::new(200.0, 0.0, 290.0, WORD_HEIGHT)),
                ..ImageNode::new(art.clone()).with_mode(NodeImageMode::Stretch)
            });
    }
}

/// Lights drawn at once before more sprites are made: two Seats' links
/// overlap at most this much.
const INITIAL_LIGHT_SLOTS: usize = 4;

/// The node the lights are drawn in, above the Seats.
#[derive(Component, Debug, Clone, Copy)]
pub struct LightLayer;

/// How many lights' sprites a [`LightLayer`] has.
#[derive(Component, Debug, Clone, Copy)]
struct LightSlots(usize);

/// One sprite of the light drawn in slot `.0`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LightSprite(pub usize, pub LightPart);

/// A light's sprites, in Legacy's draw order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightPart {
    /// The `k`th tail piece drawn, oldest first.
    Tail(usize),
    Head,
    /// The hit star, turned one way (`false`) or the other.
    Hit(bool),
}

/// Light sprite sizes (`Light.png`, `Light_s.png` at 0.75, `Light_hit.png`)
/// and the placeholder's head without the art.
const LIGHT_BALL: f32 = 128.0;
const LIGHT_TAIL_SIZE: f32 = 24.0 * show::LIGHT_TAIL_SCALE;
const LIGHT_HIT: f32 = 96.0;
const PLACEHOLDER_BALL: f32 = 20.0;

fn spawn_light_slot(commands: &mut Commands, layer: Entity, slot: usize, skin: &ArenaSkin) {
    let parts = (0..show::LIGHT_TAIL).map(LightPart::Tail).chain([
        LightPart::Head,
        LightPart::Hit(false),
        LightPart::Hit(true),
    ]);
    for part in parts {
        let image = match part {
            LightPart::Tail(_) => &skin.light.tail,
            LightPart::Head => &skin.light.ball,
            LightPart::Hit(_) => &skin.light.hit,
        };
        let mut sprite = commands.spawn((
            ChildOf(layer),
            LightSprite(slot, part),
            sprite(ArenaRect::new(0.0, 0.0, 0.0, 0.0)),
        ));
        sprite.insert(Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            border_radius: if image.is_some() || matches!(part, LightPart::Hit(_)) {
                BorderRadius::ZERO
            } else {
                BorderRadius::all(percent(50))
            },
            ..default()
        });
        if let Some(h) = image {
            sprite.insert(ImageNode::new(h.clone()));
        }
    }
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
        let dpi = fit.inverse_scale_factor().recip();
        if (root.scale - scale).abs() > 1e-4 || root.dpi != dpi {
            root.scale = scale;
            root.dpi = dpi;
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

/// The [`ArenaRoot`] above `entity`: its scale and screen pixel ratio.
fn root_scale(
    mut entity: Entity,
    parents: &Query<&ChildOf>,
    roots: &Query<&ArenaRoot>,
) -> Option<(f32, f32)> {
    loop {
        if let Ok(root) = roots.get(entity) {
            return Some((root.scale, root.dpi));
        }
        entity = parents.get(entity).ok()?.parent();
    }
}

/// Sizes every [`ArenaRect`] and [`ArenaText`] at its arena's scale.
pub(crate) fn apply_arena_rects(
    changed_roots: Query<(), Changed<ArenaRoot>>,
    mut rects: Query<(Entity, Ref<ArenaRect>, &mut Node, Has<CellSprite>)>,
    mut texts: Query<(Entity, &ArenaText, &mut TextFont)>,
    parents: Query<&ChildOf>,
    roots: Query<&ArenaRoot>,
) {
    let rescale = !changed_roots.is_empty();
    for (entity, rect, mut node, on_field) in &mut rects {
        if !rescale && !rect.is_changed() {
            continue;
        }
        let Some((s, dpi)) = root_scale(entity, &parents, &roots) else {
            continue;
        };
        let r = if on_field {
            pixels::snap_puyo(rect.0, s, dpi)
        } else {
            pixels::snap(rect.0, s, dpi)
        };
        node.left = px(r.min.x);
        node.top = px(r.min.y);
        node.width = px(r.width());
        node.height = px(r.height());
    }
    if rescale {
        for (entity, text, mut font) in &mut texts {
            if let Some((s, _)) = root_scale(entity, &parents, &roots) {
                font.font_size = bevy::text::FontSize::Px((text.0 * s).max(1.0));
            }
        }
    }
}

/// A bounce of one puyo after it, or one above it, landed
/// (`Field::searchBounce`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounce {
    seat: usize,
    x: i32,
    y: i32,
    /// The Tick its timer is 2 on.
    start: u32,
    /// 1, 1/2, 1/4, 1/8 down the column from the puyo that landed.
    multiplier: f32,
    /// `m_puyoBounceEnd`: 50, or 40 in fever.
    end: f32,
}

/// What the arena animates beyond the Match's own state.
#[derive(Resource, Debug, Default)]
pub struct ArenaAnimations {
    bounces: Vec<Bounce>,
}

/// Legacy's bounce timer: from 2, +2 per Tick (`m_puyoBounceSpeed`), over
/// at 50 (`m_puyoBounceEnd`), 40 in fever (`Player::startFever`).
const BOUNCE_END: f32 = 50.0;
const FEVER_BOUNCE_END: f32 = 40.0;

impl ArenaAnimations {
    fn take(&mut self, cues: Vec<(u32, Cue)>, m: &Match) {
        for (tick, cue) in cues {
            let Cue::Landed { seat, x, y } = cue else {
                continue;
            };
            let view = m.view().seat(seat);
            let end = if view.fever().active {
                FEVER_BOUNCE_END
            } else {
                BOUNCE_END
            };
            self.land(|x, y| view.cell(x, y), seat, (x, y), tick, end);
        }
    }

    /// A puyo came to rest at `at` on Tick `tick`.
    ///
    /// On that Tick a colour puyo's timer is 2 (`Puyo::landProper`) with its
    /// multiplier still 0, and a nuisance's is 0, so it does not move
    /// (`NuisancePuyo::landProper`). On the next Tick `Field::fallPuyo`
    /// restarts the bounce of every puyo that landed, of any kind, and
    /// `Field::searchBounce` gives it and the three rows under it timer 2
    /// and multipliers 1, 1/2, 1/4, 1/8 (`Field.cpp:928-934,1003-1037`).
    /// Only a hard puyo stops that search, and no Rule Set here has any:
    /// nuisance is not hard (`Puyo.cpp:53`), so the bounce goes through it.
    fn land(
        &mut self,
        cell: impl Fn(i32, i32) -> Option<PuyoView>,
        seat: usize,
        (x, y): (i32, i32),
        tick: u32,
        end: f32,
    ) {
        if let Some(PuyoView {
            kind: PuyoKind::Color(_),
            ..
        }) = cell(x, y)
        {
            self.bounces.push(Bounce {
                seat,
                x,
                y,
                start: tick,
                multiplier: 0.0,
                end,
            });
        }
        for i in 0..4 {
            let row = y - i;
            if row < 0 {
                break;
            }
            if cell(x, row).is_some_and(|p| p.rise == 0) {
                self.bounces.push(Bounce {
                    seat,
                    x,
                    y: row,
                    start: tick + 1,
                    multiplier: 1.0 / 2f32.powi(i),
                    end,
                });
            }
        }
    }

    /// The bounce timer of `(x, y)` at `time` (in Ticks), if it bounces: the
    /// latest bounce begun by then.
    fn bounce_at(&self, seat: usize, x: i32, y: i32, time: f32) -> Option<(f32, &Bounce)> {
        self.bounces
            .iter()
            .rev()
            .find(|b| b.seat == seat && b.x == x && b.y == y && b.start as f32 <= time)
            .map(|b| (2.0 + 2.0 * (time - b.start as f32), b))
            .filter(|(t, b)| *t < b.end)
    }

    fn expire(&mut self, time: f32) {
        self.bounces
            .retain(|b| 2.0 + 2.0 * (time - b.start as f32) < b.end);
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
        // `m_bottomY` is the row of a hard puyo under it, and there are none.
        let bottom = 0;
        let reach = 1.2 - 0.2 * ((5 - b.y + bottom).max(0) + 1) as f32;
        wave * ROW * 1.14 * reach.min(b.multiplier) + 1.0 + (-t / 2.0).exp()
    } else {
        0.0
    };
    (sx, sy, dy)
}

/// What the arena draws: the Tick just played.
struct Moment<'a> {
    current: &'a Match,
    /// In Ticks, on the same clock as cues: the current Tick's count.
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
    let cx = show::column_centre(x);
    let p = view.cell(x, y)?;
    let rise = p.rise as f32;
    let bounce = if p.rise == 0 {
        anims.bounce_at(seat, x, y, moment.time)
    } else {
        None
    };
    let (sx, sy, dy) = bounce.map_or((1.0, 1.0, 0.0), |(t, b)| bounce_shape(t, b));
    // A lost field falls away, every puyo on its own (`Field::loseDrop`).
    let losing = view.lose_timer() > 0;
    let fallen = if losing {
        show::lose_drop(x, view.lose_timer() as f32)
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
    // Linked upwards, it is as tall as it takes to reach under that puyo.
    let height = if links & 2 != 0 {
        (ROW + pixels::LINK_REACH) / PUYO
    } else {
        show::FIELD_SQUEEZE
    };
    Some(Look::new(
        puyo_rect(
            l,
            cx,
            row_bottom(y as f32) - rise / 4.0 + dy + fallen,
            sx,
            sy * height,
        ),
        Some(puyo_tile(p.kind, links)),
        Some(p.kind),
    ))
}

/// The falling piece's sprites (`MovePuyo::draw`), with a triplet's or
/// quadruplet's eyes.
fn piece_looks(
    moment: &Moment,
    show: &SeatShow,
    l: &SeatLayout,
    seat: usize,
    quad_centre: f32,
) -> Vec<Look> {
    let view = moment.current.view().seat(seat);
    let Some(piece) = view.shown_piece() else {
        return Vec::new();
    };
    // Rows above the cell the piece is drawn at: 1 as it enters a row, 0
    // once its fall counter is full (`MovePuyo::setSpriteY`).
    let lift = (100 - piece.fall_counter.clamp(0, 100)) as f32 / 100.0;
    let (_, y, _) = piece.cells[0];
    let axis = vec2(show.piece_x, row_bottom(y as f32) - lift * ROW - PUYO / 2.0);
    show::piece_sprites(&piece, axis, show::piece_angle(&piece), quad_centre)
        .iter()
        .map(|part| Look::part(part, l.scale, Vec2::ZERO))
        .collect()
}

/// The holder's sprites (`NextPuyo::draw`); sprites wholly outside the
/// holder are not drawn.
fn next_looks(show: &SeatShow, l: &SeatLayout, quad_centre: f32) -> Vec<Option<Look>> {
    let holder = Rect::new(0.0, 0.0, NEXT_HOLDER.x * l.scale, NEXT_HOLDER.y * l.scale);
    show::holder_sprites(&show.next, l.local, quad_centre)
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
            if image.image != *h || image.rect.map(pixels::logical_tile) != look.tile {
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
fn advance_animations(arena: Option<ResMut<ArenaMatch>>, mut anims: ResMut<ArenaAnimations>) {
    let Some(mut arena) = arena else {
        return;
    };
    if arena.is_added() {
        // A new Match: its Ticks count from 0 again.
        *anims = ArenaAnimations::default();
    }
    let cues = arena.take_cues();
    anims.take(cues, arena.current());
    anims.expire(moment(&arena).time);
}

fn moment(arena: &ArenaMatch) -> Moment<'_> {
    let current = arena.current();
    Moment {
        current,
        time: current.view().tick() as f32,
    }
}

fn draw_cells(
    arena: Option<Res<ArenaMatch>>,
    anims: Res<ArenaAnimations>,
    skin: Res<ArenaSkin>,
    mut cells: SpriteQuery<CellSprite>,
) {
    let Some(arena) = arena else { return };
    let moment = moment(&arena);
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
    skin: Res<ArenaSkin>,
    mut pieces: SpriteQuery<PieceSprite>,
) {
    let Some(arena) = arena else { return };
    let moment = moment(&arena);
    let seats = moment.current.view().seat_count();
    let looks: Vec<Vec<Look>> = (0..seats)
        .map(|seat| {
            let l = SeatLayout::of(seat, seats);
            piece_looks(&moment, arena.show(seat), &l, seat, skin.quad_centre)
        })
        .collect();
    for (p, rect, node, image, fill, transform) in &mut pieces {
        let look = looks.get(p.0).and_then(|l| l.get(p.1)).cloned();
        show((rect, node, image, fill, transform), look, &skin.puyo);
    }
}

fn draw_next(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut nexts: SpriteQuery<NextSprite>,
) {
    let Some(arena) = arena else { return };
    let seats = arena.current().view().seat_count();
    let looks: Vec<Vec<Option<Look>>> = (0..seats)
        .map(|seat| {
            next_looks(
                arena.show(seat),
                &SeatLayout::of(seat, seats),
                skin.quad_centre,
            )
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
    let shown: Vec<show::Trays> = (0..seats).map(|i| show::trays(&view.seat(i))).collect();
    for (t, rect, node, mut image, mut fill, transform) in &mut trays {
        let Some(shown) = shown.get(t.seat) else {
            continue;
        };
        let l = SeatLayout::of(t.seat, seats);
        let bounce = arena.trays(t.seat);
        let (amount, aside, bounce) = match t.tray {
            TrayKind::Normal => (shown.normal, shown.normal_aside, bounce.normal),
            TrayKind::Fever => (shown.fever, false, bounce.fever),
        };
        let at = if aside { show::TRAY_ASIDE } else { Vec2::ZERO };
        let look = tray_tiles(amount.max(0))
            .get(t.index)
            .zip(bounce.sprite(t.index))
            .map(|(&(value, tile), scale)| {
                // Scaled about the sprite's centre (`setCenter(16, 16)`).
                let size = if skin.puyo.is_none() {
                    // Placeholder: smaller circles for smaller values.
                    match value {
                        720 => 30.0,
                        360 => 28.0,
                        180 => 26.0,
                        30 => 22.0,
                        6 => 16.0,
                        _ => 10.0,
                    }
                } else {
                    PUYO
                } * scale;
                let (cx, cy) = (at.x + 32.0 * t.index as f32 + 16.0, at.y - 32.0);
                let rect = l.at(cx - size / 2.0, cy - size / 2.0, size, size);
                Look::new(rect, Some(tile), Some(PuyoKind::Nuisance))
            });
        let tint = if aside { show::TRAY_DARKEN } else { 1.0 };
        let color = Color::srgb(tint, tint, tint);
        if image.color != color {
            image.color = color;
        }
        show(
            (rect, node, image.reborrow(), fill.reborrow(), transform),
            look,
            &skin.puyo,
        );
        if skin.puyo.is_none() && aside {
            let dark = placeholder_color(PuyoKind::Nuisance).to_srgba() * tint;
            fill.set_if_neq(BackgroundColor(Color::Srgba(dark.with_alpha(1.0))));
        }
    }
}

/// Makes the effect sprites the popping puyos will need, before the frame
/// that shows them. None is ever despawned, so a chain makes sprites only
/// while its links outgrow every one before.
fn grow_effects(
    mut commands: Commands,
    arena: Option<Res<ArenaMatch>>,
    mut layers: Query<(Entity, &mut EffectLayer)>,
) {
    let Some(arena) = arena else { return };
    let seats = arena.current().view().seat_count();
    for (entity, mut layer) in &mut layers {
        if layer.seat >= seats {
            continue;
        }
        let needed = arena.effects(layer.seat).sprites_ahead();
        if needed <= layer.slots {
            continue;
        }
        let scale = SeatLayout::of(layer.seat, seats).scale;
        for slot in layer.slots..needed {
            spawn_effect_sprite(&mut commands, entity, layer.seat, slot, scale);
        }
        layer.slots = needed;
    }
}

fn set_visible(visibility: &mut Mut<Visibility>, on: bool) {
    visibility.set_if_neq(if on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

/// Popping puyos and their particles.
#[allow(clippy::type_complexity)]
fn draw_effects(
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut sprites: Query<(
        Entity,
        &EffectSprite,
        &mut Visibility,
        &mut UiTransform,
        &mut ImageNode,
        &mut BackgroundColor,
        &mut Node,
    )>,
    parents: Query<&ChildOf>,
    roots: Query<&ArenaRoot>,
) {
    let Some(arena) = arena else { return };
    let seats = arena.current().view().seat_count();
    let drawn: Vec<Vec<FieldSprite>> = (0..seats)
        .map(|seat| arena.effects(seat).sprites().collect())
        .collect();
    for (entity, e, mut visible, mut transform, mut image, mut fill, mut node) in &mut sprites {
        let look = drawn.get(e.seat).and_then(|d| d.get(e.slot));
        set_visible(&mut visible, look.is_some());
        let Some(look) = look else { continue };
        let Some((root, dpi)) = root_scale(entity, &parents, &roots) else {
            continue;
        };
        let unit = SeatLayout::of(e.seat, seats).scale * root;
        let size = if skin.puyo.is_some() {
            look.size
        } else {
            Vec2::splat(look.placeholder)
        };
        let corner = (look.centre - Vec2::splat(PUYO / 2.0)) * unit;
        transform.set_if_neq(UiTransform {
            translation: Val2::px(corner.x, corner.y),
            scale: size / PUYO,
            ..UiTransform::IDENTITY
        });
        if let Some(sheet) = &skin.puyo {
            let tile = Some(pixels::within_tile(look.tile, size * unit * dpi));
            if image.image != *sheet {
                image.image = sheet.clone();
            }
            if image.rect != tile {
                image.rect = tile;
            }
        } else {
            fill.set_if_neq(BackgroundColor(placeholder_color(look.kind)));
            let round = BorderRadius::all(percent(50));
            if node.border_radius != round {
                node.border_radius = round;
            }
        }
    }
}

fn draw_chain_words(
    arena: Option<Res<ArenaMatch>>,
    mut words: Query<(&ChainWordNode, &mut ArenaRect, &mut Visibility, &Children)>,
    mut parts: Query<(&ChainWordPart, &mut ImageNode, &mut Visibility), Without<ChainWordNode>>,
    mut texts: Query<&mut Text, With<ChainWordText>>,
) {
    let Some(arena) = arena else { return };
    let seats = arena.current().view().seat_count();
    for (node, mut rect, mut visible, children) in &mut words {
        let word = (node.0 < seats)
            .then(|| arena.effects(node.0).word())
            .flatten();
        set_visible(&mut visible, word.is_some());
        let Some(word) = word else { continue };
        let l = SeatLayout::of(node.0, seats);
        // `ChainWord::move` scales the step by the Seat's size, and the
        // field it is drawn in scales it again.
        let risen = effects::WORD_RISE * l.scale * word.rises() as f32;
        let at = word.origin() - vec2(0.0, risen);
        rect.set_if_neq(l.at(at.x, at.y, 96.0, WORD_HEIGHT));
        for child in children {
            if let Ok((part, mut image, mut visible)) = parts.get_mut(*child) {
                let digit = match part {
                    ChainWordPart::Ones => word.chain % 10,
                    ChainWordPart::Tens => word.chain / 10 % 10,
                    ChainWordPart::Word => continue,
                };
                set_visible(
                    &mut visible,
                    *part == ChainWordPart::Ones || word.chain >= 10,
                );
                let x = 20.0 * digit as f32;
                let tile = Rect::new(x, 0.0, x + 20.0, WORD_HEIGHT);
                if image.rect.map(pixels::logical_tile) != Some(tile) {
                    image.rect = Some(tile);
                }
            } else if let Ok(mut text) = texts.get_mut(*child) {
                let value = format!("{} Chain!", word.chain);
                if text.0 != value {
                    text.0 = value;
                }
            }
        }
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
                digit_rect(d.0, seats, d.1),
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

/// The attack and defence lights (`LightEffect::draw`): each light's tail
/// pieces, the flying light, and the hit star where it lands, white and
/// alpha-blended like Legacy's sprites. More sprites are made when more
/// lights fly than there are slots.
#[allow(clippy::type_complexity)]
fn draw_lights(
    mut commands: Commands,
    arena: Option<Res<ArenaMatch>>,
    skin: Res<ArenaSkin>,
    mut layers: Query<(Entity, &mut LightSlots), With<LightLayer>>,
    mut sprites: Query<(
        &LightSprite,
        &mut ArenaRect,
        &mut Node,
        &mut ImageNode,
        &mut BackgroundColor,
        &mut UiTransform,
    )>,
) {
    let Some(arena) = arena else { return };
    let lights = arena.lights();
    for (layer, mut slots) in &mut layers {
        while slots.0 < lights.len() {
            spawn_light_slot(&mut commands, layer, slots.0, &skin);
            slots.0 += 1;
        }
    }
    let seats = arena.current().view().seat_count();
    struct Drawn {
        tail: Vec<(Vec2, f32)>,
        head: Option<Vec2>,
        end: Vec2,
        hit: Option<show::HitStar>,
    }
    let drawn: Vec<Drawn> = lights
        .iter()
        .filter(|l| l.from < seats && l.to < seats)
        .map(|l| {
            let (from, to) = (SeatLayout::of(l.from, seats), SeatLayout::of(l.to, seats));
            let path = l.path((from.field, from.scale, from.local), (to.field, to.scale));
            Drawn {
                tail: l.tail(&path),
                head: l.head(&path),
                end: path.end,
                hit: l.hit(),
            }
        })
        .collect();
    let art = &skin.light;
    for (sprite, mut rect, mut node, mut image, mut fill, mut transform) in &mut sprites {
        let LightSprite(slot, part) = *sprite;
        let look = drawn.get(slot).and_then(|d| match part {
            LightPart::Tail(k) => d
                .tail
                .get(k)
                .map(|&(at, alpha)| (at, LIGHT_TAIL_SIZE, alpha, 0.0, art.tail.is_some())),
            LightPart::Head => d.head.map(|at| {
                let size = if art.ball.is_some() {
                    LIGHT_BALL
                } else {
                    PLACEHOLDER_BALL
                };
                (at, size, 1.0, 0.0, art.ball.is_some())
            }),
            LightPart::Hit(back) => d.hit.map(|h| {
                let angle = if back { -h.angle } else { h.angle };
                let size = if art.hit.is_some() {
                    LIGHT_HIT
                } else {
                    LIGHT_HIT / 4.0
                };
                (d.end, size * h.scale, h.alpha, angle, art.hit.is_some())
            }),
        });
        set_display(&mut node, look.is_some());
        let Some((at, size, alpha, angle, has_art)) = look else {
            continue;
        };
        let half = size / 2.0;
        rect.set_if_neq(ArenaRect::new(at.x - half, at.y - half, size, size));
        let turn = Rot2::degrees(angle);
        if transform.rotation != turn {
            transform.rotation = turn;
        }
        let color = Color::WHITE.with_alpha(alpha);
        if has_art {
            if image.color != color {
                image.color = color;
            }
        } else {
            fill.set_if_neq(BackgroundColor(color));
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
    mut crosses: Query<(&DeathCross, &mut Node), CrossOnly>,
    mut loses: Query<(&LoseArt, &mut Node, &mut UiTransform), Without<WinArt>>,
    mut wins: Query<(&WinArt, &mut Node, &mut ArenaRect), Without<LoseArt>>,
) {
    let Some(arena) = arena else { return };
    let view = arena.current().view();
    let seats = view.seat_count();
    // Every Rule Set but Tsu also loses on the cell right of the spawn cell
    // (`m_doubleSpawn`), and Legacy marks it too.
    let double_spawn = !matches!(view.rule_set(), RuleSetKind::Tsu | RuleSetKind::OfflineTsu);
    for (cross, mut node) in &mut crosses {
        set_display(&mut node, cross.0 < seats && (cross.1 == 0 || double_spawn));
    }
    for (art, mut node, mut transform) in &mut loses {
        let scale = (art.0 < seats && view.seat(art.0).lost())
            .then(|| show::lose_art_scale(view.seat(art.0).lose_timer() as f32))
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
            let t = arena.show(art.0).won_for as f32;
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
    let view = arena.current().view();
    let seats = view.seat_count();
    let tick = view.tick();
    let gauge_shown = !matches!(
        view.rule_set(),
        RuleSetKind::Tsu | RuleSetKind::OfflineTsu | RuleSetKind::Endless
    );
    for (field, mut transform, mut image) in &mut fields {
        if field.0 >= seats {
            continue;
        }
        let s = view.seat(field.0);
        let t = s.fever().transition as f32;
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
                (advance_animations, grow_effects),
                (
                    draw_effects,
                    draw_chain_words,
                    draw_cells,
                    draw_pieces,
                    draw_next,
                    draw_trays,
                    draw_scores,
                    draw_marks,
                    draw_fever,
                    draw_lights,
                ),
                apply_arena_rects,
                pixels::keep_sampling_in_tiles,
            )
                .chain()
                .before(bevy::ui::UiSystems::Prepare),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(cells: &[Option<PuyoKind>]) -> impl Fn(i32, i32) -> Option<PuyoView> + '_ {
        move |x, y| {
            (x == 2 && y >= 0)
                .then(|| cells.get(y as usize).copied().flatten())
                .flatten()
                .map(|kind| PuyoView { kind, rise: 0 })
        }
    }

    const RED: Option<PuyoKind> = Some(PuyoKind::Color(PuyoColor::Red));
    const NUISANCE: Option<PuyoKind> = Some(PuyoKind::Nuisance);

    /// `(timer, multiplier)` of the bounce drawn at `(2, y)` at `time`.
    fn drawn(anims: &ArenaAnimations, y: i32, time: u32) -> Option<(f32, f32)> {
        anims
            .bounce_at(0, 2, y, time as f32)
            .map(|(t, b)| (t, b.multiplier))
    }

    /// Legacy squashes and bounces a nuisance that lands, and the puyos under
    /// it: `NuisancePuyo::landProper` (`Puyo.cpp:404-412`) leaves its timer at
    /// 0 on the landing Tick; on the next one `Field::fallPuyo`
    /// (`Field.cpp:928-934`) restarts it at 2 and `Field::searchBounce`
    /// (`Field.cpp:1003-1037`) walks down the column, stopping only at a hard
    /// puyo (`m_hard`, false for nuisance, `Puyo.cpp:53`), with multipliers
    /// 1, 1/2, 1/4 and 1/8 over four rows.
    #[test]
    fn a_landing_nuisance_and_the_puyos_under_it_bounce() {
        let mut anims = ArenaAnimations::default();
        let cells = [RED, NUISANCE, NUISANCE, NUISANCE];
        anims.land(column(&cells), 0, (2, 3), 10, BOUNCE_END);
        // The landing Tick: nothing moves yet.
        for y in 0..4 {
            assert_eq!(drawn(&anims, y, 10), None, "row {y}");
        }
        // The next Tick: timer 2 down the column, through the nuisance.
        assert_eq!(drawn(&anims, 3, 11), Some((2.0, 1.0)));
        assert_eq!(drawn(&anims, 2, 11), Some((2.0, 0.5)));
        assert_eq!(drawn(&anims, 1, 11), Some((2.0, 0.25)));
        assert_eq!(drawn(&anims, 0, 11), Some((2.0, 0.125)));
        // +2 a Tick (`m_puyoBounceSpeed`); drawn through timer 48, gone once
        // it passes `m_puyoBounceEnd` 50 (`Field::bouncePuyo`).
        assert_eq!(drawn(&anims, 3, 12), Some((4.0, 1.0)));
        assert_eq!(drawn(&anims, 3, 34), Some((48.0, 1.0)));
        assert_eq!(drawn(&anims, 3, 35), None);
        // At timer 4 the landed nuisance is squashed (`Puyo::bounce`,
        // `Puyo.cpp:235-239`).
        let (t, b) = anims.bounce_at(0, 2, 3, 12.0).unwrap();
        let (sx, sy, _) = bounce_shape(t, b);
        assert!(sx > 1.0 && sy < 1.0, "{sx} {sy}");
    }

    /// A colour puyo landing on nuisance: on its landing Tick its own timer
    /// is 2 (`Puyo::landProper`, `Puyo.cpp:211-220`) with its multiplier
    /// still 0; the next Tick the bounce reaches the nuisance under it.
    #[test]
    fn a_nuisance_under_a_landing_puyo_bounces() {
        let mut anims = ArenaAnimations::default();
        let cells = [NUISANCE, NUISANCE, RED];
        anims.land(column(&cells), 0, (2, 2), 10, BOUNCE_END);
        assert_eq!(drawn(&anims, 2, 10), Some((2.0, 0.0)));
        assert_eq!(drawn(&anims, 1, 10), None);
        assert_eq!(drawn(&anims, 2, 11), Some((2.0, 1.0)));
        assert_eq!(drawn(&anims, 1, 11), Some((2.0, 0.5)));
        assert_eq!(drawn(&anims, 0, 11), Some((2.0, 0.25)));
    }

    /// In fever `m_puyoBounceEnd` is 40 (`Player::startFever`,
    /// `Player.cpp:1998-2001`): drawn through timer 38, as at 40 it ends.
    #[test]
    fn a_fever_bounce_ends_at_40() {
        let mut anims = ArenaAnimations::default();
        let cells = [NUISANCE];
        anims.land(column(&cells), 0, (2, 0), 10, FEVER_BOUNCE_END);
        assert_eq!(drawn(&anims, 0, 29), Some((38.0, 1.0)));
        assert_eq!(drawn(&anims, 0, 30), None);
    }
}
