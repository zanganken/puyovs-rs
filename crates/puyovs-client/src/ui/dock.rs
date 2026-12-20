//! The chat dock on the right of the shell (prototype `dockFull` and `dock`,
//! screenshots 04, 06, 07, 17), filling [`DockSlot`].
//!
//! From top to bottom: the tab row (chatrooms, private conversations, "+"
//! to browse chatrooms, then [`DockHeaderSlot`] and the collapse button),
//! the Messages | Users switch, the messages or the Users list,
//! [`ChatNoticeSlot`], the members footer, [`ChatroomOptionsSlot`] and the
//! message input. Collapsed, the dock is a 40px strip with the unread badge,
//! or an amber "!" while [`Dock::challenge_pending`] is set.
//!
//! An offline session has no chat, so the dock is hidden.

use super::icons::{Icon, Icons};
use super::play::OpenFindPlayer;
use super::rooms::small_button;
use super::shell::DockSlot;
use super::theme::{self, *};
use super::widgets::{
    ButtonStyle, FieldLook, Placeholder, TextField, set_field_text, text_field_look,
};
use crate::chat::{Chat, ChatLine, ChatRequest, ChatSystems, ChatTab, Member, chatroom_name};
use crate::i18n::Tr;
use crate::session::{Screen, Section, Session};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::FocusedInput;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, LetterSpacing, LineHeight};
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::{Activate, Button};
use puyovs_net::version::LOBBY;

/// What the dock's body shows for the active tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockView {
    #[default]
    Messages,
    Users,
}

/// The dock's own state.
#[derive(Resource, Debug, Clone, Default)]
pub struct Dock {
    /// Collapsed to the 40px strip.
    pub collapsed: bool,
    pub view: DockView,
    /// A challenge waits for an answer: the collapsed strip shows an amber
    /// "!" instead of the unread count. Set by the challenge flow (#58).
    pub challenge_pending: bool,
}

/// The expanded dock.
#[derive(Component, Debug, Clone, Copy)]
pub struct DockPanel;

/// The collapsed strip. Activating it expands the dock.
#[derive(Component, Debug, Clone, Copy)]
pub struct CollapsedDock;

/// The badge on the collapsed strip: the unread count, or "!".
#[derive(Component, Debug, Clone, Copy)]
pub struct UnreadBadge;

/// "»": collapses the dock.
#[derive(Component, Debug, Clone, Copy)]
pub struct CollapseButton;

/// The row of tabs.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatTabs;

/// A tab in the tab row.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ChatTabButton(pub ChatTab);

/// The "×" that leaves a chatroom or closes a conversation.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct CloseTabButton(pub ChatTab);

/// "+": opens the Rooms screen to join a chatroom.
#[derive(Component, Debug, Clone, Copy)]
pub struct AddChatroomButton;

/// Slot in the tab row, before the collapse button, for dock-wide toggles
/// (#58: the global Autoreject toggle).
#[derive(Component, Debug, Clone, Copy)]
pub struct DockHeaderSlot;

/// Messages | Users.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockViewButton(pub DockView);

/// The Users tab's member count.
#[derive(Component, Debug, Clone, Copy)]
struct MemberCount;

/// The active tab's lines, one child per line.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatMessages;

/// The Users tab's body.
#[derive(Component, Debug, Clone, Copy)]
pub struct UsersPanel;

/// The Users tab's filter box.
#[derive(Component, Debug, Clone, Copy)]
pub struct UsersFilter;

/// The Users list: a group header and one [`UserRow`] per member.
#[derive(Component, Debug, Clone, Copy)]
pub struct UserList;

/// A member's row in the Users list.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct UserRow(pub String);

/// "PM" on a member's row (shown on hover).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct PmButton(pub String);

/// A row's rating, hidden on hover.
#[derive(Component, Debug, Clone, Copy)]
struct RowRating;

/// "No user matches." under a filter that hides everyone.
#[derive(Component, Debug, Clone, Copy)]
pub struct NoUserMatches;

/// "Find player" in the Users list's header: opens the Find player page.
#[derive(Component, Debug, Clone, Copy)]
pub struct FindPlayerButton;

/// "Search the server" by "No user matches.": searches for the filter's
/// text on the Find player page.
#[derive(Component, Debug, Clone, Copy)]
pub struct SearchServerButton;

/// Slot under the messages for inline notices (#58: an incoming challenge).
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatNoticeSlot;

/// The footer line: who's here. Activating it opens the Users tab.
#[derive(Component, Debug, Clone, Copy)]
pub struct UsersFooter;

/// Slot between the footer and the input for the active chatroom's own
/// options (#58: the per-chatroom Autoreject toggle). Its content is for
/// the tab in [`Chat::active`].
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatroomOptionsSlot;

/// The message input.
#[derive(Component, Debug, Clone, Copy)]
pub struct ChatInput;

/// The tab label of `tab`.
fn tab_label(tab: &ChatTab) -> TabLabel {
    match tab {
        ChatTab::Room(channel) if chatroom_name(channel) == LOBBY => {
            TabLabel::Ui(Tr::new("chat-tab-lobby"))
        }
        ChatTab::Room(channel) => TabLabel::Plain(format!("#{}", chatroom_name(channel))),
        ChatTab::Pm(name) => TabLabel::Ui(Tr::new("chat-tab-pm").arg("name", name.as_str())),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum TabLabel {
    Ui(Tr),
    Plain(String),
}

impl TabLabel {
    fn spawn(self, parent: &mut ChildSpawnerCommands, font: TextFont, color: Color) {
        match self {
            TabLabel::Ui(tr) => parent.spawn((tr, font, TextColor(color), Pickable::IGNORE)),
            TabLabel::Plain(s) => {
                parent.spawn((Text::new(s), font, TextColor(color), Pickable::IGNORE))
            }
        };
    }
}

pub(crate) fn spawn_dock(
    mut commands: Commands,
    slot: Single<Entity, With<DockSlot>>,
    icons: Res<Icons>,
) {
    let slot = *slot;
    let panel = commands
        .spawn((
            ChildOf(slot),
            DockPanel,
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();

    // Tab row.
    let header = commands
        .spawn((
            ChildOf(panel),
            Node {
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BorderColor::all(BAR_BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(header),
        ChatTabs,
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(header),
        DockHeaderSlot,
        Node {
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
    ));
    commands
        .spawn((
            ChildOf(header),
            CollapseButton,
            Button,
            ButtonStyle::Bare,
            Hovered::default(),
            Node {
                padding: UiRect::axes(px(12), px(6)),
                flex_shrink: 0.0,
                ..default()
            },
            children![(
                Text::new("»"),
                theme::font(16.0),
                TextColor(MUTED),
                Pickable::IGNORE
            )],
        ))
        .observe(|_: On<Activate>, mut dock: ResMut<Dock>| dock.collapsed = true);

    // Messages | Users.
    let views = commands
        .spawn((
            ChildOf(panel),
            Node {
                column_gap: px(4),
                padding: UiRect::axes(px(8), px(6)),
                flex_shrink: 0.0,
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BorderColor::all(BAR_BORDER),
        ))
        .id();
    for view in [DockView::Messages, DockView::Users] {
        let button = commands
            .spawn((
                ChildOf(views),
                DockViewButton(view),
                Button,
                ButtonStyle::Bare,
                Hovered::default(),
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Baseline,
                    padding: UiRect::vertical(px(4)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .observe(move |_: On<Activate>, mut dock: ResMut<Dock>| dock.view = view)
            .id();
        let label = match view {
            DockView::Messages => "chat-view-messages",
            DockView::Users => "chat-view-users",
        };
        commands.spawn((
            ChildOf(button),
            Tr::new(label),
            theme::font(SMALL),
            TextColor(MUTED),
            Pickable::IGNORE,
        ));
        if view == DockView::Users {
            commands.spawn((
                ChildOf(button),
                MemberCount,
                Text::default(),
                theme::font(TINY),
                TextColor(MUTED.with_alpha(0.7)),
                Node {
                    margin: UiRect::left(px(5)),
                    ..default()
                },
                Pickable::IGNORE,
            ));
        }
    }

    // Messages.
    commands.spawn((
        ChildOf(panel),
        ChatMessages,
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            padding: UiRect::axes(px(12), px(10)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollPosition::default(),
    ));

    // Users.
    let users = commands
        .spawn((
            ChildOf(panel),
            UsersPanel,
            Node {
                display: Display::None,
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::vertical(px(6)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(users),
        text_field_look(
            FieldLook::Filter,
            Tr::new("chat-users-filter"),
            "",
            UsersFilter,
        ),
    ));
    commands.spawn((
        ChildOf(users),
        UserList,
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
    ));
    commands
        .spawn((
            ChildOf(users),
            NoUserMatches,
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(8),
                row_gap: px(4),
                padding: UiRect::axes(px(12), px(8)),
                ..default()
            },
        ))
        .with_children(|line| {
            line.spawn((
                Tr::new("chat-users-none"),
                theme::font(SMALL),
                TextColor(MUTED),
            ));
            line.spawn((
                SearchServerButton,
                small_button(ButtonStyle::Ghost, Tr::new("chat-users-search")),
            ))
            .observe(
                |_: On<Activate>,
                 filters: Query<&EditableText, With<UsersFilter>>,
                 mut open: MessageWriter<OpenFindPlayer>| {
                    let query = filters
                        .single()
                        .map(|t| t.value().to_string())
                        .unwrap_or_default();
                    open.write(OpenFindPlayer(query));
                },
            );
        });

    commands.spawn((
        ChildOf(panel),
        ChatNoticeSlot,
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..default()
        },
    ));

    // Footer.
    commands
        .spawn((
            ChildOf(panel),
            UsersFooter,
            Button,
            ButtonStyle::Bare,
            Hovered::default(),
            Node {
                flex_shrink: 0.0,
                max_height: px(120),
                padding: UiRect::axes(px(12), px(8)),
                border: UiRect::top(px(1)),
                overflow: Overflow::clip(),
                ..default()
            },
            BorderColor::all(BAR_BORDER),
            children![(
                Text::default(),
                theme::font(SMALL),
                TextColor(MUTED),
                Pickable::IGNORE
            )],
        ))
        .observe(|_: On<Activate>, mut dock: ResMut<Dock>| dock.view = DockView::Users);

    commands.spawn((
        ChildOf(panel),
        ChatroomOptionsSlot,
        Node {
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: px(8),
            padding: UiRect::horizontal(px(12)),
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(panel),
        Node {
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            ..default()
        },
        children![text_field_look(
            FieldLook::Chat,
            Tr::new("chat-input-lobby"),
            "",
            ChatInput,
        )],
    ));

    // Collapsed strip.
    commands
        .spawn((
            ChildOf(slot),
            CollapsedDock,
            Button,
            TabIndex(0),
            Hovered::default(),
            Node {
                display: Display::None,
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(10),
                padding: UiRect::top(px(4)),
                ..default()
            },
            children![
                (
                    Text::new("«"),
                    theme::font(16.0),
                    TextColor(MUTED),
                    Node {
                        padding: UiRect::vertical(px(6)),
                        ..default()
                    },
                    Pickable::IGNORE,
                ),
                (
                    ImageNode::new(icons.get(Icon::Chat)).with_color(TEXT),
                    Node {
                        width: px(16),
                        height: px(16),
                        ..default()
                    },
                    Pickable::IGNORE,
                ),
                (
                    UnreadBadge,
                    Text::default(),
                    theme::font_weight(TINY, STRONG),
                    TextColor(WHITE),
                    TextLayout::justify(Justify::Center),
                    Node {
                        display: Display::None,
                        min_width: px(18),
                        padding: UiRect::axes(px(5), px(1)),
                        border_radius: BorderRadius::all(px(9)),
                        ..default()
                    },
                    BackgroundColor(ACCENT),
                    Pickable::IGNORE,
                ),
            ],
        ))
        .observe(|_: On<Activate>, mut dock: ResMut<Dock>| dock.collapsed = false);
}

/// Whether a key event is Enter going down: the Enter key, or a key whose
/// text is a line break (how BRP's `send_keys` and some layouts report it).
pub(crate) fn is_enter_press(key: &KeyboardInput) -> bool {
    key.state == ButtonState::Pressed
        && (key.logical_key == Key::Enter
            || matches!(key.key_code, KeyCode::Enter | KeyCode::NumpadEnter)
            || key.text.as_deref().is_some_and(|t| t == "\n" || t == "\r"))
}

/// Keeps the single-line chat input free of line breaks (the text field
/// inserts the "\n" some Enter presses carry).
fn strip_line_breaks(
    mut fields: Query<&mut EditableText, (With<ChatInput>, Changed<EditableText>)>,
) {
    for mut text in &mut fields {
        if text.is_composing() {
            continue;
        }
        let value = text.value().to_string();
        if value.contains(['\n', '\r']) {
            let one_line: String = value
                .split(['\n', '\r'])
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            set_field_text(&mut text, one_line.trim());
        }
    }
}

/// Sends the input's text on Enter.
fn send_on_enter(
    input: On<FocusedInput<KeyboardInput>>,
    mut fields: Query<&mut EditableText, With<ChatInput>>,
    mut requests: MessageWriter<ChatRequest>,
) {
    if !is_enter_press(&input.input) {
        return;
    }
    let Ok(mut text) = fields.get_mut(input.focused_entity) else {
        return;
    };
    if text.is_composing() {
        return;
    }
    let value = text.value().to_string();
    if value.trim().is_empty() {
        return;
    }
    requests.write(ChatRequest::Say(value));
    set_field_text(&mut text, "");
}

type StripOnly = (With<CollapsedDock>, Without<DockSlot>, Without<DockPanel>);
/// The tab whose lines are shown, how many, and the last one.
type ShownLines = (Option<ChatTab>, usize, Option<ChatLine>);
type HoveredRows = (With<UserRow>, Changed<Hovered>);

/// Shows or hides the dock and sets the slot's width.
fn show_dock(
    dock: Res<Dock>,
    session: Option<Res<Session>>,
    mut slots: Query<&mut Node, With<DockSlot>>,
    mut panels: Query<&mut Node, (With<DockPanel>, Without<DockSlot>)>,
    mut strips: Query<&mut Node, StripOnly>,
    added: Query<(), Added<DockPanel>>,
) {
    let session_changed = session.as_ref().is_some_and(|s| s.is_changed());
    if !dock.is_changed() && !session_changed && added.is_empty() {
        return;
    }
    let offline = !matches!(session.as_deref(), Some(Session::Online { .. }));
    for mut node in &mut slots {
        node.display = if offline {
            Display::None
        } else {
            Display::Flex
        };
        if dock.collapsed {
            node.width = px(DOCK_COLLAPSED_WIDTH);
            node.min_width = px(DOCK_COLLAPSED_WIDTH);
            node.max_width = px(DOCK_COLLAPSED_WIDTH);
        } else {
            node.width = vw(DOCK_WIDTH_VW);
            node.min_width = px(DOCK_MIN_WIDTH);
            node.max_width = px(DOCK_MAX_WIDTH);
        }
    }
    for mut node in &mut panels {
        node.display = if dock.collapsed {
            Display::None
        } else {
            Display::Flex
        };
    }
    for mut node in &mut strips {
        node.display = if dock.collapsed {
            Display::Flex
        } else {
            Display::None
        };
    }
}

/// The visible tab's messages are read.
fn mark_read(dock: Res<Dock>, mut chat: ResMut<Chat>) {
    if dock.collapsed || dock.view != DockView::Messages {
        return;
    }
    if let Some(tab) = chat.active().cloned()
        && chat.unread(&tab) > 0
    {
        chat.mark_read(&tab);
    }
}

/// The collapsed strip's badge.
fn show_badge(
    dock: Res<Dock>,
    chat: Res<Chat>,
    mut badges: Query<
        (&mut Text, &mut Node, &mut BackgroundColor, &mut TextColor),
        With<UnreadBadge>,
    >,
) {
    if !dock.is_changed() && !chat.is_changed() {
        return;
    }
    let unread = chat.total_unread();
    for (mut text, mut node, mut fill, mut color) in &mut badges {
        let (shown, label, bg, fg) = if dock.challenge_pending {
            (true, "!".to_owned(), AMBER, ON_AMBER)
        } else {
            (unread > 0, unread.to_string(), ACCENT, WHITE)
        };
        if text.0 != label {
            text.0 = label;
        }
        node.display = if shown { Display::Flex } else { Display::None };
        fill.set_if_neq(BackgroundColor(bg));
        color.set_if_neq(TextColor(fg));
    }
}

/// One tab as drawn: its label, whether it's active, its unread count.
type TabLook = (ChatTab, TabLabel, bool, u32);

/// Rebuilds the tab row when the tabs, the active one or their unread
/// counts change.
fn show_tabs(
    chat: Res<Chat>,
    rows: Query<Entity, With<ChatTabs>>,
    mut shown: Local<Option<Vec<TabLook>>>,
    mut commands: Commands,
) {
    let Ok(row) = rows.single() else {
        return;
    };
    let looks: Vec<TabLook> = chat
        .tabs()
        .into_iter()
        .map(|tab| {
            let active = chat.active() == Some(&tab);
            let unread = chat.unread(&tab);
            (tab.clone(), tab_label(&tab), active, unread)
        })
        .collect();
    if shown.as_ref() == Some(&looks) {
        return;
    }
    commands.entity(row).despawn_children();
    for (tab, label, active, unread) in looks.iter().cloned() {
        let closable = !matches!(&tab, ChatTab::Room(c) if chatroom_name(c) == LOBBY);
        let color = if active { TEXT } else { TEXT.with_alpha(DIM) };
        commands
            .spawn((
                ChildOf(row),
                ChatTabButton(tab.clone()),
                Button,
                ButtonStyle::Bare,
                Hovered::default(),
                Node {
                    flex_shrink: 0.0,
                    align_items: AlignItems::Center,
                    padding: UiRect::new(px(12), px(12), px(9), px(if active { 7 } else { 9 })),
                    border: UiRect::bottom(px(if active { 2 } else { 0 })),
                    ..default()
                },
                BorderColor::all(ACCENT_TEXT),
            ))
            .observe({
                let tab = tab.clone();
                move |_: On<Activate>, mut chat: ResMut<Chat>, mut dock: ResMut<Dock>| {
                    chat.set_active(tab.clone());
                    dock.view = DockView::Messages;
                }
            })
            .with_children(|parent| {
                label.spawn(parent, theme::font(SMALL), color);
                if unread > 0 && !active {
                    parent.spawn((
                        Text::new(unread.to_string()),
                        theme::font_weight(TINY, STRONG),
                        TextColor(ACCENT_TEXT),
                        Node {
                            margin: UiRect::left(px(5)),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ));
                }
                if closable {
                    let tab = tab.clone();
                    parent
                        .spawn((
                            CloseTabButton(tab.clone()),
                            Button,
                            ButtonStyle::Bare,
                            Hovered::default(),
                            Node {
                                margin: UiRect::left(px(6)),
                                ..default()
                            },
                            children![(
                                Text::new("×"),
                                theme::font(SMALL),
                                TextColor(MUTED),
                                Pickable::IGNORE
                            )],
                        ))
                        .observe(
                            move |_: On<Activate>, mut requests: MessageWriter<ChatRequest>| {
                                requests.write(ChatRequest::Close(tab.clone()));
                            },
                        );
                }
            });
    }
    commands
        .spawn((
            ChildOf(row),
            AddChatroomButton,
            Button,
            ButtonStyle::Bare,
            Hovered::default(),
            Node {
                flex_shrink: 0.0,
                padding: UiRect::axes(px(12), px(9)),
                ..default()
            },
            children![(
                Text::new("+"),
                theme::font(SMALL),
                TextColor(TEXT.with_alpha(DIM)),
                Pickable::IGNORE
            )],
        ))
        .observe(|_: On<Activate>, mut next: ResMut<NextState<Section>>| {
            next.set(Section::Rooms);
        });
    *shown = Some(looks);
}

/// One line of chat: a text node, with the sender's name and the message as
/// spans for a player's line.
fn spawn_line(commands: &mut Commands, list: Entity, line: &ChatLine) {
    match line {
        ChatLine::Said { from, text } => {
            commands.spawn((
                ChildOf(list),
                Text::default(),
                theme::font(CHAT),
                TextColor(TEXT),
                children![
                    (
                        TextSpan::new(from.clone()),
                        theme::font_weight(CHAT, STRONG),
                        TextColor(ACCENT_TEXT),
                    ),
                    (
                        TextSpan::new(format!(" {text}")),
                        theme::font(CHAT),
                        TextColor(TEXT),
                    ),
                ],
            ));
        }
        ChatLine::Notice(tr) => {
            commands.spawn((
                ChildOf(list),
                tr.clone(),
                theme::font(CHAT),
                TextColor(AMBER),
            ));
        }
        ChatLine::Server(text) => {
            commands.spawn((
                ChildOf(list),
                Text::new(text.clone()),
                theme::font(CHAT),
                TextColor(AMBER),
            ));
        }
    }
}

/// Keeps the message list in step with the active tab: rebuilt when the
/// tab changes, new lines appended, and scrolled to the newest line.
fn show_messages(
    chat: Res<Chat>,
    mut lists: Query<(Entity, &mut ScrollPosition), With<ChatMessages>>,
    mut shown: Local<Option<ShownLines>>,
    mut commands: Commands,
) {
    if !chat.is_changed() && shown.is_some() {
        return;
    }
    let Ok((list, mut scroll)) = lists.single_mut() else {
        return;
    };
    let active = chat.active().cloned();
    let lines = active.as_ref().map(|t| chat.lines(t)).unwrap_or(&[]);
    let last = lines.last().cloned();
    let (same_tab, count, shown_last) = match &*shown {
        Some((tab, count, last)) => (*tab == active, *count, last.clone()),
        None => (false, 0, None),
    };
    if same_tab && count == lines.len() && shown_last == last {
        return;
    }
    // New lines on the same tab are appended, unless old ones were dropped
    // (then the count stays put while the last line moves).
    let append = same_tab && lines.len() > count;
    if !append {
        commands.entity(list).despawn_children();
    }
    let from = if append { count } else { 0 };
    for line in &lines[from..] {
        spawn_line(&mut commands, list, line);
    }
    scroll.y = f32::MAX;
    *shown = Some((active, lines.len(), last));
}

/// Rebuilds the Users list when the members change, and applies the filter.
#[allow(clippy::too_many_arguments)]
fn show_users(
    chat: Res<Chat>,
    session: Option<Res<Session>>,
    lists: Query<Entity, With<UserList>>,
    filters: Query<&EditableText, With<UsersFilter>>,
    mut rows: Query<(&UserRow, &mut Node)>,
    mut nones: Query<&mut Node, (With<NoUserMatches>, Without<UserRow>)>,
    mut counts: Query<&mut Text, With<MemberCount>>,
    mut shown: Local<Option<(Vec<Member>, String)>>,
    mut commands: Commands,
) {
    let Ok(list) = lists.single() else {
        return;
    };
    let members = chat
        .active()
        .map(|t| sorted_members(chat.members(t), chat.me()))
        .unwrap_or_default();
    let filter = filters
        .single()
        .map(|t| t.value().to_string())
        .unwrap_or_default();
    let rebuild = shown.as_ref().map(|(m, _)| m) != Some(&members);
    let refilter = rebuild || shown.as_ref().map(|(_, f)| f) != Some(&filter);
    if rebuild {
        for mut count in &mut counts {
            count.0 = members.len().to_string();
        }
        commands.entity(list).despawn_children();
        let rating = match session.as_deref() {
            Some(Session::Online {
                rating: Some(r), ..
            }) => Some(r.clone()),
            _ => None,
        };
        let header = match chat.active() {
            Some(ChatTab::Pm(_)) => Tr::new("chat-users-pm").arg("count", members.len() as i64),
            _ => Tr::new("chat-users-online").arg("count", members.len() as i64),
        };
        let header_row = commands
            .spawn((
                ChildOf(list),
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::new(px(12), px(12), px(8), px(4)),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(header_row),
            header,
            theme::font_weight(TINY, STRONG),
            LetterSpacing::Px(0.66),
            TextColor(MUTED),
        ));
        commands
            .spawn((
                ChildOf(header_row),
                FindPlayerButton,
                Button,
                ButtonStyle::Bare,
                Hovered::default(),
                Node::default(),
                children![(
                    Tr::new("chat-users-find"),
                    theme::font(SMALL),
                    TextColor(MUTED),
                    Pickable::IGNORE
                )],
            ))
            .observe(|_: On<Activate>, mut open: MessageWriter<OpenFindPlayer>| {
                open.write(OpenFindPlayer(String::new()));
            });
        for member in &members {
            let me = chat.me() == Some(member.name.as_str());
            spawn_row(&mut commands, list, member, me, rating.as_deref());
        }
    }
    if refilter {
        let query = filter.trim().to_lowercase();
        let mut any = false;
        for (row, mut node) in &mut rows {
            let hit = query.is_empty() || row.0.to_lowercase().contains(&query);
            any |= hit;
            let display = if hit { Display::Grid } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        }
        // Rows spawned this frame aren't queryable yet: they match an empty
        // filter, and the next frame filters them.
        if rebuild {
            any = members
                .iter()
                .any(|m| query.is_empty() || m.name.to_lowercase().contains(&query));
        }
        for mut node in &mut nones {
            node.display = if any { Display::None } else { Display::Flex };
        }
        let filter_again = rebuild && !query.is_empty();
        *shown = Some((members, if filter_again { String::new() } else { filter }));
    }
}

/// Members in list order: oneself first, then by name.
fn sorted_members(mut members: Vec<Member>, me: Option<&str>) -> Vec<Member> {
    members.sort_by_key(|m| (Some(m.name.as_str()) != me, m.name.to_lowercase()));
    members
}

fn spawn_row(
    commands: &mut Commands,
    list: Entity,
    member: &Member,
    me: bool,
    my_rating: Option<&str>,
) {
    let row = commands
        .spawn((
            ChildOf(list),
            UserRow(member.name.clone()),
            Button,
            ButtonStyle::Bare,
            Hovered::default(),
            Node {
                display: Display::Grid,
                grid_template_columns: vec![
                    GridTrack::px(22.0),
                    GridTrack::minmax(
                        MinTrackSizingFunction::Px(0.0),
                        MaxTrackSizingFunction::Fraction(1.0),
                    ),
                    GridTrack::auto(),
                    GridTrack::auto(),
                ],
                column_gap: px(8),
                align_items: AlignItems::Center,
                height: px(28),
                padding: UiRect::horizontal(px(12)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .id();
    commands.spawn((ChildOf(row), Node::default(), Pickable::IGNORE));
    let cell = commands
        .spawn((
            ChildOf(row),
            Node {
                min_width: px(0),
                column_gap: px(4),
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(cell),
        Text::new(member.name.clone()),
        theme::font(CHAT),
        TextColor(TEXT),
        TextLayout::no_wrap(),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
    if me {
        commands.spawn((
            ChildOf(cell),
            Tr::new("chat-users-you"),
            theme::font(CHAT),
            TextColor(MUTED),
            TextLayout::no_wrap(),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ));
    }
    let status = if member.status != 0 {
        Some(Tr::new("chat-status-in-room"))
    } else {
        None
    };
    let mut status_node = commands.spawn((
        ChildOf(row),
        Text::default(),
        theme::font(TINY),
        TextColor(MUTED),
        Pickable::IGNORE,
    ));
    if let Some(tr) = status {
        status_node.insert(tr);
    }
    let rating = if me { my_rating.unwrap_or("") } else { "" };
    commands.spawn((
        ChildOf(row),
        RowRating,
        Text::new(rating),
        theme::font(TINY),
        TextColor(MUTED),
        TextLayout::justify(Justify::Right),
        Node {
            min_width: px(30),
            ..default()
        },
        Pickable::IGNORE,
    ));
    if !me {
        let name = member.name.clone();
        commands
            .spawn((
                ChildOf(row),
                PmButton(member.name.clone()),
                Button,
                ButtonStyle::Ghost,
                Hovered::default(),
                Node {
                    display: Display::None,
                    // The rating's column: the button replaces it on hover.
                    grid_column: GridPlacement::start(4),
                    grid_row: GridPlacement::start(1),
                    padding: UiRect::horizontal(px(8)),
                    border_radius: BorderRadius::all(px(BUTTON_RADIUS)),
                    ..default()
                },
                BackgroundColor(CARD_BORDER),
                children![(
                    Tr::new("chat-users-pm-button"),
                    theme::font(TINY),
                    LineHeight::Px(20.0),
                    TextColor(WHITE),
                    Pickable::IGNORE
                )],
            ))
            .observe(
                move |_: On<Activate>,
                      mut requests: MessageWriter<ChatRequest>,
                      mut dock: ResMut<Dock>| {
                    requests.write(ChatRequest::OpenPm(name.clone()));
                    dock.view = DockView::Messages;
                    dock.collapsed = false;
                },
            );
    }
}

/// Hovering a row lights it and swaps its rating for "PM".
fn hover_rows(
    rows: Query<(&Hovered, &Children, Entity), HoveredRows>,
    mut fills: Query<&mut BackgroundColor, With<UserRow>>,
    mut ratings: Query<&mut Node, (With<RowRating>, Without<PmButton>)>,
    mut pms: Query<&mut Node, (With<PmButton>, Without<RowRating>)>,
) {
    for (hovered, children, row) in &rows {
        if let Ok(mut fill) = fills.get_mut(row) {
            fill.0 = if hovered.0 { HOVER_BG } else { Color::NONE };
        }
        let has_pm = children.iter().any(|c| pms.contains(c));
        for child in children.iter() {
            if let Ok(mut node) = ratings.get_mut(child) {
                node.display = if hovered.0 && has_pm {
                    Display::None
                } else {
                    Display::Flex
                };
            }
            if let Ok(mut node) = pms.get_mut(child) {
                node.display = if hovered.0 {
                    Display::Flex
                } else {
                    Display::None
                };
            }
        }
    }
}

/// Messages | Users: the switch's looks and the body it shows.
fn show_view(
    dock: Res<Dock>,
    mut buttons: Query<(&DockViewButton, &mut BackgroundColor, &Children)>,
    mut labels: Query<&mut TextColor, Without<MemberCount>>,
    mut messages: Query<&mut Node, (With<ChatMessages>, Without<UsersPanel>)>,
    mut users: Query<&mut Node, (With<UsersPanel>, Without<ChatMessages>)>,
    added: Query<(), Added<DockViewButton>>,
) {
    if !dock.is_changed() && added.is_empty() {
        return;
    }
    for (button, mut fill, children) in &mut buttons {
        let on = button.0 == dock.view;
        fill.0 = if on { SELECTED_BG } else { Color::NONE };
        for child in children.iter() {
            if let Ok(mut label) = labels.get_mut(child) {
                label.0 = if on { TEXT } else { MUTED };
            }
        }
    }
    let users_shown = dock.view == DockView::Users;
    for mut node in &mut messages {
        node.display = if users_shown {
            Display::None
        } else {
            Display::Flex
        };
    }
    for mut node in &mut users {
        node.display = if users_shown {
            Display::Flex
        } else {
            Display::None
        };
    }
}

/// The footer line and the input's placeholder, for the active tab.
fn show_footer_and_placeholder(
    chat: Res<Chat>,
    footers: Query<&Children, With<UsersFooter>>,
    inputs: Query<&ChildOf, With<ChatInput>>,
    fields: Query<&Children, With<TextField>>,
    mut placeholders: Query<&mut Tr, With<Placeholder>>,
    mut commands: Commands,
    mut shown: Local<Option<(Option<ChatTab>, Vec<Member>)>>,
) {
    let active = chat.active().cloned();
    let members = active
        .as_ref()
        .map(|t| sorted_members(chat.members(t), chat.me()))
        .unwrap_or_default();
    let now = (active.clone(), members.clone());
    if shown.as_ref() == Some(&now) {
        return;
    }
    let others: Vec<&str> = members
        .iter()
        .map(|m| m.name.as_str())
        .filter(|n| Some(*n) != chat.me())
        .collect();
    let (tr, names) = match &active {
        Some(ChatTab::Pm(name)) => {
            let key = if others.is_empty() {
                "chat-footer-pm-away"
            } else {
                "chat-footer-pm"
            };
            (Tr::new(key).arg("name", name.as_str()), String::new())
        }
        _ => {
            const SHOWN: usize = 5;
            let mut names: String = others
                .iter()
                .take(SHOWN)
                .map(|n| format!(" · {n}"))
                .collect();
            if others.len() > SHOWN {
                names.push_str(" · …");
            }
            (
                Tr::new("chat-footer-online").arg("count", members.len() as i64),
                names,
            )
        }
    };
    for children in &footers {
        for child in children.iter() {
            commands
                .entity(child)
                .insert(tr.clone())
                .despawn_children()
                .with_child((
                    TextSpan::new(names.clone()),
                    theme::font(SMALL),
                    TextColor(MUTED),
                ));
        }
    }
    let placeholder = match &active {
        Some(ChatTab::Room(c)) if chatroom_name(c) == LOBBY => Tr::new("chat-input-lobby"),
        Some(ChatTab::Room(c)) => Tr::new("chat-input-room").arg("name", chatroom_name(c)),
        Some(ChatTab::Pm(name)) => Tr::new("chat-input-pm").arg("name", name.as_str()),
        None => Tr::new("chat-input-lobby"),
    };
    for parent in &inputs {
        if let Ok(children) = fields.get(parent.parent()) {
            for child in children.iter() {
                if let Ok(mut tr) = placeholders.get_mut(child) {
                    tr.set_if_neq(placeholder.clone());
                }
            }
        }
    }
    *shown = Some(now);
}

/// Greys out the input while there is no tab to write to.
fn enable_input(
    chat: Res<Chat>,
    inputs: Query<(Entity, Has<InteractionDisabled>), With<ChatInput>>,
    mut commands: Commands,
) {
    if !chat.is_changed() {
        return;
    }
    let enabled = chat.active().is_some();
    for (entity, disabled) in &inputs {
        if enabled && disabled {
            commands.entity(entity).remove::<InteractionDisabled>();
        } else if !enabled && !disabled {
            commands.entity(entity).insert(InteractionDisabled);
        }
    }
}

pub(crate) struct DockPlugin;

impl Plugin for DockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dock>()
            .add_observer(send_on_enter)
            .add_systems(
                OnEnter(Screen::Shell),
                spawn_dock.after(super::shell::spawn_shell),
            )
            .add_systems(
                Update,
                (
                    show_dock,
                    mark_read,
                    show_badge,
                    show_tabs,
                    show_messages,
                    show_users,
                    hover_rows,
                    show_view,
                    show_footer_and_placeholder,
                    enable_input,
                    strip_line_breaks,
                )
                    .chain()
                    .after(ChatSystems)
                    .run_if(in_state(Screen::Shell)),
            );
    }
}
