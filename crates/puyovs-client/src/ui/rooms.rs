//! The Rooms screen (prototype `S.rooms`, screenshot 09): the server's
//! chatrooms, each with its description, member count and Join (or
//! "Joined"), and "Create chatroom".
//!
//! The server lists chatrooms by name and description only, so the member
//! count is known only for chatrooms this client is in.
//!
//! Rows follow the panel's width like the prototype's container queries: on
//! a panel of 520px or less the description moves under the name, and at
//! 380px or less the button sits by the name with the count under it.

use super::shell::{DockSlot, MainPanel};
use super::theme::{self, *};
use super::widgets::{ButtonStyle, FieldLook, button, text_field_look};
use crate::chat::{Chat, ChatRequest, ChatSystems, ListedChatroom};
use crate::i18n::Tr;
use crate::session::Section;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::{FocusedInput, InputFocus};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, LetterSpacing};
use bevy::ui::IgnoreScroll;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::PrimaryWindow;
use puyovs_net::version::LOBBY;

/// The list of chatrooms.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatroomList;

/// A chatroom's row, by wire name.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ChatroomRow(pub String);

/// A row's Join / Joined button.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct JoinChatroomButton(pub String);

/// "Create chatroom".
#[derive(Component, Debug, Clone, Copy)]
pub struct CreateChatroomButton;

/// The create-chatroom dialog over the panel.
#[derive(Component, Debug, Clone, Copy)]
pub struct CreateChatroomDialog;

#[derive(Component, Debug, Clone, Copy)]
pub struct ChatroomNameInput;

#[derive(Component, Debug, Clone, Copy)]
pub struct ChatroomDescriptionInput;

/// The dialog's buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateDialogButton {
    Create,
    Cancel,
}

/// The cells of a row, placed by [`fit_rows`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Name,
    Description,
    Count,
    Button,
}

/// How wide the main panel's content is, after the prototype's container
/// query steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PanelWidth {
    /// 380px or less.
    Narrow,
    /// 520px or less.
    Medium,
    Wide,
}

impl PanelWidth {
    /// The step for a content width in logical px.
    pub fn of(width: f32) -> Self {
        if width <= 380.0 {
            PanelWidth::Narrow
        } else if width <= 520.0 {
            PanelWidth::Medium
        } else {
            PanelWidth::Wide
        }
    }
}

/// The main panel's content width: the window less the rail, the dock and
/// the panel's padding (the prototype's `@container` width).
pub fn panel_content_width(window_width: f32, dock_shown: bool, dock_collapsed: bool) -> f32 {
    let dock = if !dock_shown {
        0.0
    } else if dock_collapsed {
        DOCK_COLLAPSED_WIDTH
    } else {
        (window_width * DOCK_WIDTH_VW / 100.0).clamp(DOCK_MIN_WIDTH, DOCK_MAX_WIDTH)
    };
    let padding = if window_width < NARROW_WINDOW {
        2.0 * MAIN_PADDING_NARROW
    } else {
        2.0 * MAIN_PADDING.1
    };
    window_width - RAIL_WIDTH - dock - padding
}

/// The current [`PanelWidth`], from the window and the dock.
pub(crate) fn current_panel_width(
    windows: &Query<&Window, With<PrimaryWindow>>,
    slots: &Query<&Node, With<DockSlot>>,
) -> PanelWidth {
    let Ok(window) = windows.single() else {
        return PanelWidth::Wide;
    };
    let (shown, collapsed) = slots.single().map_or((false, false), |n| {
        (
            n.display != Display::None,
            n.width == px(DOCK_COLLAPSED_WIDTH),
        )
    });
    PanelWidth::of(panel_content_width(window.width(), shown, collapsed))
}

/// A section heading (`h2`): 13px, bold, uppercase (in the string), muted,
/// letter-spaced 1px.
pub(crate) fn heading(tr: Tr) -> impl Bundle {
    (
        tr,
        theme::font_weight(HEADING, STRONG),
        LetterSpacing::Px(1.0),
        TextColor(MUTED),
    )
}

/// A small button (`.btn.sm`): 3px 9px padding, 12px text.
pub(crate) fn small_button(style: ButtonStyle, label: Tr) -> impl Bundle {
    (
        Button,
        bevy::input_focus::tab_navigation::TabIndex(0),
        style,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(9), px(3)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(BUTTON_RADIUS)),
            ..default()
        },
        BackgroundColor(match style {
            ButtonStyle::Primary => ACCENT,
            _ => CARD_BORDER,
        }),
        children![(
            label,
            theme::font(SMALL),
            bevy::text::LineHeight::Px(16.0),
            TextColor(WHITE),
            Pickable::IGNORE
        )],
    )
}

fn spawn_rooms(mut commands: Commands, panel: Single<Entity, With<MainPanel>>) {
    let panel = *panel;
    let row = commands
        .spawn((
            ChildOf(panel),
            DespawnOnExit(Section::Rooms),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                row_gap: px(6),
                column_gap: px(10),
                min_height: px(30),
                margin: UiRect::new(px(0), px(0), px(2), px(8)),
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .id();
    commands.spawn((ChildOf(row), heading(Tr::new("rooms-heading"))));
    commands
        .spawn((
            ChildOf(row),
            CreateChatroomButton,
            button(ButtonStyle::Ghost, Tr::new("rooms-create")),
        ))
        .observe(open_create_dialog);
    commands.spawn((
        ChildOf(panel),
        DespawnOnExit(Section::Rooms),
        ChatroomList,
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// A row as drawn: wire name, description, joined, member count.
type RowLook = (String, String, bool, Option<usize>);

/// Rebuilds the list when the chatrooms or this client's membership change.
fn show_chatrooms(
    chat: Res<Chat>,
    lists: Query<Entity, With<ChatroomList>>,
    added: Query<(), Added<ChatroomList>>,
    mut shown: Local<Vec<RowLook>>,
    mut commands: Commands,
) {
    let Ok(list) = lists.single() else {
        return;
    };
    let looks: Vec<RowLook> = chat
        .listed()
        .into_iter()
        .map(|c: &ListedChatroom| {
            let room = chat.room(&c.channel);
            (
                c.channel.clone(),
                c.description.clone(),
                room.is_some(),
                room.map(|r| r.members.len()),
            )
        })
        .collect();
    if *shown == looks && added.is_empty() {
        return;
    }
    commands.entity(list).despawn_children();
    for (channel, description, joined, count) in &looks {
        let name = crate::chat::chatroom_name(channel);
        let row = commands
            .spawn((
                ChildOf(list),
                ChatroomRow(channel.clone()),
                Node {
                    display: Display::Grid,
                    align_items: AlignItems::Center,
                    row_gap: px(2),
                    column_gap: px(12),
                    padding: UiRect::axes(px(10), px(8)),
                    border: UiRect::bottom(px(1)),
                    ..default()
                },
                BorderColor::all(ROW_BORDER),
            ))
            .id();
        let label = if name == LOBBY {
            commands
                .spawn((ChildOf(row), Tr::new("chat-tab-lobby")))
                .id()
        } else {
            commands
                .spawn((ChildOf(row), Text::new(format!("#{name}"))))
                .id()
        };
        commands.entity(label).insert((
            Cell::Name,
            theme::font_weight(BODY, STRONG),
            TextColor(TEXT),
            TextLayout::no_wrap(),
            Node {
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(row),
            Cell::Description,
            Text::new(description.clone()),
            theme::font(BODY),
            TextColor(MUTED),
            TextLayout::no_wrap(),
            Node {
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(row),
            Cell::Count,
            Text::new(count.map(|c| c.to_string()).unwrap_or_default()),
            theme::font(BODY),
            TextColor(MUTED),
            TextLayout::justify(Justify::Right),
        ));
        let (style, label) = if *joined {
            (ButtonStyle::Ghost, "rooms-joined")
        } else {
            (ButtonStyle::Primary, "rooms-join")
        };
        let channel = channel.clone();
        let mut join = commands.spawn((
            ChildOf(row),
            Cell::Button,
            JoinChatroomButton(channel.clone()),
            small_button(style, Tr::new(label)),
        ));
        join.observe(
            move |_: On<Activate>,
                  mut requests: MessageWriter<ChatRequest>,
                  mut dock: ResMut<super::dock::Dock>| {
                requests.write(ChatRequest::Join(channel.clone()));
                dock.view = super::dock::DockView::Messages;
            },
        );
    }
    *shown = looks;
}

type RowsOnly = (With<ChatroomRow>, Without<Cell>, Without<DockSlot>);
type CellsOnly = (Without<ChatroomRow>, Without<DockSlot>);
type DialogFields = Or<(With<ChatroomNameInput>, With<ChatroomDescriptionInput>)>;

/// Places each row's cells for the panel's width.
fn fit_rows(
    windows: Query<&Window, With<PrimaryWindow>>,
    slots: Query<&Node, With<DockSlot>>,
    mut rows: Query<(&mut Node, &Children), RowsOnly>,
    mut cells: Query<(&Cell, &mut Node, &mut TextFont), CellsOnly>,
) {
    let width = current_panel_width(&windows, &slots);
    let fr = || {
        GridTrack::minmax(
            MinTrackSizingFunction::Px(0.0),
            MaxTrackSizingFunction::Fraction(1.0),
        )
    };
    for (mut row, children) in &mut rows {
        let columns = match width {
            PanelWidth::Wide => vec![
                GridTrack::minmax(
                    MinTrackSizingFunction::Px(90.0),
                    MaxTrackSizingFunction::Px(160.0),
                ),
                fr(),
                GridTrack::px(44.0),
                GridTrack::px(72.0),
            ],
            PanelWidth::Medium => vec![fr(), GridTrack::px(44.0), GridTrack::px(72.0)],
            PanelWidth::Narrow => vec![fr(), GridTrack::px(64.0)],
        };
        if row.grid_template_columns != columns {
            row.grid_template_columns = columns;
        }
        for child in children.iter() {
            let Ok((cell, mut node, mut font)) = cells.get_mut(child) else {
                continue;
            };
            // (row, column, row span, column span)
            let (r, c, rs, cs) = match (width, cell) {
                (PanelWidth::Wide, Cell::Name) => (1, 1, 1, 1),
                (PanelWidth::Wide, Cell::Description) => (1, 2, 1, 1),
                (PanelWidth::Wide, Cell::Count) => (1, 3, 1, 1),
                (PanelWidth::Wide, Cell::Button) => (1, 4, 1, 1),
                (PanelWidth::Medium, Cell::Name) => (1, 1, 1, 1),
                (PanelWidth::Medium, Cell::Count) => (1, 2, 1, 1),
                (PanelWidth::Medium, Cell::Button) => (1, 3, 2, 1),
                (PanelWidth::Medium, Cell::Description) => (2, 1, 1, 2),
                (PanelWidth::Narrow, Cell::Name) => (1, 1, 1, 1),
                (PanelWidth::Narrow, Cell::Button) => (1, 2, 1, 1),
                (PanelWidth::Narrow, Cell::Description) => (2, 1, 1, 1),
                (PanelWidth::Narrow, Cell::Count) => (2, 2, 1, 1),
            };
            let row_place = GridPlacement::start_span(r, rs);
            let column_place = GridPlacement::start_span(c, cs);
            if node.grid_row != row_place {
                node.grid_row = row_place;
            }
            if node.grid_column != column_place {
                node.grid_column = column_place;
            }
            let size = match (width, cell) {
                (PanelWidth::Medium, Cell::Description) | (PanelWidth::Narrow, Cell::Count) => {
                    SMALL
                }
                _ => BODY,
            };
            if font.font_size != bevy::text::FontSize::Px(size) {
                font.font_size = bevy::text::FontSize::Px(size);
            }
        }
    }
}

/// Opens the create-chatroom dialog (not prototyped: it takes the review
/// rules dialog's modal look).
fn open_create_dialog(
    _: On<Activate>,
    panel: Single<Entity, With<MainPanel>>,
    open: Query<(), With<CreateChatroomDialog>>,
    mut commands: Commands,
) {
    if !open.is_empty() {
        return;
    }
    let shade = commands
        .spawn((
            ChildOf(*panel),
            CreateChatroomDialog,
            DespawnOnExit(Section::Rooms),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            // Over what the panel shows, however far it is scrolled.
            IgnoreScroll(BVec2::TRUE),
            GlobalZIndex(10),
            BackgroundColor(Color::BLACK.with_alpha(0.6)),
        ))
        .id();
    let card = commands
        .spawn((
            ChildOf(shade),
            Node {
                width: px(420),
                max_width: percent(100),
                margin: UiRect::horizontal(px(12)),
                flex_direction: FlexDirection::Column,
                row_gap: px(10),
                padding: UiRect::all(px(20)),
                border_radius: BorderRadius::all(px(LOGIN_CARD_RADIUS)),
                ..default()
            },
            BackgroundColor(CARD_BG),
        ))
        .id();
    commands.spawn((
        ChildOf(card),
        Tr::new("rooms-create-title"),
        theme::font_weight(16.0, STRONG),
        TextColor(TEXT),
    ));
    commands.spawn((
        ChildOf(card),
        text_field_look(
            FieldLook::Default,
            Tr::new("rooms-create-name"),
            "",
            ChatroomNameInput,
        ),
    ));
    commands.spawn((
        ChildOf(card),
        text_field_look(
            FieldLook::Default,
            Tr::new("rooms-create-description"),
            "",
            ChatroomDescriptionInput,
        ),
    ));
    let buttons = commands
        .spawn((
            ChildOf(card),
            Node {
                justify_content: JustifyContent::FlexEnd,
                column_gap: px(8),
                ..default()
            },
        ))
        .id();
    commands
        .spawn((
            ChildOf(buttons),
            CreateDialogButton::Cancel,
            button(ButtonStyle::Ghost, Tr::new("rooms-create-cancel")),
        ))
        .observe(close_create_dialog);
    commands
        .spawn((
            ChildOf(buttons),
            CreateDialogButton::Create,
            button(ButtonStyle::Primary, Tr::new("rooms-create-confirm")),
        ))
        .observe(confirm_create);
}

fn close_create_dialog(
    _: On<Activate>,
    dialogs: Query<Entity, With<CreateChatroomDialog>>,
    mut commands: Commands,
) {
    for dialog in &dialogs {
        commands.entity(dialog).despawn();
    }
}

fn confirm_create(
    _: On<Activate>,
    names: Query<&EditableText, With<ChatroomNameInput>>,
    descriptions: Query<&EditableText, With<ChatroomDescriptionInput>>,
    dialogs: Query<Entity, With<CreateChatroomDialog>>,
    mut requests: MessageWriter<ChatRequest>,
    mut commands: Commands,
) {
    let name = names
        .single()
        .map(|t| t.value().to_string())
        .unwrap_or_default();
    if name.trim().is_empty() {
        return;
    }
    let description = descriptions
        .single()
        .map(|t| t.value().to_string())
        .unwrap_or_default();
    requests.write(ChatRequest::Create { name, description });
    for dialog in &dialogs {
        commands.entity(dialog).despawn();
    }
}

/// Enter in the dialog's fields creates the chatroom.
fn create_on_enter(
    input: On<FocusedInput<KeyboardInput>>,
    fields: Query<(), DialogFields>,
    buttons: Query<(Entity, &CreateDialogButton)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if !super::dock::is_enter_press(&input.input) || !fields.contains(input.focused_entity) {
        return;
    }
    if let Some((entity, _)) = buttons
        .iter()
        .find(|(_, b)| **b == CreateDialogButton::Create)
    {
        focus.clear();
        commands.trigger(Activate { entity });
    }
}

pub(crate) struct RoomsPlugin;

impl Plugin for RoomsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(create_on_enter)
            .add_systems(OnEnter(Section::Rooms), spawn_rooms)
            .add_systems(
                Update,
                (show_chatrooms, fit_rows)
                    .chain()
                    .after(ChatSystems)
                    .run_if(in_state(Section::Rooms)),
            );
    }
}
