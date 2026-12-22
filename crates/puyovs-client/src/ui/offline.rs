//! The Offline section: the setup form (prototype `S.offline`, screenshot
//! 18), character select in the arena (prototype `S['offline-select']`,
//! screenshot 19), and the game in the arena with its banner (prototype
//! `S.game`, `.gamemain`, screenshot 20).
//!
//! The form offers Rules (Tsu, Fever, Endless, Endless Fever, Non-stop
//! Fever), Players (1-8: the player and a CPU in every other Seat) and
//! Colours. Besides the mouse, the game's Buttons play it ([`SetupCursor`]),
//! so a keyboard or a gamepad alone reaches every mode.

use super::arena::{ArenaRect, ArenaText, spawn_arena};
use super::charselect::{SlotClicked, spawn_char_select};
use super::end_menu::spawn_end_menu;
use super::ready_go::spawn_ready_go;
use super::shell::MainPanel;
use super::theme::{self, *};
use super::widgets::{ButtonStyle, Choice, Picked, Select, TextField, button, select};
use crate::charselect::CharacterSelect;
use crate::controls::ButtonSampler;
use crate::i18n::{Strings, Tr};
use crate::play::{
    ArenaMatch, MAX_PLAYERS, OfflineGame, OfflineRequest, OfflineRules, OfflineSetup, OfflineView,
};
use crate::settings::Settings;
use crate::skin::ArenaSkin;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use puyovs_core::game::Buttons;

/// The Rules select.
#[derive(Component, Debug, Clone, Copy)]
pub struct RulesSelect;

/// The Players select.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlayersSelect;

/// The Colours select.
#[derive(Component, Debug, Clone, Copy)]
pub struct ColorsSelect;

/// "Choose characters": on to character select with the form's choices.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflineChoose;

/// Character select's screen: arena and banner.
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectScreen;

/// Character select's banner title: "Offline · Tsu · choosing for".
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectTitle;

/// Who is choosing, in bold after the title.
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectWho;

/// "Undo" (B), or "Back" to the form when nothing is picked.
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectUndo;

/// "Play", once everyone has chosen.
#[derive(Component, Debug, Clone, Copy)]
pub struct SelectPlay;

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

/// "Quit": back to the setup form.
#[derive(Component, Debug, Clone, Copy)]
pub struct OfflineQuit;

/// The arena's pause overlay.
#[derive(Component, Debug, Clone, Copy)]
pub struct PauseOverlay;

/// The pause overlay's place in the arena's stack: over everything,
/// the next holders ([`super::arena::HOLDER_Z`]) included.
const PAUSE_Z: ZIndex = ZIndex(5);

/// Where the game's Buttons are on the setup form: one of the three
/// selects, or "Choose characters". Shown once a Button has moved it.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SetupCursor {
    pub row: usize,
    pub shown: bool,
    /// The Buttons held on the last frame, to see fresh presses.
    last: Buttons,
}

/// The form's rows: Rules, Players, Colours, "Choose characters".
const SETUP_ROWS: usize = 4;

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
    let players = (1..=MAX_PLAYERS)
        .map(|n| Choice::Plain(n.to_string()))
        .collect();
    let players_index = usize::from(setup.players.clamp(1, MAX_PLAYERS) - 1);
    for (label, field) in [
        (
            "offline-rules",
            commands.spawn(select(rules, rules_index, RulesSelect)).id(),
        ),
        (
            "offline-players",
            commands
                .spawn(select(players, players_index, PlayersSelect))
                .id(),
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
            OfflineChoose,
            button(ButtonStyle::Primary, Tr::new("offline-choose")),
        ))
        .observe(request(OfflineRequest::ChooseCharacters));
}

fn pick(
    picked: On<Picked>,
    rules: Query<(), With<RulesSelect>>,
    players: Query<(), With<PlayersSelect>>,
    colors: Query<(), With<ColorsSelect>>,
    mut setup: ResMut<OfflineSetup>,
) {
    if rules.contains(picked.entity) {
        if let Some(r) = OfflineRules::ALL.get(picked.index) {
            setup.rules = *r;
        }
    } else if players.contains(picked.entity) {
        if let Ok(n) = u8::try_from(picked.index + 1)
            && n <= MAX_PLAYERS
        {
            setup.players = n;
        }
    } else if colors.contains(picked.entity)
        && let Some(c) = COLORS.get(picked.index)
    {
        setup.colors = *c;
    }
}

/// The game's Buttons on the setup form: Up and Down move between the rows,
/// Left and Right change a select's choice, A on "Choose characters" or
/// Start anywhere goes on. Typing in a text field (the chat) keeps them.
#[allow(clippy::too_many_arguments)]
fn navigate_setup(
    mut cursor: ResMut<SetupCursor>,
    mut sampler: ResMut<ButtonSampler>,
    focus: Res<InputFocus>,
    fields: Query<&Children, With<TextField>>,
    mut selects: Query<(Entity, &mut Select, Has<RulesSelect>, Has<PlayersSelect>)>,
    colors: Query<(), With<ColorsSelect>>,
    mut requests: MessageWriter<OfflineRequest>,
    mut commands: Commands,
) {
    let held = sampler.sample();
    let fresh = held.without(cursor.last);
    cursor.last = held;
    let typing = focus
        .get()
        .is_some_and(|f| fields.iter().any(|c| c.contains(&f)));
    if typing || fresh == Buttons::NONE {
        return;
    }
    let row = cursor.row;
    if fresh.contains(Buttons::START) || (fresh.contains(Buttons::A) && row == SETUP_ROWS - 1) {
        requests.write(OfflineRequest::ChooseCharacters);
        return;
    }
    let mut moved = row;
    if fresh.contains(Buttons::UP) {
        moved = row.saturating_sub(1);
    }
    if fresh.contains(Buttons::DOWN) {
        moved = (row + 1).min(SETUP_ROWS - 1);
    }
    let step: isize = match (
        fresh.contains(Buttons::LEFT),
        fresh.contains(Buttons::RIGHT),
    ) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    if step != 0 {
        let target = selects.iter_mut().find(|(e, _, rules, players)| match row {
            0 => *rules,
            1 => *players,
            2 => colors.contains(*e),
            _ => false,
        });
        if let Some((entity, mut select, ..)) = target {
            let last = select.choices.len().saturating_sub(1) as isize;
            let index = (select.selected as isize + step).clamp(0, last) as usize;
            if index != select.selected {
                select.selected = index;
                commands.trigger(Picked { entity, index });
            }
        }
    }
    if moved != cursor.row || !cursor.shown {
        cursor.row = moved;
        cursor.shown = true;
    }
}

/// Outlines the row the game's Buttons are on, once they have moved.
#[allow(clippy::type_complexity)]
fn show_setup_cursor(
    cursor: Res<SetupCursor>,
    mut selects: Query<
        (
            Entity,
            &mut BorderColor,
            Has<RulesSelect>,
            Has<PlayersSelect>,
        ),
        With<Select>,
    >,
    colors: Query<(), With<ColorsSelect>>,
    mut choose: Query<(Entity, Option<&Outline>), With<OfflineChoose>>,
    mut commands: Commands,
) {
    if !cursor.is_changed() {
        return;
    }
    for (entity, mut border, rules, players) in &mut selects {
        let row = if rules {
            0
        } else if players {
            1
        } else if colors.contains(entity) {
            2
        } else {
            continue;
        };
        let color = if cursor.shown && cursor.row == row {
            ACCENT
        } else {
            CARD_BORDER
        };
        if border.top != color {
            *border = BorderColor::all(color);
        }
    }
    for (entity, outline) in &mut choose {
        let on = cursor.shown && cursor.row == SETUP_ROWS - 1;
        match (on, outline.is_some()) {
            (true, false) => {
                commands
                    .entity(entity)
                    .insert(Outline::new(px(2), px(2), ACCENT_TEXT));
            }
            (false, true) => {
                commands.entity(entity).remove::<Outline>();
            }
            _ => {}
        }
    }
}

/// Starts each visit to the form with the cursor hidden on the first row,
/// and nothing held over from the game.
fn reset_setup_cursor(mut cursor: ResMut<SetupCursor>, mut sampler: ResMut<ButtonSampler>) {
    sampler.release_all();
    *cursor = SetupCursor::default();
}

fn request(request: OfflineRequest) -> impl Fn(On<Activate>, MessageWriter<OfflineRequest>) {
    move |_: On<Activate>, mut requests: MessageWriter<OfflineRequest>| {
        requests.write(request);
    }
}

/// A screen filling the whole panel, its padding included (`.gamemain`):
/// the arena's area over a 48 px banner. Returns (screen, arena area,
/// banner).
fn spawn_arena_screen(
    commands: &mut Commands,
    panel: Entity,
    view: OfflineView,
    marker: impl Bundle,
) -> (Entity, Entity, Entity) {
    let screen = commands
        .spawn((
            ChildOf(panel),
            marker,
            DespawnOnExit(view),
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
    (screen, fit, banner)
}

/// A hint naming the menus' confirm and cancel Buttons.
fn menu_hint(key: &'static str, swap: bool) -> Tr {
    let (confirm, cancel) = if swap { ("B", "A") } else { ("A", "B") };
    Tr::new(key).arg("confirm", confirm).arg("cancel", cancel)
}

fn spawn_hint(commands: &mut Commands, banner: Entity, hint: Tr) {
    commands.spawn((
        ChildOf(banner),
        BannerHint,
        hint,
        theme::font(BODY),
        TextColor(TEXT.with_alpha(DIM)),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// Character select: the arena with the grid, and a banner saying whose
/// pick it is.
fn spawn_select(
    mut commands: Commands,
    panel: Single<Entity, With<MainPanel>>,
    skin: Res<ArenaSkin>,
    select: Option<Res<CharacterSelect>>,
    settings: Res<Settings>,
) {
    let players = select.map_or(1, |s| s.pickers().len());
    let (_, fit, banner) =
        spawn_arena_screen(&mut commands, *panel, OfflineView::Select, SelectScreen);
    let root = spawn_arena(&mut commands, fit, 0, &skin);
    let labels = (0..players)
        .map(|i| {
            let n = i as u32 + 1;
            if i == 0 {
                Tr::new("select-caption-you").arg("n", n)
            } else {
                Tr::new("select-caption-cpu")
                    .arg("n", n)
                    .arg("cpu", i as u32)
            }
        })
        .collect();
    spawn_char_select(&mut commands, root, labels, &skin.char_select);
    let title = commands
        .spawn((
            ChildOf(banner),
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                column_gap: px(5),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(title),
        SelectTitle,
        Tr::new("select-banner"),
        theme::font(16.0),
        TextColor(TEXT),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(title),
        SelectWho,
        Tr::new("player-you"),
        theme::font_weight(16.0, BOLD),
        TextColor(TEXT),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));
    spawn_hint(
        &mut commands,
        banner,
        menu_hint("select-hint", settings.swap_confirm_cancel),
    );
    commands
        .spawn((
            ChildOf(banner),
            SelectUndo,
            button(ButtonStyle::Ghost, Tr::new("select-back")),
        ))
        .observe(request(OfflineRequest::Undo));
    commands
        .spawn((
            ChildOf(banner),
            SelectPlay,
            button(ButtonStyle::Primary, Tr::new("select-play")),
        ))
        .observe(request(OfflineRequest::Play));
}

type UndoOnly = (With<SelectUndo>, Without<SelectPlay>);

/// The banner follows the picks: whose turn it is, Undo or Back, Play once
/// everyone has chosen.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn follow_select(
    select: Option<Res<CharacterSelect>>,
    setup: Res<OfflineSetup>,
    strings: Res<Strings>,
    screens: Query<&ComputedNode, With<SelectScreen>>,
    mut title: Query<&mut Tr, (With<SelectTitle>, Without<SelectWho>)>,
    mut who: Query<(&mut Tr, &mut Node), (With<SelectWho>, Without<SelectTitle>)>,
    mut hints: Query<
        &mut Node,
        (
            With<BannerHint>,
            Without<SelectWho>,
            Without<SelectUndo>,
            Without<SelectPlay>,
        ),
    >,
    mut undo: Query<(&mut Node, &Children), (UndoOnly, Without<SelectWho>, Without<BannerHint>)>,
    mut play: Query<
        &mut Node,
        (
            With<SelectPlay>,
            Without<SelectWho>,
            Without<BannerHint>,
            Without<SelectUndo>,
        ),
    >,
    mut labels: Query<&mut Tr, (Without<SelectTitle>, Without<SelectWho>)>,
) {
    let Some(select) = select else { return };
    let rules = strings.get(setup.rules.label());
    let choosing = select.choosing();
    let key = if choosing.is_some() {
        "select-banner"
    } else {
        "select-banner-done"
    };
    for mut tr in &mut title {
        tr.set_if_neq(Tr::new(key).arg("rules", rules.clone()));
    }
    for (mut tr, mut node) in &mut who {
        let name = match choosing {
            Some(0) | None => Tr::new("player-you"),
            Some(i) => Tr::new("player-cpu").arg("n", i as u32),
        };
        tr.set_if_neq(name);
        if node.display != shown(choosing.is_some()) {
            node.display = shown(choosing.is_some());
        }
    }
    let wide = screens
        .iter()
        .next()
        .is_none_or(|n| n.size().x * n.inverse_scale_factor() > HINT_MIN_WIDTH);
    for mut node in &mut hints {
        if node.display != shown(wide) {
            node.display = shown(wide);
        }
    }
    let label = Tr::new(if select.any_chosen() {
        "select-undo"
    } else {
        "select-back"
    });
    for (_, children) in &mut undo {
        for child in children {
            if let Ok(mut tr) = labels.get_mut(*child) {
                tr.set_if_neq(label.clone());
            }
        }
    }
    for mut node in &mut play {
        if node.display != shown(choosing.is_none()) {
            node.display = shown(choosing.is_none());
        }
    }
}

/// A click on a grid cell picks that slot.
fn forward_clicks(
    mut clicks: MessageReader<SlotClicked>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    for SlotClicked(slot) in clicks.read() {
        requests.write(OfflineRequest::Pick(*slot));
    }
}

fn spawn_game(
    mut commands: Commands,
    panel: Single<Entity, With<MainPanel>>,
    skin: Res<ArenaSkin>,
    arena: Option<Res<ArenaMatch>>,
    settings: Res<Settings>,
) {
    let seats = arena.map_or(1, |a| a.current().view().seat_count());
    let (_, fit, banner) =
        spawn_arena_screen(&mut commands, *panel, OfflineView::Game, OfflineGameScreen);
    let root = spawn_arena(&mut commands, fit, seats, &skin);
    spawn_ready_go(&mut commands, root, &skin);
    spawn_end_menu(&mut commands, root, seats, &skin);
    commands.spawn((
        ChildOf(root),
        PauseOverlay,
        PAUSE_Z,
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
                menu_hint("offline-paused-hint", settings.swap_confirm_cancel),
                ArenaText(15.0),
                theme::font(15.0),
                TextColor(WHITE),
            ),
        ],
    ));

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
    spawn_hint(
        &mut commands,
        banner,
        menu_hint("offline-hint", settings.swap_confirm_cancel),
    );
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
    game: Option<Res<OfflineGame>>,
    arena: Option<Res<ArenaMatch>>,
    strings: Res<Strings>,
    settings: Res<Settings>,
    screens: Query<&ComputedNode, With<OfflineGameScreen>>,
    mut titles: Query<&mut Tr, (With<BannerTitle>, Without<BannerHint>)>,
    mut hints: Query<(&mut Tr, &mut Node), With<BannerHint>>,
) {
    let Some(game) = game else { return };
    let over = game.is_over();
    let won = arena.is_some_and(|a| a.current().view().seat(0).won());
    let rules = strings.get(game.setup.rules.label());
    let title = Tr::new(match (over, won) {
        (true, true) => "offline-banner-won",
        (true, false) => "offline-banner-over",
        _ => "offline-banner",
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
        let menu = game.end_menu.is_some();
        let key = match (over, game.solo()) {
            (true, _) if menu => "offline-hint-over",
            (true, _) => "offline-hint-done",
            (false, true) => "offline-hint",
            // Start gives up only a game alone.
            (false, false) => "offline-hint-versus",
        };
        tr.set_if_neq(menu_hint(key, settings.swap_confirm_cancel));
        if node.display != shown(wide) {
            node.display = shown(wide);
        }
    }
}

type PauseOnly = (With<OfflinePause>, Without<PauseOverlay>);

/// Pause shows until the game is over (the end menu takes over then); the
/// pause overlay while paused.
fn follow_game_buttons(
    game: Option<Res<OfflineGame>>,
    mut pause: Query<(&mut Node, &Children), PauseOnly>,
    mut overlay: Query<&mut Node, With<PauseOverlay>>,
    mut labels: Query<&mut Tr>,
) {
    let Some(game) = game else { return };
    let over = game.is_over();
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
            .init_resource::<SetupCursor>()
            .add_systems(
                OnEnter(OfflineView::Setup),
                (spawn_setup, reset_setup_cursor),
            )
            .add_systems(OnEnter(OfflineView::Select), spawn_select)
            .add_systems(OnEnter(OfflineView::Game), spawn_game)
            .add_systems(
                Update,
                (
                    (follow_game_texts, follow_game_buttons)
                        .run_if(in_state(OfflineView::Game))
                        .run_if(resource_exists::<OfflineGame>),
                    (follow_select, forward_clicks)
                        .run_if(in_state(OfflineView::Select))
                        .run_if(resource_exists::<CharacterSelect>),
                    (navigate_setup, show_setup_cursor)
                        .chain()
                        .run_if(in_state(OfflineView::Setup)),
                ),
            );
    }
}
