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
//! them at display rate between the last two Ticks. Positions are in
//! Legacy's units: field pixels from the field's top-left corner, or
//! holder pixels from the next-piece holder's.
//!
//! [`ArenaMatch::tick`]: crate::play::ArenaMatch::tick

use bevy::math::{Rect, Vec2, vec2};
use puyovs_core::game::{
    Color, Event, Phase, PieceShape, PieceView, PuyoKind, RuleSetKind, SeatView,
};

/// A puyo sprite's size on the sheet (`kPuyoX`, `kPuyoY`).
const PUYO: f32 = 32.0;
/// A field cell (`gridWidth`, `gridHeight`).
const COLUMN: f32 = 32.0;
const ROW: f32 = 28.0;
/// Ticks the holder takes to bring the next pair in (`m_goNext`).
pub const NEXT_SLIDE_TICKS: i32 = 16;
/// The next-next pair's scale (`33/48`).
pub const SMALL_PAIR: f32 = 33.0 / 48.0;
/// Ticks the score shows point × bonus after a link (`ScoreCounter`).
pub const FLASH_TICKS: u32 = 30;
/// Ticks of losing before the lose art shows (`Player::drawLose`).
pub const LOSE_ART_AFTER: i32 = 60;
/// Digits the score shows.
pub const SCORE_DIGITS: usize = 10;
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
    /// (`m_posReal[0].x`): it follows the piece's column 16 px a Tick.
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
    rng: u32,
}

/// The centre of column `x`, field pixels.
fn column_centre(x: i32) -> f32 {
    COLUMN * x as f32 + COLUMN / 2.0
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
            rng: 0x9e37_79b9 ^ (seat as u32).wrapping_mul(0x85eb_ca6b),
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
        if let Some(piece) = after.piece() {
            if dealt {
                // `Player::prepare`: the holder takes the queue as it was
                // with the dealt piece still at its head; `setSpriteX`.
                let mut colors = vec![piece.colors];
                colors.extend(after.next_pairs());
                self.next = NextHolder::dealt(pairs(after, &colors, after.turns()));
                self.piece_x = column_centre(2);
            } else if let Some(old) = before.piece() {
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
                self.rng ^= self.rng << 13;
                self.rng ^= self.rng >> 17;
                self.rng ^= self.rng << 5;
                self.fever_color = (self.rng % 5) as usize;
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

    /// The score's ten glyphs at Tick count `now` (`ScoreCounter::draw`):
    /// for [`FLASH_TICKS`] Ticks after a link, its bonus, `×` and point
    /// right-aligned with the rest blank; otherwise the score.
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
                let score = score.max(0) as u64;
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

/// `from` to `to` by `alpha`, the short way round.
pub fn lerp_angle(from: f32, to: f32, alpha: f32) -> f32 {
    let delta = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    from + delta * alpha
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
            let at = axis + vec2(PUYO / 2.0, -PUYO / 2.0 + PUYO * 0.18);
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
            vec![SpritePart::new(big(c), axis, low, c)]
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

/// Moves `from` towards `to` by `alpha`.
pub fn lerp(from: f32, to: f32, alpha: f32) -> f32 {
    from + (to - from) * alpha
}
