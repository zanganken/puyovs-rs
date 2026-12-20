//! A round's opening and close, Tick by Tick: Legacy's READY / GO
//! animation (`ready.xml` in the background folder, started by
//! `Game.cpp:323,553` and drawn at `Game.cpp:725`) and its in-field
//! end-of-match menu (`Menu.cpp`, opened by `Game::checkEnd`).

use bevy::math::{Vec2, vec2};
use puyovs_client::end_menu::{self, END_MENU_AFTER, EndChoice, EndMenu};
use puyovs_client::ready_go::{self, ReadyGoSound};
use puyovs_core::game::Buttons;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn close2(a: Vec2, b: Vec2) -> bool {
    close(a.x, b.x) && close(a.y, b.y)
}

/// `ready.xml`'s `readygo`, read with Legacy's `Animation::getLocalTimer`
/// (`Animation.cpp:670-695`). Expected values were worked out from the
/// script by hand (elastic: `(e-s)/(e^a-1)·cos(2πβu)·e^(au) + s -
/// (e-s)/(e^a-1)`).
#[test]
fn ready_drops_in_wobbles_squashes_and_go_springs_in_then_fades() {
    // t 0: READY fades in from 0 over 10 Ticks, from 240 above the centre.
    let f = ready_go::frame(0).expect("playing");
    assert!(close(f.ready.alpha, 0.0));
    assert!(close2(f.ready.offset, vec2(0.0, -240.0)));
    assert!(close(f.go.alpha, 0.0));
    let f = ready_go::frame(5).unwrap();
    assert!(close(f.ready.alpha, 0.5));
    assert!(close2(f.ready.offset, vec2(0.0, -100.374_33)));
    // The elastic drop overshoots 37.6 below the centre at t 20, rests at 40.
    let f = ready_go::frame(20).unwrap();
    assert!(close(f.ready.alpha, 1.0));
    assert!(close2(f.ready.offset, vec2(0.0, 37.564_234)));
    assert!(close2(
        ready_go::frame(40).unwrap().ready.offset,
        Vec2::ZERO
    ));
    assert!(close2(ready_go::frame(79).unwrap().ready.scale, Vec2::ONE));
    // t 80-100: cubic squash, x 1→2, y 1→0.
    assert!(close2(
        ready_go::frame(90).unwrap().ready.scale,
        vec2(1.125, 0.875)
    ));
    // t 100: READY is still drawn (its 1-Tick fade starts at 1), GO starts.
    let f = ready_go::frame(100).unwrap();
    assert!(close(f.ready.alpha, 1.0));
    assert!(close2(f.ready.scale, vec2(2.0, 0.0)));
    assert!(close(f.go.alpha, 0.0));
    assert!(close2(f.go.scale, vec2(2.0, 0.0)));
    let f = ready_go::frame(101).unwrap();
    assert!(close(f.ready.alpha, 0.0));
    assert!(close(f.go.alpha, 0.1));
    // GO's elastic spring over 60 Ticks.
    let f = ready_go::frame(115).unwrap();
    assert!(close(f.go.alpha, 1.0));
    assert!(close2(f.go.scale, vec2(0.450_487_8, 1.549_512_2)));
    assert!(close2(
        ready_go::frame(130).unwrap().go.scale,
        vec2(1.182_425_5, 0.817_574_5)
    ));
    assert!(close2(ready_go::frame(160).unwrap().go.scale, Vec2::ONE));
    assert!(close2(ready_go::frame(160).unwrap().go.offset, Vec2::ZERO));
    // t 170-180: GO fades out; at 180 the animation is over and hidden
    // (`m_t > m_duration`, duration 3 * 60).
    assert!(close(ready_go::frame(170).unwrap().go.alpha, 1.0));
    assert!(close(ready_go::frame(175).unwrap().go.alpha, 0.5));
    assert!(close(ready_go::frame(179).unwrap().go.alpha, 0.1));
    assert!(ready_go::frame(180).is_none());
    assert!(ready_go::frame(5000).is_none());
}

/// The frame drawn after the Match's Tick `n` is the animation's time
/// `n - 1`: Legacy prepares it and plays its time 0 within the Tick that
/// resets the players (`Player.cpp:252`, `Game.cpp:553`).
#[test]
fn the_animation_follows_the_round_ticks() {
    assert_eq!(ready_go::at_tick(1), ready_go::frame(0));
    assert_eq!(ready_go::at_tick(101), ready_go::frame(100));
    assert_eq!(ready_go::at_tick(0), ready_go::frame(0));
    assert!(ready_go::at_tick(181).is_none());
}

/// `<playSound name="ready"/>` at 0 and `<playSound name="go"/>` at 100.
#[test]
fn ready_and_go_sounds_cue_at_0_and_100() {
    let cues: Vec<(u32, ReadyGoSound)> = (0..200)
        .filter_map(|t| ready_go::sound(t).map(|s| (t, s)))
        .collect();
    assert_eq!(cues, [(0, ReadyGoSound::Ready), (100, ReadyGoSound::Go)]);
}

/// READY is 280×148 centred on (140, 74), GO 197×112 on (100, 56), both
/// drawn at the arena's (320, 240) plus their path (`Animation::init`
/// with `PosVectorFloat(320, 240)`; `Sprite::draw` scales about the
/// centre).
#[test]
fn the_sprites_are_drawn_about_their_centres_at_the_arena_centre() {
    let f = ready_go::frame(60).unwrap();
    let r = ready_go::ready_rect(&f.ready);
    assert!(close2(r.min, vec2(180.0, 166.0)) && close2(r.max, vec2(460.0, 314.0)));
    let f = ready_go::frame(90).unwrap();
    let r = ready_go::ready_rect(&f.ready);
    assert!(close2(
        r.min,
        vec2(320.0 - 140.0 * 1.125, 240.0 - 74.0 * 0.875)
    ));
    let f = ready_go::frame(160).unwrap();
    let g = ready_go::go_rect(&f.go);
    assert!(close2(g.min, vec2(220.0, 184.0)) && close2(g.max, vec2(417.0, 296.0)));
}

/// `Game::checkEnd` (`Game.cpp:897-916`): once no active player is still
/// playing, `m_timerEndMatch` counts up every Tick, from 1 on that Tick,
/// and the menu opens (`m_menuSelect = 2`) when it reaches 120.
#[test]
fn the_end_menu_opens_on_the_120th_tick_with_every_seat_done() {
    assert_eq!(END_MENU_AFTER, 120);
    assert!(!end_menu::opens(500, 500 + 118));
    assert!(end_menu::opens(500, 500 + 119));
    assert!(end_menu::opens(500, 900));
}

/// `Menu.cpp`: three entries, Rematch, Select Character, Quit, top to
/// bottom; it opens on Rematch (`m_select = 0`); Down and Up move one
/// entry and stop at the ends (`Menu.cpp:77-84`); A confirms
/// (`Menu.cpp:86`). B and Start do nothing (B only confirms with
/// `swapABConfirm`).
#[test]
fn the_end_menu_lists_its_entries_and_is_steered_with_up_down_and_a() {
    assert_eq!(
        EndChoice::ALL,
        [
            EndChoice::Rematch,
            EndChoice::SelectCharacter,
            EndChoice::Quit
        ]
    );
    let mut menu = EndMenu::default();
    assert_eq!(menu.selected(), EndChoice::Rematch);
    assert_eq!(menu.tick(Buttons::UP), None);
    assert_eq!(menu.selected(), EndChoice::Rematch, "stops at the top");
    menu.tick(Buttons::DOWN);
    assert_eq!(menu.selected(), EndChoice::SelectCharacter);
    menu.tick(Buttons::DOWN);
    menu.tick(Buttons::DOWN);
    assert_eq!(menu.selected(), EndChoice::Quit, "stops at the bottom");
    assert_eq!(menu.tick(Buttons::B), None);
    assert_eq!(menu.tick(Buttons::START), None);
    menu.tick(Buttons::UP);
    assert_eq!(menu.tick(Buttons::A), Some(EndChoice::SelectCharacter));
    let mut menu = EndMenu::default();
    assert_eq!(menu.tick(Buttons::A), Some(EndChoice::Rematch));
    let mut menu = EndMenu::default();
    menu.tick(Buttons::DOWN);
    menu.tick(Buttons::DOWN);
    assert_eq!(menu.tick(Buttons::A), Some(EndChoice::Quit));
}

/// `Menu.cpp:42-58`: each Tick, before reading the Buttons, the selected
/// entry grows a third of the way to full size and the others are drawn
/// at 0.8.
#[test]
fn the_selected_entry_grows_a_third_of_the_way_each_tick() {
    let mut menu = EndMenu::default();
    menu.tick(Buttons::NONE);
    assert!(close(menu.scale(0), 1.0));
    assert!(close(menu.scale(1), 0.8) && close(menu.scale(2), 0.8));
    // The move is read after this Tick's sizes: Select Character grows
    // from the next Tick.
    menu.tick(Buttons::DOWN);
    assert!(close(menu.scale(1), 0.8));
    menu.tick(Buttons::NONE);
    assert!(close(menu.scale(1), 0.8 + 0.2 / 3.0));
    assert!(close(menu.scale(0), 0.8));
    menu.tick(Buttons::NONE);
    assert!(close(
        menu.scale(1),
        0.866_666_7 + (1.0 - 0.866_666_7) / 3.0
    ));
}
