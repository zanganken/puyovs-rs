//! The Offline section: the setup form (prototype `S.offline`, screenshot
//! 18) and a solo game in the arena with its banner (prototype `S.game`,
//! `.gamemain`, screenshot 20).
//!
//! The form offers what a solo game needs: Rules (Tsu, Endless) and
//! Colours. #55 adds Players and character select, #56 the Fever modes.

use super::arena::{ArenaRect, ArenaText, spawn_arena};
use super::shell::MainPanel;
use super::theme::{self, *};
use super::widgets::{ButtonStyle, Choice, Picked, button, select};
use crate::i18n::{Strings, Tr};
use crate::play::{
    ArenaMatch, OfflineGame, OfflineRequest, OfflineRules, OfflineSetup, OfflineView,
};
use crate::skin::ArenaSkin;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

/// The Rules select.
#[derive(Component, Debug, Clone, Copy)]
pub struct RulesSelect;

/// The Colours select.
#[derive(Component, Debug, Clone, Copy)]
pub struct ColorsSelect;

/// "Play": starts a game with the form's choices.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflinePlay;

/// The game screen: arena and banner.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflineGameScreen;

/// The banner's title.
#[derive(Component, Debug, Clone, Copy)]
pub struct BannerTitle;

/// The banner's key hint.
#[derive(Component, Debug, Clone, Copy)]
pub struct BannerHint;

/// Pause / Resume.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflinePause;

/// "Play again", once the game is over.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflinePlayAgain;

/// "Quit": back to the setup form.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflineQuit;

/// The arena's pause overlay.
#[derive(Component, Debug, Clone, Copy)]
pub struct PauseOverlay;

/// Colours offered.
const COLORS: [u8; 3] = [3, 4, 5];
/// Banner height (prototype `.banner`).
const BANNER_HEIGHT: f32 = 48.0;
const BANNER_BG: Color = Color::srgb_u8(0x20, 0x25, 0x2c);
/// Below this banner width the key hint gives way to the title.
const HINT_MIN_WIDTH: f32 = 460.0;
/// The `h2` section label: 13px bold uppercase, muted.
const SECTION_LABEL: f32 = 13.0;

fn spawn_setup(
    mut commands: Commands,
    panel: Single<Entity, With<MainPanel>>,
    setup: Res<OfflineSetup>,
) {
    let root = commands
        .spawn((
            ChildOf(*panel),
            DespawnOnExit(OfflineView::Setup),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(root),
        Tr::new("offline-title"),
        theme::font_weight(SECTION_LABEL, BOLD),
        TextColor(MUTED),
        Node {
            margin: UiRect::new(px(0), px(0), px(2), px(8)),
            ..default()
        },
    ));
    let rules = OfflineRules::ALL
        .iter()
        .map(|r| Choice::Ui(Tr::new(r.label())))
        .collect();
    let rules_index = OfflineRules::ALL
        .iter()
        .position(|r| *r == setup.rules)
        .unwrap_or(0);
    let colors = COLORS
        .iter()
        .map(|c| Choice::Plain(c.to_string()))
        .collect();
    let colors_index = COLORS.iter().position(|c| *c == setup.colors).unwrap_or(1);
    for (label, field) in [
        (
            "offline-rules",
            commands.spawn(select(rules, rules_index, RulesSelect)).id(),
        ),
        (
            "offline-colours",
            commands
                .spawn(select(colors, colors_index, ColorsSelect))
                .id(),
        ),
    ] {
        let row = commands
            .spawn((
                ChildOf(root),
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    margin: UiRect::bottom(px(8)),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(row),
            Tr::new(label),
            theme::font(BODY),
            TextColor(TEXT),
            Node {
                width: px(90),
                flex_shrink: 0.0,
                ..default()
            },
        ));
        commands.entity(field).insert(ChildOf(row));
        commands.entity(field).entry::<Node>().and_modify(|mut n| {
            n.width = Val::Auto;
            n.flex_grow = 1.0;
            n.min_width = px(0);
            n.max_width = px(220);
        });
    }
    commands.spawn((
        ChildOf(root),
        Tr::new("offline-note"),
        theme::font(SMALL),
        TextColor(MUTED),
        Node {
            margin: UiRect::top(px(4)),
            ..default()
        },
    ));
    // The action bar (`.sticky-actions`): it only sticks to the panel's
    // bottom edge when the form scrolls, which this short form never does.
    let bar = commands
        .spawn((
            ChildOf(root),
            Node {
                padding: UiRect::top(px(24)),
                ..default()
            },
        ))
        .id();
    commands
        .spawn((
            ChildOf(bar),
            OfflinePlay,
            button(ButtonStyle::Primary, Tr::new("offline-play")),
        ))
        .observe(
            |_: On<Activate>, mut requests: MessageWriter<OfflineRequest>| {
                requests.write(OfflineRequest::Play);
            },
        );
}

fn pick(
    picked: On<Picked>,
    rules: Query<(), With<RulesSelect>>,
    colors: Query<(), With<ColorsSelect>>,
    mut setup: ResMut<OfflineSetup>,
) {
    if rules.contains(picked.entity) {
        if let Some(r) = OfflineRules::ALL.get(picked.index) {
            setup.rules = *r;
        }
    } else if colors.contains(picked.entity)
        && let Some(c) = COLORS.get(picked.index)
    {
        setup.colors = *c;
    }
}

fn request(request: OfflineRequest) -> impl Fn(On<Activate>, MessageWriter<OfflineRequest>) {
    move |_: On<Activate>, mut requests: MessageWriter<OfflineRequest>| {
        requests.write(request);
    }
}

fn spawn_game(
    mut commands: Commands,
    panel: Single<Entity, With<MainPanel>>,
    skin: Res<ArenaSkin>,
    arena: Option<Res<ArenaMatch>>,
) {
    let seats = arena.map_or(1, |a| a.current().view().seat_count());
    // Fills the whole panel, its padding included (`.gamemain`).
    let screen = commands
        .spawn((
            ChildOf(*panel),
            OfflineGameScreen,
            DespawnOnExit(OfflineView::Game),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .id();
    let fit = commands
        .spawn((
            ChildOf(screen),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    let root = spawn_arena(&mut commands, fit, seats, &skin);
    commands.spawn((
        ChildOf(root),
        PauseOverlay,
        ArenaRect::new(0.0, 0.0, 640.0, 480.0),
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        // `#000b` blended in sRGB, as the prototype is; Bevy blends in linear
        // light, where the same darkness takes a higher alpha.
        BackgroundColor(Color::BLACK.with_alpha(0.9)),
        children![
            (
                Tr::new("offline-paused"),
                ArenaText(22.0),
                theme::font_weight(22.0, BOLD),
                TextColor(WHITE),
                Node {
                    margin: UiRect::bottom(px(6)),
                    ..default()
                },
            ),
            (
                Tr::new("offline-paused-hint"),
                ArenaText(15.0),
                theme::font(15.0),
                TextColor(WHITE),
            ),
        ],
    ));

    let banner = commands
        .spawn((
            ChildOf(screen),
            Node {
                height: px(BANNER_HEIGHT),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                column_gap: px(12),
                padding: UiRect::horizontal(px(16)),
                border: UiRect::top(px(1)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(BANNER_BG),
            BorderColor::all(CARD_BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(banner),
        BannerTitle,
        Tr::new("offline-banner"),
        theme::font(16.0),
        TextColor(TEXT),
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(banner),
        BannerHint,
        Tr::new("offline-hint"),
        theme::font(BODY),
        TextColor(TEXT.with_alpha(DIM)),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));
    commands
        .spawn((
            ChildOf(banner),
            OfflinePlayAgain,
            button(ButtonStyle::Primary, Tr::new("offline-play-again")),
        ))
        .observe(request(OfflineRequest::Play));
    commands
        .spawn((
            ChildOf(banner),
            OfflinePause,
            button(ButtonStyle::Ghost, Tr::new("offline-pause")),
        ))
        .observe(request(OfflineRequest::TogglePause));
    commands
        .spawn((
            ChildOf(banner),
            OfflineQuit,
            button(ButtonStyle::Ghost, Tr::new("offline-quit")),
        ))
        .observe(request(OfflineRequest::Quit));
}

fn shown(on: bool) -> Display {
    if on { Display::Flex } else { Display::None }
}

/// The banner's title and hint follow the game.
fn follow_game_texts(
    game: Res<OfflineGame>,
    strings: Res<Strings>,
    screens: Query<&ComputedNode, With<OfflineGameScreen>>,
    mut titles: Query<&mut Tr, (With<BannerTitle>, Without<BannerHint>)>,
    mut hints: Query<(&mut Tr, &mut Node), With<BannerHint>>,
) {
    let over = game.is_over();
    let rules = strings.get(game.setup.rules.label());
    let title = Tr::new(if over {
        "offline-banner-over"
    } else {
        "offline-banner"
    })
    .arg("rules", rules);
    for mut tr in &mut titles {
        tr.set_if_neq(title.clone());
    }
    let wide = screens
        .iter()
        .next()
        .is_none_or(|n| n.size().x * n.inverse_scale_factor() > HINT_MIN_WIDTH);
    for (mut tr, mut node) in &mut hints {
        tr.set_if_neq(Tr::new(if over {
            "offline-hint-over"
        } else {
            "offline-hint"
        }));
        if node.display != shown(wide) {
            node.display = shown(wide);
        }
    }
}

type AgainOnly = (
    With<OfflinePlayAgain>,
    Without<OfflinePause>,
    Without<PauseOverlay>,
);
type PauseOnly = (With<OfflinePause>, Without<PauseOverlay>);

/// Play again shows once the game is over, Pause until then; the pause
/// overlay while paused.
fn follow_game_buttons(
    game: Res<OfflineGame>,
    mut again: Query<&mut Node, AgainOnly>,
    mut pause: Query<(&mut Node, &Children), PauseOnly>,
    mut overlay: Query<&mut Node, With<PauseOverlay>>,
    mut labels: Query<&mut Tr>,
) {
    let over = game.is_over();
    for mut node in &mut again {
        if node.display != shown(over) {
            node.display = shown(over);
        }
    }
    let label = Tr::new(if game.paused {
        "offline-resume"
    } else {
        "offline-pause"
    });
    for (mut node, children) in &mut pause {
        if node.display != shown(!over) {
            node.display = shown(!over);
        }
        for child in children {
            if let Ok(mut tr) = labels.get_mut(*child) {
                tr.set_if_neq(label.clone());
            }
        }
    }
    for mut node in &mut overlay {
        if node.display != shown(game.paused) {
            node.display = shown(game.paused);
        }
    }
}

pub(crate) struct OfflineScreenPlugin;

impl Plugin for OfflineScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(pick)
            .add_systems(OnEnter(OfflineView::Setup), spawn_setup)
            .add_systems(OnEnter(OfflineView::Game), spawn_game)
            .add_systems(
                Update,
                (follow_game_texts, follow_game_buttons)
                    .run_if(in_state(OfflineView::Game))
                    .run_if(resource_exists::<OfflineGame>),
            );
    }
}
