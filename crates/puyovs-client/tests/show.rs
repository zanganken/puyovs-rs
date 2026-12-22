//! The arena's animations, Tick by Tick, as Legacy Build 31 times them:
//! the next pair's slide, the piece's turn, sideways slide, sprites and
//! eyes, the score's point × bonus flash, the field falling away on a loss,
//! and the fever's turn of the field and its gauge.

use bevy::math::{Rect, vec2};
use puyovs_client::play::ArenaMatch;
use puyovs_client::show::{
    self, NEXT_SLIDE_TICKS, Pair, SMALL_PAIR, TIMES_GLYPH, fever_turn_scale, gauge_lights,
    lose_art_scale, lose_drop, piece_angle, piece_sprites,
};
use puyovs_core::game::{
    Buttons, Color, Match, MatchSetup, Phase, PieceShape, PieceView, RoomOptions, RuleSetKind,
    SeatSetup, TickInput,
};

fn solo(rule_set: RuleSetKind, character: u8, seed: u32) -> ArenaMatch {
    ArenaMatch::new(Match::new(MatchSetup {
        rule_set,
        options: RoomOptions::default(),
        seed,
        seats: vec![SeatSetup {
            character,
            ..SeatSetup::local()
        }],
    }))
}

fn phase(a: &ArenaMatch) -> Phase {
    a.current().view().seat(0).phase()
}

fn idle(a: &mut ArenaMatch) {
    a.tick(TickInput::new());
}

fn hold(a: &mut ArenaMatch, b: Buttons) {
    a.tick(TickInput::new().hold(0, b));
}

/// Ticks until the Seat steers a new piece.
fn to_move(a: &mut ArenaMatch) {
    while phase(a) == Phase::Move {
        hold(a, Buttons::DOWN);
    }
    while phase(a) != Phase::Move {
        idle(a);
    }
}

fn piece(a: &ArenaMatch) -> PieceView {
    a.current().view().seat(0).piece().expect("steering")
}

#[test]
fn the_next_pair_slides_into_place_over_16_ticks() {
    let mut a = solo(RuleSetKind::Tsu, 0, 6);
    to_move(&mut a);
    // The Tick the piece is dealt: it is pair 1, at the holder's top, with
    // the next pair small below it and the one after out of sight.
    let next = &a.show(0).next;
    assert_eq!(next.go_next, 0);
    assert_eq!(next.pairs[0].unwrap().colors, piece(&a).colors);
    assert_eq!(
        (next.pair1_y, next.pair2_x, next.pair2_y, next.pair3_y),
        (40.0, 47.0, 96.0, 160.0)
    );
    assert_eq!(next.pair2_scale, SMALL_PAIR);
    for _ in 0..NEXT_SLIDE_TICKS {
        idle(&mut a);
    }
    // Pair 1 has risen out, pair 2 is full size where pair 1 was, pair 3
    // where pair 2 was.
    let next = &a.show(0).next;
    assert_eq!(next.go_next, 16);
    assert_eq!(
        (next.pair1_y, next.pair2_y, next.pair3_y),
        (-56.0, 40.0, 96.0)
    );
    assert!((next.pair2_x - 25.0).abs() < 1e-4);
    assert_eq!(next.pair2_scale, 1.0);
    idle(&mut a);
    assert_eq!(a.show(0).next.pair2_y, 40.0, "and stays");
}

/// Ticks from the current piece's lock to the next piece's deal, and to
/// the holder's first slide step, holding Down to the floor or not.
fn lock_to_deal_and_slide(a: &mut ArenaMatch, soft_drop: bool) -> (u32, u32) {
    let down = if soft_drop {
        Buttons::DOWN
    } else {
        Buttons::NONE
    };
    while phase(a) == Phase::Move {
        hold(a, down);
    }
    let lock = a.current().view().tick();
    while phase(a) != Phase::Move {
        idle(a);
    }
    let deal = a.current().view().tick();
    assert_eq!(a.show(0).next.go_next, 0);
    while a.show(0).next.go_next == 0 {
        idle(a);
    }
    (deal - lock, a.current().view().tick() - lock)
}

/// Legacy's offline Tsu, from a pair that lands whole: the next piece is
/// dealt 26 Ticks after the lock (`Player::prepare`, `Player.cpp:1164`),
/// which resets the holder (`NextPuyo::update`, `Player.cpp:1744`), and
/// the holder takes its first step on the Tick after
/// (`Player.cpp:641-642`), 27 Ticks after the lock.
#[test]
fn offline_tsu_slides_the_next_pair_in_27_ticks_after_a_lock() {
    use puyovs_client::play::OfflineRules;
    for soft_drop in [true, false] {
        let mut a = solo(OfflineRules::Tsu.kind(), 0, 6);
        to_move(&mut a);
        assert_eq!(lock_to_deal_and_slide(&mut a, soft_drop), (26, 27));
    }
}

/// Plays `turns` pieces, spreading them over the columns so the field
/// does not fill, and returns, per piece dealt, what the holder shows once
/// it has settled (20 Ticks into the piece's Move) and the piece itself.
fn holder_per_turn(
    rules: RuleSetKind,
    turns: usize,
) -> (Vec<puyovs_client::show::NextHolder>, Vec<Pair>) {
    let mut a = solo(rules, 0, 6);
    let (mut holders, mut dealt) = (vec![], vec![]);
    for turn in 0..turns {
        while phase(&a) != Phase::Move {
            idle(&mut a);
            if a.current().view().seat(0).lost() {
                return (holders, dealt);
            }
        }
        let p = piece(&a);
        dealt.push(Pair {
            colors: p.colors,
            shape: p.shape,
        });
        // Walk the piece to a column of its own, then settle the holder.
        let side = if turn % 2 == 0 {
            Buttons::LEFT
        } else {
            Buttons::RIGHT
        };
        for _ in 0..(turn % 3) {
            hold(&mut a, side);
            idle(&mut a);
        }
        for _ in 0..20 {
            idle(&mut a);
        }
        holders.push(a.show(0).next.clone());
        while phase(&a) == Phase::Move {
            hold(&mut a, Buttons::DOWN);
        }
    }
    (holders, dealt)
}

#[test]
fn the_endless_fever_holder_starts_sliding_when_the_first_piece_is_steered() {
    // `m_nextPuyoActive` starts off there and the first Move phase turns it
    // on: the first deal holds still, then the holder slides as in Tsu.
    let mut a = solo(RuleSetKind::EndlessFever, 0, 6);
    to_move(&mut a);
    assert_eq!(a.show(0).next.go_next, 0);
    idle(&mut a);
    assert_eq!(a.show(0).next.go_next, 0, "the Tick that turns it on");
    idle(&mut a);
    assert_eq!(a.show(0).next.go_next, 1);
}

#[test]
fn the_holder_shows_the_pairs_that_drop_next_in_every_rule_set() {
    for rules in [
        RuleSetKind::Tsu,
        RuleSetKind::OfflineFever,
        RuleSetKind::EndlessFever,
        RuleSetKind::NonStopFever,
    ] {
        let (holders, dealt) = holder_per_turn(rules, 40);
        assert!(dealt.len() >= 12, "{rules:?} played {} turns", dealt.len());
        for i in 0..dealt.len() - 2 {
            let h = &holders[i];
            assert_eq!(h.go_next, NEXT_SLIDE_TICKS, "{rules:?} turn {i}: slid");
            assert_eq!(h.pair2_y, 40.0, "{rules:?} turn {i}: next pair in front");
            assert_eq!(h.pairs[1], Some(dealt[i + 1]), "{rules:?} turn {i}");
            assert_eq!(h.pairs[2], Some(dealt[i + 2]), "{rules:?} turn {i}");
        }
    }
}

#[test]
fn the_holder_deals_each_pair_in_its_characters_shape() {
    // Character Slot 0 deals D T D R: when the first piece is dealt the
    // holder shows it, then a triplet, then a doublet.
    let mut a = solo(RuleSetKind::Endless, 0, 6);
    to_move(&mut a);
    let shapes: Vec<PieceShape> = a
        .show(0)
        .next
        .pairs
        .iter()
        .map(|p| p.unwrap().shape)
        .collect();
    assert_eq!(
        shapes,
        [
            PieceShape::Doublet,
            PieceShape::Triplet,
            PieceShape::Doublet
        ]
    );
}

#[test]
fn a_turn_eases_over_8_ticks() {
    let mut a = solo(RuleSetKind::Tsu, 0, 6);
    to_move(&mut a);
    assert_eq!(piece_angle(&piece(&a)), 0.0);
    // A turns clockwise: rotation 1 at once, eased back by 7/8 of a turn
    // after the Tick's own step, then 1/8 less each Tick.
    hold(&mut a, Buttons::A);
    assert_eq!(piece_angle(&piece(&a)), 90.0 - 7.0 / 8.0 * 90.0);
    for _ in 0..6 {
        idle(&mut a);
    }
    assert_eq!(piece_angle(&piece(&a)), 90.0 - 90.0 / 8.0);
    idle(&mut a);
    assert_eq!(piece_angle(&piece(&a)), 90.0);
    // B turns back: rotation 0, eased by 7/8 of a turn.
    hold(&mut a, Buttons::B);
    assert_eq!(piece_angle(&piece(&a)), 7.0 / 8.0 * 90.0);
}

#[test]
fn the_piece_slides_half_a_column_a_tick() {
    let mut a = solo(RuleSetKind::Tsu, 0, 6);
    to_move(&mut a);
    assert_eq!(a.show(0).piece_x, 81.0, "column 2's centre");
    hold(&mut a, Buttons::RIGHT);
    assert_eq!(piece(&a).cells[0].0, 3);
    assert_eq!(a.show(0).piece_x, 81.0, "drawn where it was this Tick");
    idle(&mut a);
    assert_eq!(a.show(0).piece_x, 96.0);
    idle(&mut a);
    assert_eq!(a.show(0).piece_x, 111.0);
}

#[test]
fn the_score_flashes_point_times_bonus_for_31_ticks_after_each_link() {
    let mut a = solo(RuleSetKind::Tsu, 0, 6);
    // Seed 6's 2-chain (see the core's TWO_CHAIN).
    for (column, rotation) in [(1, 3), (0, 1), (0, 1), (5, 0), (5, 0), (3, 0), (0, 0)] {
        to_move(&mut a);
        let turns: &[Buttons] = match rotation {
            0 => &[],
            1 => &[Buttons::A],
            _ => &[Buttons::B],
        };
        for &b in turns {
            hold(&mut a, b);
            idle(&mut a);
        }
        while piece(&a).cells[0].0 != column {
            let dir = if piece(&a).cells[0].0 < column {
                Buttons::RIGHT
            } else {
                Buttons::LEFT
            };
            hold(&mut a, dir);
            idle(&mut a);
        }
    }
    while a.show(0).flash.is_none() {
        hold(&mut a, Buttons::DOWN);
    }
    let flash = a.show(0).flash.unwrap();
    assert_eq!((flash.point, flash.bonus), (40, 1));
    let x = Some(TIMES_GLYPH);
    let shown = |a: &ArenaMatch| {
        let v = a.current().view();
        a.show(0).score_glyphs(v.seat(0).score(), v.tick())
    };
    assert_eq!(
        shown(&a),
        [None, None, None, None, Some(4), Some(0), x, Some(1)]
    );
    for _ in 0..30 {
        idle(&mut a);
        if a.show(0).flash.unwrap().bonus != 1 {
            break;
        }
    }
    // The next link (4 greens, Tsu's 2-chain bonus 8) flashes in turn;
    // 31 Ticks after the last, the score is back.
    while a.show(0).flash.unwrap().bonus == 1 {
        idle(&mut a);
    }
    assert_eq!(shown(&a)[4..], [Some(4), Some(0), x, Some(8)]);
    for _ in 0..30 {
        idle(&mut a);
    }
    assert_eq!(shown(&a)[4..], [Some(4), Some(0), x, Some(8)]);
    idle(&mut a);
    let score = a.current().view().seat(0).score();
    // 360 for the chain, the rest soft-drop points.
    assert_eq!(score, 443);
    assert_eq!(
        shown(&a),
        [0, 0, 0, 0, 0, 4, 4, 3].map(Some),
        "the score again"
    );
    // Past 8 digits the display stays full.
    let at = |score| a.show(0).score_glyphs(score, a.current().view().tick());
    assert_eq!(at(12_345_678), [1, 2, 3, 4, 5, 6, 7, 8].map(Some));
    assert_eq!(at(99_999_999), [Some(9); 8]);
    assert_eq!(at(100_000_000), [Some(9); 8]);
    assert_eq!(at(i32::MAX), [Some(9); 8]);
}

#[test]
fn a_lost_field_falls_away_by_column() {
    // `Field::loseDrop`: each column starts at its own speed
    // (sqrt(column + 2) * 12 % 10 / 2) and gains 0.2 px a Tick.
    let starts = [3.0, 0.0, 2.0, 3.0, 4.5, 0.5];
    for (column, start) in starts.into_iter().enumerate() {
        let column = column as i32;
        assert!(
            (lose_drop(column, 1.0) - (start + 0.2)).abs() < 1e-4,
            "{column}"
        );
        assert!(
            (lose_drop(column, 2.0) - (2.0 * start + 0.6)).abs() < 1e-4,
            "{column}"
        );
    }
    assert_eq!(lose_drop(3, 0.0), 0.0);
    // The lose art waits 60 Ticks, then sways in size.
    assert_eq!(lose_art_scale(60.0), None);
    assert!((lose_art_scale(61.0).unwrap() - (1.0 + 0.1 * (1.0f32 / 20.0).sin())).abs() < 1e-6);
}

#[test]
fn the_lose_timer_counts_from_the_top_out() {
    let mut a = solo(RuleSetKind::Tsu, 0, 6);
    while !a.current().view().seat(0).lost() {
        hold(&mut a, Buttons::DOWN);
    }
    // LOSEDROP runs in the Tick of the loss.
    assert_eq!(a.current().view().seat(0).lose_timer(), 1);
    for _ in 0..10 {
        idle(&mut a);
    }
    assert_eq!(a.current().view().seat(0).lose_timer(), 11);
}

#[test]
fn the_field_turns_into_fever_and_back() {
    use Phase::*;
    // `Player::startFever`: the normal field narrows to nothing from 50 to
    // 100, then the fever field widens back by 150.
    assert_eq!(fever_turn_scale(PrepareFever, 50.0), 1.0);
    assert_eq!(fever_turn_scale(PrepareFever, 75.0), 0.5);
    assert_eq!(fever_turn_scale(PrepareFever, 100.0), 0.0);
    assert_eq!(fever_turn_scale(PrepareFever, 125.0), 0.5);
    assert_eq!(fever_turn_scale(PrepareFever, 150.0), 1.0);
    // `Player::endFever`: from 0 to 50 and 50 to 100.
    assert_eq!(fever_turn_scale(EndFever, 25.0), 0.5);
    assert_eq!(fever_turn_scale(EndFever, 50.0), 0.0);
    assert_eq!(fever_turn_scale(EndFever, 75.0), 0.5);
    assert_eq!(fever_turn_scale(Move, 75.0), 1.0);

    // Endless Fever starts its fever after the get-ready; the field shows
    // the fever background once it has turned over (101).
    let mut a = solo(RuleSetKind::EndlessFever, 0, 6);
    while phase(&a) != PrepareFever {
        idle(&mut a);
    }
    let mut turned = None;
    while phase(&a) == PrepareFever {
        let v = a.current().view();
        let s = v.seat(0);
        if turned.is_none() && show::shows_fever_field(&s) {
            turned = Some(s.fever().transition);
        }
        idle(&mut a);
    }
    assert_eq!(turned, Some(101));
}

#[test]
fn the_fever_gauge_lights_follow_legacy() {
    // `FeverCounter::init` for the player's holder: x -8, y 336.
    let lights = gauge_lights(true);
    assert!((lights[0].0 - vec2(-8.0 + 14.4, 336.0 - 36.0)).length() < 1e-4);
    assert_eq!(lights[6].0, vec2(16.0, 144.0));
    assert_eq!(lights[0].1, 0.8);
    assert_eq!(lights[3].1, 0.9);
    assert_eq!(lights[6].2, Rect::new(0.0, 0.0, 40.0, 40.0));
    // The other players' holders mirror it about x 76.
    assert_eq!(gauge_lights(false)[6].0, vec2(52.0, 144.0));
    assert_eq!(show::gauge_seconds_at(true), vec2(16.0, 204.0));
    assert_eq!(show::gauge_seconds(15 * 60), 15);
    assert_eq!(show::gauge_seconds(15 * 60 - 1), 15);
    assert_eq!(show::gauge_seconds(1), 1);
}

#[test]
fn triplets_and_quadruplets_wear_eyes_and_big_pieces_one_big_sprite() {
    let view = |shape, colors: (Color, Color)| PieceView {
        shape,
        rotation: 1,
        cells: [(2, 11, colors.0), (3, 11, colors.1)],
        more: [None, None],
        fall_counter: 100,
        colors,
        rotate_counter: 0,
        flip_counter: 0,
        flip: false,
    };
    let axis = vec2(80.0, 12.0);
    // A triplet at its spawn turn (90°): the upright red pair standing on
    // the axis, the green to its right, the eyes on the upper red.
    let t = piece_sprites(
        &view(PieceShape::Triplet, (Color::Red, Color::Green)),
        axis,
        90.0,
        32.0,
    );
    assert_eq!(t.len(), 3);
    assert_eq!(t[0].tile, Rect::new(0.0, 161.0, 32.0, 224.0));
    assert_eq!(t[0].angle, 0.0);
    assert!((t[1].pos - vec2(110.0, 12.0)).length() < 1e-3);
    assert_eq!(t[2].tile, Rect::new(32.0, 384.0, 64.0, 416.0), "red's eyes");
    assert!((t[2].pos - vec2(80.0, -20.0)).length() < 1e-3);
    // A one-colour triplet is one L sprite.
    let l = piece_sprites(
        &view(PieceShape::Triplet, (Color::Blue, Color::Blue)),
        axis,
        90.0,
        32.0,
    );
    assert_eq!(l[0].tile, Rect::new(160.0 + 128.0, 161.0, 352.0, 224.0));
    // A quadruplet: two 37-px halves and two pairs of eyes.
    let q = piece_sprites(
        &view(PieceShape::Quadruplet, (Color::Yellow, Color::Purple)),
        axis,
        90.0,
        30.0,
    );
    assert_eq!(q.len(), 4);
    assert_eq!(q[0].tile, Rect::new(320.0 + 111.0, 416.0, 468.0, 480.0));
    assert_eq!((q[0].angle, q[1].angle), (180.0, 360.0));
    assert_eq!(
        q[3].tile,
        Rect::new(160.0, 384.0, 192.0, 416.0),
        "purple's eyes"
    );
    // A big piece: one 64-px sprite, its axis cell bottom left.
    let mut b = view(PieceShape::Big, (Color::Green, Color::Green));
    b.cells = [(2, 11, Color::Yellow), (3, 11, Color::Yellow)];
    let big = piece_sprites(&b, axis, 90.0, 32.0);
    assert_eq!(big.len(), 1);
    assert_eq!(big[0].tile, Rect::new(256.0, 224.0, 320.0, 288.0));
    // Centred on its two columns, 30 px apart.
    assert!((big[0].centre() - vec2(95.0, -4.0)).length() < 1e-3);
}

#[test]
fn a_doublets_second_puyo_orbits_the_axis() {
    let p = PieceView {
        shape: PieceShape::Doublet,
        rotation: 0,
        cells: [(2, 11, Color::Red), (2, 12, Color::Blue)],
        more: [None, None],
        fall_counter: 100,
        colors: (Color::Red, Color::Blue),
        rotate_counter: 0,
        flip_counter: 0,
        flip: false,
    };
    let axis = vec2(80.0, 100.0);
    // 30 px across, 28 down: an ellipse through the neighbouring cells.
    for (angle, at) in [
        (0.0, vec2(80.0, 72.0)),
        (90.0, vec2(110.0, 100.0)),
        (180.0, vec2(80.0, 128.0)),
    ] {
        let s = piece_sprites(&p, axis, angle, 32.0);
        assert!((s[1].pos - at).length() < 1e-3, "{angle}");
    }
    // In the holder, the next pair stands axis below, 33/48 size when small.
    let pair = Pair {
        colors: (Color::Red, Color::Blue),
        shape: PieceShape::Doublet,
    };
    let (puyos, eyes) = show::pair_sprites(&pair, vec2(47.0, 96.0), SMALL_PAIR, 32.0);
    assert!(eyes.is_empty());
    assert!((puyos[0].centre() - vec2(47.0, 96.0 + 11.0)).length() < 1e-3);
    assert!((puyos[1].centre() - vec2(47.0, 96.0 - 11.0)).length() < 1e-3);
}

/// `NuisanceTray::update` and `play` (`OtherObjects.cpp:407-458`), played
/// once a Tick after a change: `m_timer` steps 1.5 a Tick from 0, sprite
/// `i`'s timer is 3i behind it, and a sprite is drawn once its timer
/// passes 6 (`draw`), so sprite `i` first shows on the (6 + 2i)th `play`,
/// at timer 7.5. Its scale is Legacy's spring (numbers from Legacy's
/// formula), and snaps to 1 from timer 160.
#[test]
fn a_tray_sprite_springs_in_as_legacy_plays_it() {
    let mut tray = show::TrayBounce::default();
    tray.play();
    tray.update();
    assert_eq!(tray.sprite(0), None, "nothing in the Tick of the change");
    let mut first = [0; show::TRAY_SIZE];
    let mut scale0 = Vec::new();
    for k in 1..=120 {
        tray.play();
        for (i, f) in first.iter_mut().enumerate() {
            if *f == 0 && tray.sprite(i).is_some() {
                *f = k;
            }
        }
        scale0.push(tray.sprite(0));
    }
    assert_eq!(first, [6, 8, 10, 12, 14, 16]);
    // Sprite 0's timer after `play` k is 1.5 (k - 1).
    let at = |timer: f32| scale0[(timer / 1.5) as usize].unwrap();
    for (timer, legacy) in [
        (7.5, 0.25138),
        (12.0, 0.48154),
        (19.5, 1.01372),
        (30.0, 1.35534),
        (45.0, 1.0),
        (60.0, 0.86928),
        (90.0, 1.0352),
        (159.0, 0.99512),
    ] {
        assert!(
            (at(timer) - legacy).abs() < 1e-4,
            "timer {timer}: {}",
            at(timer)
        );
    }
    assert_eq!(at(160.5), 1.0);
    // Sprite 5 is 15 behind sprite 0.
    assert!((tray.sprite(5).unwrap() - at(178.5 - 15.0)).abs() < 1e-6);
    // A change starts it over.
    tray.update();
    assert_eq!(tray.sprite(0), None);
    tray.play();
    assert_eq!(tray.sprite(0), None);
}
