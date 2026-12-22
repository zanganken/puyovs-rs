//! Shows a full board of linked puyos at rest, to look at how sprites meet:
//! `cargo run -p puyovs-client --example arena_board -- WIDTH HEIGHT BOARD`.
//! The board fills the top-left WIDTH × HEIGHT of a 1920 × 1080 window (under
//! WSLg, a window of some other sizes brings the display server down).
//! BOARD is a digit a cell from the bottom row up, 1-5 the colours; a short
//! one is repeated. Take the picture over BRP (`brp_extras/screenshot`).

use bevy::prelude::*;
use bevy::ui::GlobalZIndex;
use puyovs_client::play::ArenaMatch;
use puyovs_client::skin::ArenaSkin;
use puyovs_client::ui::arena::spawn_arena;
use puyovs_core::game::{
    Match, MatchSetup, PreGame, RoomOptions, RuleSetKind, SeatSetup, pregame_snapshot,
};
use puyovs_core::message::SpectateState;

const SEATS: usize = 2;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [width, height, board] = &args[..] else {
        eprintln!("usage: arena_board WIDTH HEIGHT BOARD");
        std::process::exit(2);
    };
    let size = vec2(width.parse().unwrap(), height.parse().unwrap());
    let options = RoomOptions::default();
    let mut m = Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options,
        seed: 1,
        seats: (0..SEATS).map(|i| SeatSetup::remote(i as u32)).collect(),
    });
    let snapshot = SpectateState {
        phase: 45,
        field: board.chars().cycle().take(72).collect(),
        ..pregame_snapshot(RuleSetKind::Tsu, &options, PreGame::Waiting { seed: 1 })
    };
    for seat in 0..SEATS {
        m.rebuild_seat(seat, &snapshot).expect("a Remote Seat");
    }
    let mut app = puyovs_client::build_app();
    let mut windows = app.world_mut().query::<&mut Window>();
    windows.single_mut(app.world_mut()).unwrap().resolution = (1920, 1080).into();
    app.insert_resource(ArenaMatch::new(m))
        .insert_resource(Area(size))
        .add_systems(PostStartup, show)
        .run();
}

#[derive(Resource)]
struct Area(Vec2);

fn show(mut commands: Commands, skin: Res<ArenaSkin>, area: Res<Area>) {
    let parent = commands
        .spawn((
            GlobalZIndex(1000),
            Node {
                position_type: PositionType::Absolute,
                width: px(area.0.x),
                height: px(area.0.y),
                ..default()
            },
        ))
        .id();
    spawn_arena(&mut commands, parent, SEATS, &skin);
}
