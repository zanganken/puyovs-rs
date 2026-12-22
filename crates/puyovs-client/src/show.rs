//! What the arena shows beyond the Match's own state, as Legacy Build 31
//! draws it: the next-piece holder's slide (`NextPuyo`), the falling
//! piece's sprites, rotation, eyes and sideways slide (`MovePuyo`), the
//! score's point × bonus flash (`ScoreCounter`), the field falling away
//! on a loss (`Field::loseDrop`), the win and lose art's sway, and the
//! fever's field turn and background (`Player::startFever`, `endFever`,
//! `drawFieldFeverBack`) and gauge (`FeverCounter`).
//!
//! Legacy steps these once per frame at 60 frames a second, one frame per
//! Tick, so here they step once per Tick with the Match
//! ([`SeatShow::step`], called by [`ArenaMatch::tick`]); the arena draws
//! the current Tick. Positions are in
//! Legacy's units: field pixels from the field's top-left corner, or
//! holder pixels from the next-piece holder's.
//!
//! [`ArenaMatch::tick`]: crate::play::ArenaMatch::tick

use crate::effects::Rng;
use bevy::math::{Rect, Vec2, vec2};
use puyovs_core::game::{
    Color, Event, MatchView, Phase, PieceShape, PieceView, PoppedGroup, PuyoKind, RuleSetKind,
    SeatView,
};

/// A puyo sprite's size on the sheet (`kPuyoX`, `kPuyoY`).
const PUYO: f32 = 32.0;
/// From one column of the field to the next. Legacy's grid is 32 wide, but
/// it draws the puyos 30 apart (`Puyo::updateSprite`, `Puyo.cpp:119-122`),
/// the official games' proportion to the rows.
pub const COLUMN: f32 = 30.0;
/// From one row to the next (`gridHeight`).
pub const ROW: f32 = 28.0;
/// Column 0's centre, which centres the 6 columns in the 192 px field
/// (Legacy's is at 19, left of centre).
const FIRST_COLUMN: f32 = 21.0;
/// The middle of a field.
const FIELD_MIDDLE: f32 = 96.0;
/// How much shorter than its tile a puyo on the field is drawn
/// (`m_scaleYcor`, `Puyo.cpp:36, 125`): about 0.938, so that puyos overlap
/// by 2 px down a column too. Legacy draws the falling piece at its full
/// height.
pub const FIELD_SQUEEZE: f32 = ROW / ((PUYO + ROW) / 2.01);
/// Ticks the holder takes to bring the next pair in (`m_goNext`).
pub const NEXT_SLIDE_TICKS: i32 = 16;
/// The next-next pair's scale (`33/48`).
pub const SMALL_PAIR: f32 = 33.0 / 48.0;
/// Ticks the score shows point × bonus after a link (`ScoreCounter`).
pub const FLASH_TICKS: u32 = 30;
/// Ticks of losing before the lose art shows (`Player::drawLose`).
pub const LOSE_ART_AFTER: i32 = 60;
/// Digits the score shows, as in the official games (Legacy's shows 9).
pub const SCORE_DIGITS: usize = 8;
/// The highest score shown; the Match's own keeps counting past it.
pub const SCORE_SHOWN_MAX: i32 = 99_999_999;
/// The `×` glyph of `score.png`, after the digits 0-9.
pub const TIMES_GLYPH: u8 = 10;

/// A pair in the next-piece holder: its two colours as dealt (axis first)
/// and the shape it comes as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub colors: (Color, Color),
    pub shape: PieceShape,
}

/// The next-piece holder (`NextPuyo`): the piece just dealt (pair 1), the
/// next one (pair 2) and the one after (pair 3). When a piece is dealt,
/// pair 1 rises out of the holder at 6 px a Tick, pair 2 grows from 33/48
/// size to full while it moves into pair 1's place, and pair 3 rises into
/// pair 2's, over [`NEXT_SLIDE_TICKS`].
#[derive(Debug, Clone, PartialEq)]
pub struct NextHolder {
    pub pairs: [Option<Pair>; 3],
    /// Slide steps taken since the last deal, up to 16.
    pub go_next: i32,
    /// Pair 1's top, holder pixels.
    pub pair1_y: f32,
    /// Pair 2's distance from the holder's inner edge (the field's side),
    /// and its top.
    pub pair2_x: f32,
    pub pair2_y: f32,
    /// Pair 3's top.
    pub pair3_y: f32,
    pub pair2_scale: f32,
}

/// Pair 1's and pair 3's distance from the holder's inner edge.
pub const PAIR1_X: f32 = 25.0;
pub const PAIR3_X: f32 = 47.0;

impl NextHolder {
    fn dealt(pairs: [Option<Pair>; 3]) -> Self {
        Self {
            pairs,
            go_next: 0,
            pair1_y: 40.0,
            pair2_x: PAIR3_X,
            pair2_y: 96.0,
            pair3_y: 160.0,
            pair2_scale: SMALL_PAIR,
        }
    }

    /// `NextPuyo::play`, once a Tick while the Seat plays.
    fn play(&mut self) {
        if self.go_next >= NEXT_SLIDE_TICKS && self.pair1_y > 0.0 {
            self.pair1_y -= 4.0;
        }
        if self.go_next < NEXT_SLIDE_TICKS {
            self.pair1_y -= 6.0;
            self.pair3_y -= 4.0;
            self.pair2_x -= 22.0 / 16.0;
            self.pair2_y -= 56.0 / 16.0;
            self.pair2_scale = (33.0 + self.go_next as f32) / 48.0;
            self.go_next += 1;
        }
    }
}

/// Whether the holder is active (`m_nextPuyoActive`) at the start of a
/// Match: Endless Fever, Endless Fever VS and Non-stop Fever start with it
/// off, and the first Move phase turns it on (`Player::play`), so only
/// the first deal's slide is held back.
pub fn next_slides(rules: RuleSetKind) -> bool {
    !matches!(
        rules,
        RuleSetKind::EndlessFever | RuleSetKind::EndlessFeverVs | RuleSetKind::NonStopFever
    )
}

/// The score's point × bonus, shown for a while after each link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flash {
    /// The Tick count after the link's Tick.
    pub at: u32,
    pub point: i32,
    pub bonus: i32,
}

/// The fever background's colours (`tunnelShaderColor`): each fever chain
/// that drops picks another of the first five.
pub const FEVER_COLORS: [[f32; 3]; 6] = [
    [0.0, 0.0, 1.0],
    [0.0, 0.7, 0.0],
    [0.8, 0.1, 0.1],
    [0.8, 0.0, 0.8],
    [0.8, 0.8, 0.0],
    [1.0, 1.0, 1.0],
];

/// One Seat's presentation state, stepped once per Tick.
#[derive(Debug, Clone, PartialEq)]
pub struct SeatShow {
    pub next: NextHolder,
    /// The falling piece's axis, field pixels from the left to its centre
    /// (`m_posReal[0].x`): it follows the piece's column 15 px a Tick.
    pub piece_x: f32,
    pub flash: Option<Flash>,
    /// The fever background's tint, and the colour it moves towards.
    pub fever_tint: [f32; 3],
    pub fever_color: usize,
    chains_dropped: u32,
    /// `m_nextPuyoActive`: the holder slides.
    next_active: bool,
    /// Ticks the Seat has shown as the winner.
    pub won_for: u32,
    rng: Rng,
}

/// The centre of column `x`, field pixels.
pub fn column_centre(x: i32) -> f32 {
    FIRST_COLUMN + COLUMN * x as f32
}

/// The left edge of column `x`'s 32 px puyos, field pixels.
pub fn cell_left(x: i32) -> f32 {
    column_centre(x) - PUYO / 2.0
}

/// The holder's pairs: the first three of `colors`, dealt from turn
/// `turn` on.
fn pairs(view: &SeatView, colors: &[(Color, Color)], turn: u32) -> [Option<Pair>; 3] {
    let mut out = [None; 3];
    for (k, &colors) in colors.iter().take(3).enumerate() {
        out[k] = Some(Pair {
            colors,
            shape: view.shape_of_turn(turn + k as u32),
        });
    }
    out
}

impl SeatShow {
    /// The Seat at the start of a Match: the holder shows the first three
    /// pairs, still (`Player::initValues`).
    pub fn new(view: &SeatView, seat: usize, rules: RuleSetKind) -> Self {
        Self {
            next: NextHolder::dealt(pairs(view, &view.next_pairs(), 0)),
            piece_x: column_centre(2),
            flash: None,
            fever_tint: FEVER_COLORS[0],
            fever_color: 0,
            chains_dropped: view.fever().chains_dropped,
            next_active: next_slides(rules),
            won_for: 0,
            rng: Rng::new(seat, 0x9e37_79b9),
        }
    }

    /// One Tick: `before` and `after` are the Seat either side of it, and
    /// `events` what the Tick made for it. `tick` is the Tick count after.
    pub fn step(&mut self, before: &SeatView, after: &SeatView, events: &[&Event], tick: u32) {
        // `Player::play` moves the holder before the Phase handlers run.
        if before.phase().legacy_number() > 0 && self.next_active {
            self.next.play();
        }
        // `Player::play`: steering a piece starts the holder if it is off.
        if before.phase() == Phase::Move {
            self.next_active = true;
        }
        let dealt = after.phase() == Phase::Move && before.phase() != Phase::Move;
        // `MovePuyo::moveSpriteX` slides the pair on every Tick it is shown,
        // so a pair frozen by a win still ends its slide.
        if let Some(piece) = after.shown_piece() {
            if dealt {
                // `Player::prepare`: the holder takes the queue as it was
                // with the dealt piece still at its head; `setSpriteX`.
                let mut colors = vec![piece.colors];
                colors.extend(after.next_pairs());
                self.next = NextHolder::dealt(pairs(after, &colors, after.turns()));
                self.piece_x = column_centre(2);
            } else if let Some(old) = before.shown_piece() {
                self.piece_x = slide_towards(self.piece_x, column_centre(old.cells[0].0));
            }
        }
        for event in events {
            if let Event::Popped { point, bonus, .. } = event {
                self.flash = Some(Flash {
                    at: tick,
                    point: *point,
                    bonus: *bonus,
                });
            }
        }
        let fever = after.fever();
        if fever.chains_dropped != self.chains_dropped {
            self.chains_dropped = fever.chains_dropped;
            // `Player::dropFeverChain`: another colour.
            let old = self.fever_color;
            while self.fever_color == old {
                self.fever_color = self.rng.below(5) as usize;
            }
        }
        if fever.active {
            // `drawFieldFeverBack`: 0.01 a frame towards the colour.
            let target = FEVER_COLORS[self.fever_color];
            for (c, t) in self.fever_tint.iter_mut().zip(target) {
                if (*c * 100.0).round() < (t * 100.0).round() {
                    *c += 0.01;
                } else {
                    *c -= 0.01;
                }
            }
        }
        if after.won() {
            self.won_for += 1;
        }
    }

    /// The score's glyphs at Tick count `now` (`ScoreCounter::draw`):
    /// for [`FLASH_TICKS`] Ticks after a link, its bonus, `×` and point
    /// right-aligned with the rest blank; otherwise the score, at most
    /// [`SCORE_SHOWN_MAX`].
    pub fn score_glyphs(&self, score: i32, now: u32) -> [Option<u8>; SCORE_DIGITS] {
        let mut out = [None; SCORE_DIGITS];
        match self.flash {
            Some(f) if f.point != 0 && now.saturating_sub(f.at) <= FLASH_TICKS => {
                // Left to right: the point, `×`, the bonus.
                let mut glyphs = digits(f.point.max(0) as u64);
                glyphs.reverse();
                glyphs.push(TIMES_GLYPH);
                let mut bonus = digits(f.bonus.max(0) as u64);
                bonus.reverse();
                glyphs.extend(bonus);
                let shown = &glyphs[glyphs.len().saturating_sub(SCORE_DIGITS)..];
                let start = SCORE_DIGITS - shown.len();
                for (slot, g) in out[start..].iter_mut().zip(shown) {
                    *slot = Some(*g);
                }
            }
            _ => {
                let score = score.clamp(0, SCORE_SHOWN_MAX) as u64;
                for (i, slot) in out.iter_mut().enumerate() {
                    *slot = Some(((score / 10u64.pow((SCORE_DIGITS - 1 - i) as u32)) % 10) as u8);
                }
            }
        }
        out
    }
}

/// The decimal digits of `n`, last first.
fn digits(mut n: u64) -> Vec<u8> {
    let mut out = vec![(n % 10) as u8];
    n /= 10;
    while n > 0 {
        out.push((n % 10) as u8);
        n /= 10;
    }
    out
}

/// `MovePuyo::moveSpriteX`: half a column a Tick towards `target`, snapping
/// once within half a column.
fn slide_towards(x: f32, target: f32) -> f32 {
    let half = COLUMN / 2.0;
    let mut x = if x < target {
        x + half
    } else if x > target {
        x - half
    } else {
        x
    };
    if (x < target && x > target - half) || (x > target && x < target + half) {
        x = target;
    }
    x
}

/// The falling piece's turn, in degrees clockwise from its second puyo
/// straight up (`m_movePuyoAngle`): the rotation, eased by the rotation
/// counter, and by the flip counter while a flip turns it.
pub fn piece_angle(piece: &PieceView) -> f32 {
    let flip = if piece.flip { 1.0 } else { 0.0 };
    piece.rotation as f32 * 90.0
        + piece.rotate_counter as f32 / 8.0 * 90.0
        + piece.flip_counter as f32 / 8.0 * 180.0 * flip
}

/// How far a puyo in `column` has fallen after `ticks` Ticks of losing
/// (`Field::loseDrop`): it starts at a speed set by its column and gains
/// 0.2 px a Tick each Tick. Fractional Ticks ease between whole ones.
pub fn lose_drop(column: i32, ticks: f32) -> f32 {
    let start = ((((column + 2) as f64).sqrt() * 12.0) as i32 % 10) as f32 / 2.0;
    let k = ticks.max(0.0);
    let whole = k.floor();
    let at = |k: f32| k * start + 0.1 * k * (k + 1.0);
    at(whole) + (at(whole + 1.0) - at(whole)) * (k - whole)
}

/// The lose art's scale after `timer` Ticks of losing, if it shows yet.
pub fn lose_art_scale(timer: f32) -> Option<f32> {
    (timer > LOSE_ART_AFTER as f32)
        .then(|| 1.0 + 0.1 * ((timer - LOSE_ART_AFTER as f32) / 20.0).sin())
}

/// How far the win art sways down after `ticks` Ticks of winning.
pub fn win_art_sway(ticks: f32) -> f32 {
    10.0 * (ticks / 20.0).sin()
}

/// The field's width scale while it turns into or out of fever
/// (`m_transformScale`), at `transition` in `phase`.
pub fn fever_turn_scale(phase: Phase, transition: f32) -> f32 {
    match phase {
        Phase::PrepareFever if transition > 50.0 && transition <= 100.0 => {
            1.0 - (transition - 50.0) / 50.0
        }
        Phase::PrepareFever if transition > 100.0 && transition <= 150.0 => {
            (transition - 100.0) / 50.0
        }
        Phase::EndFever if transition > 0.0 && transition <= 50.0 => 1.0 - transition / 50.0,
        Phase::EndFever if transition > 50.0 && transition <= 100.0 => (transition - 50.0) / 50.0,
        _ => 1.0,
    }
}

/// Whether the field shows the fever background: in fever, once the field
/// has turned over into it, and until it turns back.
pub fn shows_fever_field(view: &SeatView) -> bool {
    let fever = view.fever();
    fever.active && !(view.phase() == Phase::PrepareFever && fever.transition <= 100)
}

/// What a Seat's two garbage trays show (`m_normalTray`, `m_feverTray`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trays {
    /// The normal tray's garbage: its `cq + gq` (`Player::updateTray`,
    /// `Player.cpp:820-838`).
    pub normal: i32,
    /// The fever tray's, drawn over the normal tray's place, on top of it
    /// (`Player.cpp:113, 2626-2627`). Empty outside fever.
    pub fever: i32,
    /// The normal tray moved aside, 16 px left and up, and darkened to
    /// 180/255: from the end of the turn into fever (`Player.cpp:2002-2003`)
    /// until the field turns back (`Player.cpp:2197-2198`).
    pub normal_aside: bool,
}

/// What the trays show after the current Tick. Legacy redraws a tray on
/// every change of its garbage (each `cq`/`gq` change calls `updateTray`:
/// the attack as its light lands, `Player.cpp:1614-1615`; the offset,
/// `:1635-1649`; the drop, `Field.cpp:1499-1502`), so the trays follow the
/// garbage Tick by Tick.
pub fn trays(view: &SeatView) -> Trays {
    let (normal, fever) = (view.garbage(), view.fever_garbage());
    let f = view.fever();
    Trays {
        normal: normal.incoming + normal.ready,
        fever: fever.incoming + fever.ready,
        normal_aside: f.active && view.phase() != Phase::PrepareFever,
    }
}

/// The normal tray's offset from its place while it is aside, in Seat
/// units.
pub const TRAY_ASIDE: Vec2 = vec2(-16.0, -16.0);
/// The normal tray's tint while it is aside (`NuisanceTray::draw`).
pub const TRAY_DARKEN: f32 = 180.0 / 255.0;

/// The fever background frame at Tick count `tick` (`imgFeverBack`, a new
/// one every 2 frames, 30 in turn).
pub fn fever_frame(tick: u32) -> usize {
    (tick / 2 % 30) as usize
}

/// The 7 fever gauge lights (`FeverCounter::init`): centres in holder
/// pixels, scale, and their tile in `fgauge.png` (the glow is the row
/// below). `local` is the player's own holder.
pub fn gauge_lights(local: bool) -> [(Vec2, f32, Rect); 7] {
    let (x, dir) = if local { (-8.0, 1.0) } else { (76.0, -1.0) };
    let y = ROW * 12.0;
    let (sx, sy) = (12.0 * dir, 24.0);
    let tile = |col: f32| Rect::new(col, 0.0, col + 40.0, 40.0);
    [
        (vec2(x + sx * 1.2, y - sy * 1.5), 0.8, tile(120.0)),
        (vec2(x + sx * 1.8, y - sy * 2.5), 0.8, tile(120.0)),
        (vec2(x + sx * 3.0, y - sy * 3.3), 0.8, tile(80.0)),
        (vec2(x + sx * 4.5, y - sy * 4.3), 0.9, tile(80.0)),
        (vec2(x + sx * 5.0, y - sy * 5.5), 1.0, tile(80.0)),
        (vec2(x + sx * 4.0, y - sy * 6.8), 1.0, tile(40.0)),
        (vec2(x + sx * 2.0, y - sy * 8.0), 1.0, tile(0.0)),
    ]
}

/// Where the fever time's two digits are centred, holder pixels
/// (`m_positionSeconds`, ±10).
pub fn gauge_seconds_at(local: bool) -> Vec2 {
    let (x, dir) = if local { (-8.0, 1.0) } else { (76.0, -1.0) };
    vec2(x + 12.0 * dir * 2.0, ROW * 12.0 - 24.0 * 5.5)
}

/// The fever time shown: whole seconds, rounded up, 99 at most.
pub fn gauge_seconds(ticks: i32) -> u32 {
    ((ticks.max(0) + 59) / 60).min(99) as u32
}

/// A gauge light's tint (`FeverCounter::draw`): lit lights yellow, the rest
/// white, each flashing in turn every 400 frames; a full gauge glows green.
pub fn gauge_light_tint(light: usize, shown: i32, tick: u32) -> [f32; 3] {
    let flash = if (1000 - light as i64 * 10 + i64::from(tick)) % 400 < 10 {
        50.0
    } else {
        0.0
    };
    let rgb = if shown >= 7 {
        [
            180.0,
            215.0 + 40.0 * (2.0 * light as f32 + tick as f32 / 16.0).sin(),
            0.0,
        ]
    } else if (light as i32) < shown {
        [255.0 - flash, 255.0 - flash, flash]
    } else {
        [255.0 - flash, 255.0 - flash, 255.0 - flash]
    };
    rgb.map(|c| (c / 255.0).clamp(0.0, 1.0))
}

/// One sprite from the puyo sheet: its tile, the point `pos` its `pivot`
/// (pixels into the tile) is drawn at, its scale, and its turn in degrees
/// clockwise about the pivot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePart {
    pub tile: Rect,
    pub pos: Vec2,
    pub pivot: Vec2,
    pub scale: f32,
    pub angle: f32,
    /// The colour, for the placeholder look without a skin.
    pub kind: PuyoKind,
}

impl SpritePart {
    fn new(tile: Rect, pos: Vec2, pivot: Vec2, color: Color) -> Self {
        Self {
            tile,
            pos,
            pivot,
            scale: 1.0,
            angle: 0.0,
            kind: PuyoKind::Color(color),
        }
    }

    fn turned(mut self, angle: f32) -> Self {
        self.angle = angle;
        self
    }

    fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// The tile's centre after the scale and turn about the pivot.
    pub fn centre(&self) -> Vec2 {
        let half = self.tile.size() / 2.0;
        let (s, c) = self.angle.to_radians().sin_cos();
        let d = (half - self.pivot) * self.scale;
        // Clockwise on screen, where y points down.
        self.pos + vec2(d.x * c - d.y * s, d.x * s + d.y * c)
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, x + w, y + h)
}

fn index(color: Color) -> f32 {
    color as u32 as f32
}

/// A lone puyo.
fn single(c: Color) -> Rect {
    rect(0.0, PUYO * index(c), PUYO, PUYO)
}

/// Two puyos of a colour joined upright (a triplet's long part).
fn upright(c: Color) -> Rect {
    rect(PUYO * index(c), PUYO * 5.0 + 1.0, PUYO, PUYO * 2.0 - 1.0)
}

/// Three puyos of a colour in an L (a one-colour triplet).
fn corner(c: Color) -> Rect {
    rect(
        5.0 * PUYO + 2.0 * PUYO * index(c),
        PUYO * 5.0 + 1.0,
        PUYO * 2.0,
        PUYO * 2.0 - 1.0,
    )
}

/// Half a quadruplet: 37 px wide.
fn quad_half(c: Color) -> Rect {
    let w = PUYO + PUYO / 6.4;
    rect(10.0 * PUYO + w * index(c), PUYO * 13.0, w, PUYO * 2.0)
}

/// A big puyo, 2×2 cells.
fn big(c: Color) -> Rect {
    rect(
        2.0 * PUYO + 2.0 * PUYO * index(c),
        PUYO * 7.0,
        PUYO * 2.0,
        PUYO * 2.0,
    )
}

/// The eyes a triplet or quadruplet wears.
pub fn eye(c: Color) -> Rect {
    let i = color_u(c);
    rect(
        PUYO + 2.0 * PUYO * (i / 2) as f32,
        12.0 * PUYO + PUYO * (i % 2) as f32,
        PUYO,
        PUYO,
    )
}

fn color_u(c: Color) -> u32 {
    c as u32
}

fn polar(angle: f32, rx: f32, ry: f32) -> Vec2 {
    let (s, c) = angle.to_radians().sin_cos();
    vec2(rx * s, -ry * c)
}

/// The falling piece's sprites (`MovePuyo::setSprite`, `setSpriteAngle`,
/// `draw`): `axis` is the axis puyo's centre, field pixels, `angle` from
/// [`piece_angle`], and `quad_centre` the quadruplet's pivot read from the
/// sheet. The eyes come last, drawn over the puyos.
pub fn piece_sprites(
    piece: &PieceView,
    axis: Vec2,
    angle: f32,
    quad_centre: f32,
) -> Vec<SpritePart> {
    let (c1, c2) = piece.colors;
    let centre = vec2(PUYO / 2.0, PUYO / 2.0);
    let low = vec2(PUYO / 2.0, PUYO + PUYO / 2.0);
    let eye_at = |pos: Vec2, c: Color| SpritePart::new(eye(c), pos, centre, c);
    let orbit = |a: f32| axis + polar(a, COLUMN, ROW);
    match piece.shape {
        PieceShape::Doublet => vec![
            SpritePart::new(single(c1), axis, centre, c1),
            SpritePart::new(single(c2), orbit(angle), centre, c2),
        ],
        PieceShape::Triplet | PieceShape::TripletR if c1 == c2 => {
            let a1 = angle - 90.0;
            vec![
                SpritePart::new(corner(c1), axis, low, c1).turned(a1),
                eye_at(axis + polar(a1, PUYO, PUYO), c1),
            ]
        }
        PieceShape::Triplet => {
            let a1 = angle - 90.0;
            vec![
                SpritePart::new(upright(c1), axis, low, c1).turned(a1),
                SpritePart::new(single(c2), orbit(angle), centre, c2),
                eye_at(axis + polar(a1, PUYO, PUYO), c1),
            ]
        }
        PieceShape::TripletR => vec![
            SpritePart::new(upright(c1), axis, low, c1).turned(angle),
            SpritePart::new(single(c2), orbit(angle - 90.0), centre, c2),
            eye_at(axis + polar(angle, PUYO, PUYO), c1),
        ],
        PieceShape::Quadruplet => {
            let (a1, a2) = (angle + 90.0, angle + 270.0);
            let at = axis + vec2(COLUMN / 2.0, -PUYO / 2.0 + PUYO * 0.18);
            let pivot = vec2(quad_centre, PUYO);
            vec![
                SpritePart::new(quad_half(c1), at, pivot, c1).turned(a1),
                SpritePart::new(quad_half(c2), at, pivot, c2).turned(a2),
                eye_at(at + polar(a1 - 30.0, PUYO * 0.4, PUYO * 0.4), c1),
                eye_at(at + polar(a2 - 30.0, PUYO * 0.4, PUYO * 0.4), c2),
            ]
        }
        PieceShape::Big => {
            let c = piece.cells[0].2;
            // Centred on its two columns.
            let at = axis + vec2((COLUMN - PUYO) / 2.0, 0.0);
            vec![SpritePart::new(big(c), at, low, c)]
        }
    }
}

/// A pair's sprites in the holder (`NextPuyo::setSprite`): `at` is the
/// pair's point, holder pixels, and `scale` its size (its eyes too). The
/// puyos, then the eyes.
pub fn pair_sprites(
    pair: &Pair,
    at: Vec2,
    scale: f32,
    quad_centre: f32,
) -> (Vec<SpritePart>, Vec<SpritePart>) {
    let (c1, c2) = pair.colors;
    let part = |tile, pivot: (f32, f32), c| {
        SpritePart::new(tile, at, vec2(pivot.0, pivot.1), c).scaled(scale)
    };
    match pair.shape {
        PieceShape::Doublet => (
            vec![
                part(single(c1), (16.0, 0.0), c1),
                part(single(c2), (16.0, 32.0), c2),
            ],
            vec![],
        ),
        PieceShape::Triplet | PieceShape::TripletR if c1 == c2 => (
            vec![part(corner(c1), (32.0, 32.0), c1)],
            vec![part(eye(c1), (32.0, 32.0), c1)],
        ),
        PieceShape::Triplet => (
            vec![
                part(upright(c1), (32.0, 32.0), c1),
                part(single(c2), (0.0, 0.0), c2),
            ],
            vec![part(eye(c1), (32.0, 32.0), c1)],
        ),
        PieceShape::TripletR => (
            vec![
                part(upright(c1), (0.0, 32.0), c1).turned(90.0),
                part(single(c2), (32.0, 32.0), c2),
            ],
            vec![part(eye(c1), (0.0, 0.0), c1)],
        ),
        PieceShape::Quadruplet => (
            vec![
                part(quad_half(c2), (quad_centre, 32.0), c2),
                part(quad_half(c1), (quad_centre, 32.0), c1).turned(180.0),
            ],
            vec![
                part(eye(c1), (10.0, 4.0), c1),
                part(eye(c2), (22.0, 28.0), c2),
            ],
        ),
        PieceShape::Big => (vec![part(big(c1), (32.0, 32.0), c1)], vec![]),
    }
}

/// The holder's sprites (`NextPuyo::draw`), each pair at its place and
/// size; `local` is the player's own holder, whose inner edge is on the
/// left.
pub fn holder_sprites(next: &NextHolder, local: bool, quad_centre: f32) -> Vec<SpritePart> {
    let x = |d: f32| if local { d } else { 65.0 - d };
    let places = [
        (vec2(x(PAIR1_X), next.pair1_y), 1.0),
        (vec2(x(next.pair2_x), next.pair2_y), next.pair2_scale),
        (vec2(x(PAIR3_X), next.pair3_y), SMALL_PAIR),
    ];
    let mut puyos = Vec::new();
    let mut eyes = Vec::new();
    for (pair, (at, scale)) in next.pairs.iter().zip(places) {
        let Some(pair) = pair else { continue };
        let (p, e) = pair_sprites(pair, at, scale, quad_centre);
        puyos.extend(p);
        eyes.extend(e);
    }
    puyos.extend(eyes);
    puyos
}

/// `m_garbageSpeed`: a light's timer step a Tick, and its attacker's while
/// in fever (`Player::startFever`).
pub const LIGHT_SPEED: f32 = 4.8;
pub const FEVER_LIGHT_SPEED: f32 = 8.0;
/// A light flies while its timer is below 100, then its hit star shows.
pub const LIGHT_LANDS: f32 = 100.0;
/// A light is gone once its timer passes 300 (`Player::playLightEffect`).
pub const LIGHT_GONE: f32 = 300.0;
/// Pieces of a light's tail (`LightEffect::draw`), each a third of a timer
/// step behind the one before.
pub const LIGHT_TAIL: usize = 60;
/// The tail pieces' scale (`m_tail.setScale(0.75)`).
pub const LIGHT_TAIL_SCALE: f32 = 0.75;

/// A light that flies from a chain to a garbage tray (`LightEffect`,
/// `OtherObjects.cpp:243-305`): to every other Seat's tray when the link
/// attacks (`Player::startGarbage`, `Player.cpp:1458-1468`), or to the
/// Seat's own when it offsets (`Player.cpp:1500-1511`); and from the Seat's
/// tray to every other Seat's when its offset turns into a counter-attack
/// (`Player::endGarbage`, `Player.cpp:1700-1707`). A rotating star flashes
/// at the tray once it lands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// The Seat whose link sent it.
    pub from: usize,
    /// The Seat whose tray it flies to: `from` itself for a defence.
    pub to: usize,
    /// Where it starts: the highest puyo the link popped
    /// (`m_rememberX`, `m_rememberMaxY`).
    pub cell: (i32, i32),
    /// A counter-attack's light, which starts at the sender's tray instead.
    pub counter: bool,
    /// `m_timer`: 0 the Tick it is made.
    pub timer: f32,
    /// The step while it flies: the attacker's `m_garbageSpeed`.
    speed: f32,
    /// The hit star's transparency, as last set (`setTransparency` only runs
    /// while the timer is between 150 and 200).
    hit_alpha: f32,
}

/// A light's path, in arena units: a quadratic Bézier from `start` through
/// `middle`'s pull to `end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightPath {
    pub start: Vec2,
    pub middle: Vec2,
    pub end: Vec2,
}

impl LightPath {
    /// The point at `u` (0 start, 1 end); Legacy draws outside 0-1 too.
    pub fn at(&self, u: f32) -> Vec2 {
        let a = self.start + (self.middle - self.start) * u;
        let b = self.middle + (self.end - self.middle) * u;
        a + (b - a) * u
    }
}

/// Where a light flies (`Player::startGarbage`), in arena units: from the
/// remembered cell's bottom-left corner on the sending field
/// (`getGlobalCoordinates`; Legacy's cells there are 32 px apart, ours where
/// the puyos are drawn)
/// to 32 px above the middle of the receiving field's top
/// (`getTopCoordinates(-1)`). The pull is 96 px up and 96 px to the side
/// away from the sender's holder (`- dir * kPuyoX * 3`, `dir` +1 for the
/// local player), unscaled. `field` and `scale` are each Seat's field
/// corner and scale.
pub fn light_path(
    (from_field, from_scale, local): (Vec2, f32, bool),
    cell: (i32, i32),
    (to_field, to_scale): (Vec2, f32),
) -> LightPath {
    let start = from_field + vec2(cell_left(cell.0), ROW * (12 - cell.1) as f32) * from_scale;
    let dir = if local { 1.0 } else { -1.0 };
    LightPath {
        start,
        middle: start - vec2(dir * PUYO * 3.0, PUYO * 3.0),
        end: to_field + vec2(FIELD_MIDDLE, -PUYO) * to_scale,
    }
}

/// Where a counter-attack's light flies (`Player::endGarbage`): from 32 px
/// above the middle of the sender's field top to the receiver's, both
/// `getTopCoordinates(-1)`, pulled as [`light_path`] does.
pub fn counter_light_path(
    (from_field, from_scale, local): (Vec2, f32, bool),
    (to_field, to_scale): (Vec2, f32),
) -> LightPath {
    let start = from_field + vec2(FIELD_MIDDLE, -PUYO) * from_scale;
    let dir = if local { 1.0 } else { -1.0 };
    LightPath {
        start,
        middle: start - vec2(dir * PUYO * 3.0, PUYO * 3.0),
        end: to_field + vec2(FIELD_MIDDLE, -PUYO) * to_scale,
    }
}

/// The hit star at a light's end: drawn twice, turned `angle` degrees one
/// way and the other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitStar {
    pub scale: f32,
    pub alpha: f32,
    pub angle: f32,
}

impl Light {
    fn new(from: usize, to: usize, cell: (i32, i32), fever: bool) -> Self {
        Self {
            from,
            to,
            cell,
            counter: false,
            timer: 0.0,
            speed: if fever {
                FEVER_LIGHT_SPEED
            } else {
                LIGHT_SPEED
            },
            hit_alpha: 1.0,
        }
    }

    /// Its path between the sending and receiving Seats' field corners and
    /// scales (`from` also says whether the sender is the local player).
    pub fn path(&self, from: (Vec2, f32, bool), to: (Vec2, f32)) -> LightPath {
        if self.counter {
            counter_light_path(from, to)
        } else {
            light_path(from, self.cell, to)
        }
    }

    /// `LightEffect::setTimer`, once a Tick, and the hit star's transparency
    /// as `draw` sets it.
    fn step(&mut self) {
        self.timer += if self.timer < LIGHT_LANDS {
            self.speed
        } else {
            LIGHT_SPEED
        };
        if self.timer > 150.0 && self.timer < 200.0 {
            self.hit_alpha = (200.0 - self.timer) / 50.0;
        }
    }

    /// The flying light (`m_sprite`), while it flies.
    pub fn head(&self, path: &LightPath) -> Option<Vec2> {
        (self.timer < LIGHT_LANDS).then(|| path.at(self.timer / 100.0))
    }

    /// The tail pieces drawn, oldest first: where, and their opacity
    /// (`(60 - i) / 60` for the piece `i` thirds of a step behind).
    pub fn tail(&self, path: &LightPath) -> Vec<(Vec2, f32)> {
        (0..LIGHT_TAIL)
            .rev()
            .filter_map(|i| {
                let t = self.timer - i as f32 / 3.0;
                (t < LIGHT_LANDS).then(|| {
                    (
                        path.at(t / 100.0),
                        (LIGHT_TAIL - i) as f32 / LIGHT_TAIL as f32,
                    )
                })
            })
            .collect()
    }

    /// The hit star at the path's end: from timer 100, growing from 1 by
    /// 1/200 a timer step and turning half a degree; fading from 150 to 200,
    /// hidden past 220.
    pub fn hit(&self) -> Option<HitStar> {
        let t = self.timer;
        (t > LIGHT_LANDS && t <= 220.0).then(|| HitStar {
            scale: 1.0 + (t - 100.0) / 200.0,
            alpha: self.hit_alpha,
            angle: (t - 100.0) / 2.0,
        })
    }
}

/// Every light in the Match, stepped once per Tick, made where the core
/// says a link attacks ([`Event::AttackSent`]), offsets
/// ([`Event::Defended`]) or counter-attacks ([`Event::CounterAttack`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lights {
    lights: Vec<Light>,
    /// Each Seat's last link's highest popped puyo.
    remember: Vec<(i32, i32)>,
}

/// `Field::searchChain`: the first popped puyo higher than every one popped
/// before it, from (0, 0); groups pop in order, each from its last cell.
pub(crate) fn highest_popped(groups: &[PoppedGroup]) -> (i32, i32) {
    let mut at = (0, 0);
    for g in groups {
        for &(x, y) in g.cells.iter().rev() {
            if y > at.1 {
                at = (x, y);
            }
        }
    }
    at
}

impl Lights {
    /// The lights on screen.
    pub fn all(&self) -> &[Light] {
        &self.lights
    }

    /// One Tick: `after` is the Match after it, and `events` what it made. `Player::playLightEffect` steps the lights
    /// before the Phase handlers make new ones, so a new light shows timer 0.
    pub fn step(&mut self, after: &MatchView, events: &[Event]) {
        for light in &mut self.lights {
            light.step();
        }
        self.lights.retain(|l| l.timer <= LIGHT_GONE);
        let seats = after.seat_count();
        self.remember.resize(seats, (0, 0));
        for event in events {
            let (i, counter) = match event {
                Event::Popped { seat, groups, .. } => {
                    if let Some(at) = self.remember.get_mut(*seat) {
                        *at = highest_popped(groups);
                    }
                    continue;
                }
                Event::AttackSent { seat, .. } => (*seat, false),
                Event::CounterAttack { seat, .. } => (*seat, true),
                Event::Defended { seat, .. } => {
                    let (cell, fever) = (self.remember[*seat], after.seat(*seat).fever().active);
                    self.lights.push(Light::new(*seat, *seat, cell, fever));
                    continue;
                }
                _ => continue,
            };
            let (cell, fever) = (self.remember[i], after.seat(i).fever().active);
            for j in (0..seats).filter(|&j| j != i) {
                self.lights.push(Light {
                    counter,
                    ..Light::new(i, j, cell, fever)
                });
            }
        }
    }
}

/// A garbage tray's bounce (`NuisanceTray`, `OtherObjects.cpp:370-500`):
/// each change of the tray starts it over (`update` sets `m_timer` to 0),
/// and `play` steps it once a Tick (`Player.cpp:645-647`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayBounce {
    /// `m_timer`: 1.5 a Tick since the last `play` after the change.
    timer: f32,
    /// `m_animationTimer`: each sprite's own timer, 3 behind the one before.
    sprites: [f32; TRAY_SIZE],
}

/// Sprites in a tray (`NuisanceTray::m_sprite`).
pub const TRAY_SIZE: usize = 6;

impl Default for TrayBounce {
    /// As `Player::reset` leaves a tray (`update(0)`), before the first
    /// `play`.
    fn default() -> Self {
        Self {
            timer: 0.0,
            sprites: [0.0; TRAY_SIZE],
        }
    }
}

impl TrayBounce {
    /// `NuisanceTray::update`: the bounce starts over.
    pub fn update(&mut self) {
        self.timer = 0.0;
    }

    /// `NuisanceTray::play`.
    pub fn play(&mut self) {
        for (i, t) in self.sprites.iter_mut().enumerate() {
            *t = if self.timer == 0.0 {
                0.0
            } else {
                (self.timer - i as f32 * 3.0).max(0.0)
            };
        }
        self.timer += 1.5;
    }

    /// Sprite `i`'s scale, or `None` while it is not drawn
    /// (`NuisanceTray::draw` draws it once its timer passes 6, and nothing
    /// in the Tick of a change). The scale is a spring that overshoots and
    /// settles, from timer 0 to 160, about the sprite's centre.
    pub fn sprite(&self, i: usize) -> Option<f32> {
        let t = *self.sprites.get(i)?;
        if !(t > 6.0 && self.timer > 1.0) {
            return None;
        }
        Some(if t > 0.0 && t < 160.0 {
            (-(-t / 30.0).exp() * ((t * 7.0 - 45.0).to_radians()).cos() + 1.0) + (-t * 0.5).exp()
        } else {
            1.0
        })
    }
}

/// A Seat's two tray bounces.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SeatTrays {
    pub normal: TrayBounce,
    pub fever: TrayBounce,
}

/// Every Seat's tray bounces, stepped once per Tick.
///
/// Legacy steps a Seat's trays (`Player::play`, `Player.cpp:645-647`)
/// before its Phase handlers, and the Seats in order, so a tray changed by
/// its own Seat (an offset, a drop, the fever's end) starts over after its
/// `play`, and is not drawn that Tick; a tray changed by an earlier Seat's
/// attack landing (`Player.cpp:1614-1615`) is played once more in the same
/// Tick; one changed by a later Seat's, not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrayBounces {
    seats: Vec<SeatTrays>,
    /// Seats whose link's light is flying with an attack or a defence.
    attacking: Vec<bool>,
    defending: Vec<bool>,
    /// Counter-attacks in flight: the Seat and the Tick they land on.
    counters: Vec<(usize, u32)>,
}

/// When in its Seat's Tick a tray changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Change {
    BeforePlay,
    AfterPlay,
}

/// Whether the Seat's garbage goes to its fever tray (`m_activeGarbage`):
/// from the middle of the turn into fever to the middle of the turn back.
fn fever_tray_active(view: &SeatView) -> bool {
    let f = view.fever();
    f.active && !(view.phase() == Phase::PrepareFever && f.transition < 101)
}

fn tray_sum(g: puyovs_core::game::GarbageQueue) -> i32 {
    g.incoming + g.ready
}

impl TrayBounces {
    pub fn new(seats: usize) -> Self {
        Self {
            seats: vec![SeatTrays::default(); seats],
            attacking: vec![false; seats],
            defending: vec![false; seats],
            counters: Vec::new(),
        }
    }

    pub fn seat(&self, seat: usize) -> SeatTrays {
        self.seats.get(seat).copied().unwrap_or_default()
    }

    /// One Tick: the Match either side of it, what it made, and the Tick
    /// count after it.
    pub fn step(&mut self, before: &MatchView, after: &MatchView, events: &[Event], tick: u32) {
        let n = after.seat_count();
        self.seats.resize(n, SeatTrays::default());
        self.attacking.resize(n, false);
        self.defending.resize(n, false);
        let garbage_ended = |a: usize| {
            before.seat(a).phase() == Phase::Garbage && after.seat(a).phase() != Phase::Garbage
        };
        // Seats whose attack lands this Tick (`endGarbage`).
        let landing: Vec<usize> = (0..n)
            .filter(|&a| {
                (self.attacking[a] && garbage_ended(a))
                    || self.counters.iter().any(|&(s, t)| s == a && t == tick)
            })
            .collect();
        self.counters.retain(|&(_, t)| t > tick);
        let mut changes: Vec<[Option<Change>; 2]> = vec![[None; 2]; n];
        for j in 0..n {
            let (b, a) = (before.seat(j), after.seat(j));
            let sums = |v: &SeatView| [tray_sum(v.garbage()), tray_sum(v.fever_garbage())];
            let (was, now) = (sums(&b), sums(&a));
            let attacked_self = events
                .iter()
                .any(|e| matches!(e, Event::AttackSent { seat, .. } if *seat == j));
            for k in 0..2 {
                if now[k] == was[k] {
                    continue;
                }
                // Garbage only grows on a tray when an attack lands on it,
                // unless the Seat's own attack cleared what it had offset
                // beyond its garbage (`Player.cpp:1450-1456`).
                changes[j][k] = Some(if now[k] > was[k] && !attacked_self {
                    let by: Vec<_> = landing.iter().filter(|&&s| s != j).collect();
                    if !by.is_empty() && by.iter().all(|&&s| s < j) {
                        Change::BeforePlay
                    } else {
                        Change::AfterPlay
                    }
                } else {
                    Change::AfterPlay
                });
            }
            // The offset lands (`Player.cpp:1633-1649`), or the attack does
            // with garbage due on its own Seat after all, which it offsets
            // first (`:1571-1605`): `updateTray()`, whether or not it changed
            // anything: the tray in play, and in fever the normal one too
            // once the fever tray is empty.
            let due_after_all =
                was[0] + was[1] > 0 && (b.garbage().ready > 0 || b.fever_garbage().ready > 0);
            if (self.defending[j] && garbage_ended(j)) || (landing.contains(&j) && due_after_all) {
                if fever_tray_active(&a) {
                    changes[j][1] = Some(Change::AfterPlay);
                    if now[1] <= 0 {
                        changes[j][0] = Some(Change::AfterPlay);
                    }
                } else {
                    changes[j][0] = Some(Change::AfterPlay);
                }
            }
            // The field turns back (`Player.cpp:2189-2190`).
            if events
                .iter()
                .any(|e| matches!(e, Event::FeverEnded { seat } if *seat == j))
            {
                changes[j] = [Some(Change::AfterPlay); 2];
            }
        }
        for (j, trays) in self.seats.iter_mut().enumerate() {
            let [normal, fever] = changes[j];
            for (tray, change) in [(&mut trays.normal, normal), (&mut trays.fever, fever)] {
                if change == Some(Change::BeforePlay) {
                    tray.update();
                }
                tray.play();
                if change == Some(Change::AfterPlay) {
                    tray.update();
                }
            }
        }
        for a in 0..n {
            if garbage_ended(a) {
                self.attacking[a] = false;
                self.defending[a] = false;
            }
        }
        for e in events {
            match *e {
                Event::AttackSent { seat, .. } => self.attacking[seat] = true,
                Event::Defended { seat, .. } => self.defending[seat] = true,
                Event::CounterAttack { seat, .. } => {
                    let flight = if after.seat(seat).fever().active {
                        10
                    } else {
                        20
                    };
                    self.counters.push((seat, tick + flight));
                }
                _ => {}
            }
        }
    }
}
