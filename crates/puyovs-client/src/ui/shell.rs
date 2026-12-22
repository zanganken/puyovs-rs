//! The shell around every screen after login (prototype `shell()`,
//! screenshot 04): the 44px top bar, the strip row, and the body of nav
//! rail | main panel | dock.
//!
//! The shell owns only the frame. Later screens fill its slots:
//! - [`MainPanel`]: the active [`Section`]'s content. A screen spawns its
//!   content as children of the panel in `OnEnter(Section::…)`, with
//!   `DespawnOnExit(Section::…)`. The panel scrolls ([`super::scroll`]) when
//!   the content is taller than it is, and each screen opens at the top.
//! - [`DockSlot`]: the chat dock ([`super::dock`]), which also sets the
//!   slot's width when it collapses.
//! - [`GameTabsSlot`]: the open games' tabs (#59), between the server and
//!   the player's name.
//! - [`StripSlot`]: the "Reconnecting…" strip (#63), between the top bar and
//!   the body.
//! - [`SettingsPage`]: the active [`SettingsTab`]'s content (#70, #71).

use super::icons::{Icon, Icons};
use super::play::PlayPage;
use super::theme::{self, *};
use super::widgets::ButtonStyle;
use crate::i18n::Tr;
use crate::play::OfflineView;
use crate::session::{Screen, Section, Session};
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, ScrollArea};
use bevy::window::PrimaryWindow;

#[derive(Component, Debug, Clone, Copy)]
pub struct ShellRoot;

#[derive(Component, Debug, Clone, Copy)]
pub struct TopBar;

/// The connection dot and server name.
#[derive(Component, Debug, Clone, Copy)]
pub struct ServerStatus;

#[derive(Component, Debug, Clone, Copy)]
struct StatusDot;

#[derive(Component, Debug, Clone, Copy)]
struct ServerName;

/// The player's name and rating.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlayerLabel;

/// The top bar's gear: opens Settings.
#[derive(Component, Debug, Clone, Copy)]
pub struct SettingsShortcut;

/// The app version, after the gear.
#[derive(Component, Debug, Clone, Copy)]
pub struct VersionText;

/// Slot for the open games' tabs (#59). It takes the top bar's free width.
#[derive(Component, Debug, Clone, Copy)]
pub struct GameTabsSlot;

/// Slot for a strip between the top bar and the body (#63).
#[derive(Component, Debug, Clone, Copy)]
pub struct StripSlot;

#[derive(Component, Debug, Clone, Copy)]
pub struct NavRail;

/// A nav rail item, and the section it opens.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RailItem(pub Section);

/// The main panel: holds the active section's content.
#[derive(Component, Debug, Clone, Copy)]
pub struct MainPanel;

/// Slot for the chat dock (#53).
#[derive(Component, Debug, Clone, Copy)]
pub struct DockSlot;

/// The tabs of Settings.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Section = Section::Settings)]
pub enum SettingsTab {
    #[default]
    General,
    Rules,
    Controls,
    Skins,
    Characters,
    Music,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::General,
        SettingsTab::Rules,
        SettingsTab::Controls,
        SettingsTab::Skins,
        SettingsTab::Characters,
        SettingsTab::Music,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "settings-general",
            SettingsTab::Rules => "settings-rules",
            SettingsTab::Controls => "settings-controls",
            SettingsTab::Skins => "settings-skins",
            SettingsTab::Characters => "settings-characters",
            SettingsTab::Music => "settings-music",
        }
    }
}

/// A Settings tab in the tab strip.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsTabButton(pub SettingsTab);

/// Holds the active Settings tab's content.
#[derive(Component, Debug, Clone, Copy)]
pub struct SettingsPage;

impl Section {
    fn icon(self) -> Icon {
        match self {
            Section::Play => Icon::Play,
            Section::Rooms => Icon::Chat,
            Section::Replays => Icon::Replays,
            Section::Offline => Icon::Offline,
            Section::Settings => Icon::Settings,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Section::Play => "nav-play",
            Section::Rooms => "nav-rooms",
            Section::Replays => "nav-replays",
            Section::Offline => "nav-offline",
            Section::Settings => "nav-settings",
        }
    }
}

pub(crate) fn spawn_shell(mut commands: Commands, icons: Res<Icons>) {
    let root = commands
        .spawn((
            ShellRoot,
            TabGroup::new(0),
            DespawnOnExit(Screen::Shell),
            Node {
                width: percent(100),
                height: percent(100),
                // A UI root otherwise grows to its content: a tall screen
                // would stretch the shell past the window instead of
                // scrolling in its panel.
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(APP_BG),
        ))
        .id();

    // Top bar: brand, server, game tabs, name · rating, gear, version.
    let bar = commands
        .spawn((
            ChildOf(root),
            TopBar,
            Node {
                height: px(TOP_BAR_HEIGHT),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                column_gap: px(16),
                padding: UiRect::horizontal(px(14)),
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BackgroundColor(BAR_BG),
            BorderColor::all(BAR_BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(bar),
        Tr::new("brand"),
        theme::font_weight(BODY, BOLD),
        TextColor(ACCENT_TEXT),
    ));
    commands.spawn((
        ChildOf(bar),
        ServerStatus,
        Node {
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        children![
            (
                StatusDot,
                Node {
                    width: px(8),
                    height: px(8),
                    margin: UiRect::right(px(6)),
                    border_radius: BorderRadius::all(percent(50)),
                    ..default()
                },
                BackgroundColor(MUTED),
            ),
            (
                ServerName,
                Text::default(),
                theme::font(BODY),
                TextColor(TEXT)
            ),
        ],
    ));
    commands.spawn((
        ChildOf(bar),
        GameTabsSlot,
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            align_self: AlignSelf::Stretch,
            align_items: AlignItems::FlexEnd,
            column_gap: px(4),
            padding: UiRect::top(px(6)),
            overflow: Overflow::clip(),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(bar),
        PlayerLabel,
        Text::default(),
        theme::font(BODY),
        TextColor(TEXT),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));
    commands
        .spawn((
            ChildOf(bar),
            SettingsShortcut,
            Button,
            ButtonStyle::Bare,
            Hovered::default(),
            Node {
                width: px(16),
                height: px(16),
                flex_shrink: 0.0,
                ..default()
            },
            ImageNode::new(icons.get(Icon::Settings)).with_color(TEXT.with_alpha(DIM)),
        ))
        .observe(open_section(Section::Settings));
    commands.spawn((
        ChildOf(bar),
        VersionText,
        Text::new(format!("v{}", puyovs_core::VERSION)),
        theme::font(SMALL),
        TextColor(MUTED),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(root),
        StripSlot,
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..default()
        },
    ));

    // Body: rail | main | dock.
    let body = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
        ))
        .id();
    let rail = commands
        .spawn((
            ChildOf(body),
            NavRail,
            Node {
                width: px(RAIL_WIDTH),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4),
                padding: UiRect::top(px(10)),
                border: UiRect::right(px(1)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(BAR_BG),
            BorderColor::all(BAR_BORDER),
        ))
        .id();
    for section in Section::ALL {
        commands
            .spawn((
                ChildOf(rail),
                RailItem(section),
                Button,
                ButtonStyle::Bare,
                Hovered::default(),
                Node {
                    width: px(RAIL_ITEM_WIDTH),
                    padding: UiRect::vertical(px(8)),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(RAIL_ITEM_RADIUS)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                children![
                    (
                        ImageNode::new(icons.get(section.icon())),
                        Node {
                            width: px(RAIL_ICON),
                            height: px(RAIL_ICON),
                            // The prototype's 20px icon glyph sits in a 27px line.
                            margin: UiRect::vertical(px(3.5)),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ),
                    (
                        Tr::new(section.label()),
                        theme::font(RAIL_LABEL),
                        bevy::text::LineHeight::Px(14.0),
                        TextColor(TEXT),
                        Pickable::IGNORE,
                    ),
                ],
            ))
            .observe(open_section(section));
    }
    commands.spawn((
        ChildOf(body),
        MainPanel,
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(MAIN_PADDING.1), px(MAIN_PADDING.0)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollArea,
    ));
    commands.spawn((
        ChildOf(body),
        DockSlot,
        Node {
            width: vw(DOCK_WIDTH_VW),
            min_width: px(DOCK_MIN_WIDTH),
            max_width: px(DOCK_MAX_WIDTH),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            border: UiRect::left(px(1)),
            ..default()
        },
        BackgroundColor(DOCK_BG),
        BorderColor::all(BAR_BORDER),
    ));
}

fn open_section(section: Section) -> impl Fn(On<Activate>, ResMut<NextState<Section>>) {
    move |_: On<Activate>, mut next: ResMut<NextState<Section>>| {
        next.set(section);
    }
}

/// Lights the active section's rail item.
fn light_rail(
    section: Res<State<Section>>,
    mut items: Query<(&RailItem, &mut BackgroundColor, &Children)>,
    added: Query<(), Added<RailItem>>,
    mut images: Query<&mut ImageNode>,
    mut labels: Query<&mut TextColor>,
) {
    if !section.is_changed() && added.is_empty() {
        return;
    }
    for (item, mut fill, children) in &mut items {
        let on = item.0 == *section.get();
        fill.0 = if on { SELECTED_BG } else { Color::NONE };
        let color = if on {
            ACCENT_TEXT
        } else {
            TEXT.with_alpha(DIM)
        };
        for child in children {
            if let Ok(mut image) = images.get_mut(*child) {
                image.color = color;
            }
            if let Ok(mut label) = labels.get_mut(*child) {
                label.0 = color;
            }
        }
    }
}

type ServerNameOnly = (With<ServerName>, Without<PlayerLabel>);

/// Shows the server, the connection and the player in the top bar.
fn show_session(
    session: Option<Res<Session>>,
    mut dots: Query<&mut BackgroundColor, With<StatusDot>>,
    mut names: Query<(Entity, &mut Text), ServerNameOnly>,
    mut players: Query<(Entity, &mut Text, &mut Node), With<PlayerLabel>>,
    added: Query<(), Added<PlayerLabel>>,
    mut commands: Commands,
) {
    let Some(session) = session else {
        return;
    };
    if !session.is_changed() && added.is_empty() {
        return;
    }
    let online = matches!(*session, Session::Online { .. });
    for mut dot in &mut dots {
        dot.0 = if online { ONLINE } else { MUTED };
    }
    for (entity, mut text) in &mut names {
        match &*session {
            Session::Online { server, .. } => {
                commands.entity(entity).remove::<Tr>();
                text.0 = server.clone();
            }
            Session::Offline => {
                commands.entity(entity).insert(Tr::new("top-offline"));
            }
        }
    }
    for (entity, mut text, mut node) in &mut players {
        match &*session {
            Session::Online {
                name,
                rating: Some(rating),
                ..
            } => {
                commands.entity(entity).insert(
                    Tr::new("top-player-rated")
                        .arg("name", name.as_str())
                        .arg("rating", rating.as_str()),
                );
                node.display = Display::Flex;
            }
            Session::Online { name, .. } => {
                commands.entity(entity).remove::<Tr>();
                text.0 = name.clone();
                node.display = Display::Flex;
            }
            Session::Offline => {
                commands.entity(entity).remove::<Tr>();
                text.0.clear();
                node.display = Display::None;
            }
        }
    }
}

/// A screen opens at the top of the panel, not where the last one was left.
fn open_at_the_top(mut panels: Query<&mut ScrollPosition, With<MainPanel>>) {
    for mut scroll in &mut panels {
        scroll.0 = Vec2::ZERO;
    }
}

/// Tighter panel padding in narrow windows.
fn fit_padding(
    windows: Query<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    added: Query<(), Added<MainPanel>>,
    all_windows: Query<&Window, With<PrimaryWindow>>,
    mut panels: Query<&mut Node, With<MainPanel>>,
) {
    if windows.is_empty() && added.is_empty() {
        return;
    }
    let Ok(window) = all_windows.single() else {
        return;
    };
    let padding = if window.width() < NARROW_WINDOW {
        UiRect::all(px(MAIN_PADDING_NARROW))
    } else {
        UiRect::axes(px(MAIN_PADDING.1), px(MAIN_PADDING.0))
    };
    for mut node in &mut panels {
        if node.padding != padding {
            node.padding = padding;
        }
    }
}

fn spawn_settings(mut commands: Commands, panel: Single<Entity, With<MainPanel>>) {
    let strip = commands
        .spawn((
            ChildOf(*panel),
            DespawnOnExit(Section::Settings),
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(2),
                margin: UiRect::bottom(px(14)),
                border: UiRect::bottom(px(1)),
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(CARD_BORDER),
        ))
        .id();
    for tab in SettingsTab::ALL {
        commands
            .spawn((
                ChildOf(strip),
                SettingsTabButton(tab),
                Button,
                ButtonStyle::Bare,
                Hovered::default(),
                Node {
                    padding: UiRect::axes(px(14), px(8)),
                    margin: UiRect::bottom(px(-1)),
                    border: UiRect::bottom(px(2)),
                    ..default()
                },
                BorderColor::all(Color::NONE),
                children![(
                    Tr::new(tab.label()),
                    theme::font(BODY),
                    TextColor(MUTED),
                    Pickable::IGNORE
                )],
            ))
            .observe(
                move |_: On<Activate>, mut next: ResMut<NextState<SettingsTab>>| {
                    next.set(tab);
                },
            );
    }
    commands.spawn((
        ChildOf(*panel),
        SettingsPage,
        DespawnOnExit(Section::Settings),
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
    ));
}

/// Underlines the active Settings tab.
fn light_settings_tab(
    tab: Res<State<SettingsTab>>,
    mut tabs: Query<(&SettingsTabButton, &mut BorderColor, &Children)>,
    added: Query<(), Added<SettingsTabButton>>,
    mut labels: Query<&mut TextColor>,
) {
    if !tab.is_changed() && added.is_empty() {
        return;
    }
    for (button, mut border, children) in &mut tabs {
        let on = button.0 == *tab.get();
        *border = BorderColor::all(if on { ACCENT_TEXT } else { Color::NONE });
        for child in children {
            if let Ok(mut label) = labels.get_mut(*child) {
                label.0 = if on { TEXT } else { MUTED };
            }
        }
    }
}

pub(crate) struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        app.add_sub_state::<SettingsTab>()
            .add_systems(OnEnter(Screen::Shell), spawn_shell)
            .add_systems(OnEnter(Section::Settings), spawn_settings)
            .add_systems(
                Update,
                (
                    light_rail.run_if(in_state(Screen::Shell)),
                    show_session.run_if(in_state(Screen::Shell)),
                    fit_padding,
                    light_settings_tab.run_if(in_state(Section::Settings)),
                ),
            )
            // One per state that changes which screen the panel shows.
            .add_systems(
                Update,
                (
                    open_at_the_top.run_if(state_changed::<Section>),
                    open_at_the_top.run_if(state_changed::<SettingsTab>),
                    open_at_the_top.run_if(state_changed::<PlayPage>),
                    open_at_the_top.run_if(state_changed::<OfflineView>),
                ),
            );
    }
}
