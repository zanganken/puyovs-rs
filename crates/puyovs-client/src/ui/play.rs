//! The Play section: the lobby page, and the Find player page (prototype
//! `S.search`, screenshot 10).
//!
//! The lobby page is [`LobbyPage`], a slot for the ranked cards (#58) and
//! the friendly rooms (#57). Find player opens from the dock's Users tab
//! (the prototype has no entry point; Legacy has it in the Profile menu).
//! It searches the server by name and lists the players found, with
//! Message (a private conversation, through a chatroom shared with them)
//! and Challenge (#58).

use super::dock::{Dock, DockView};
use super::rooms::{heading, small_button};
use super::shell::{MainPanel, RailItem};
use super::theme::{self, *};
use super::widgets::{ButtonStyle, text_field};
use crate::chat::{Chat, ChatRequest, ChatSystems, chatroom_name};
use crate::i18n::Tr;
use crate::session::Section;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::Activate;
use puyovs_net::version::LOBBY;

/// The Play section's pages.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Section = Section::Play)]
pub enum PlayPage {
    #[default]
    Lobby,
    FindPlayer,
}

/// The lobby page's content: the ranked cards (#58) and friendly rooms
/// (#57) spawn here in `OnEnter(PlayPage::Lobby)`.
#[derive(Component, Debug, Clone, Copy)]
pub struct LobbyPage;

/// Find player's name field.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlayerSearchInput;

/// The search results.
#[derive(Component, Debug, Clone, Copy)]
pub struct SearchResults;

/// A player found.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SearchResultRow(pub String);

/// "Message" on a result.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct MessagePlayerButton(pub String);

/// "Challenge" on a result: disabled until the challenge flow (#58) wires
/// it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ChallengePlayerButton(pub String);

/// Opens Find player, searching for `query` if it isn't empty.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct OpenFindPlayer(pub String);

fn spawn_lobby_page(mut commands: Commands, panel: Single<Entity, With<MainPanel>>) {
    commands.spawn((
        ChildOf(*panel),
        LobbyPage,
        DespawnOnExit(PlayPage::Lobby),
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

fn spawn_find_player(
    mut commands: Commands,
    panel: Single<Entity, With<MainPanel>>,
    chat: Res<Chat>,
) {
    let page = commands
        .spawn((
            ChildOf(*panel),
            DespawnOnExit(PlayPage::FindPlayer),
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(page),
        heading(Tr::new("search-heading")),
        Node {
            margin: UiRect::new(px(0), px(0), px(2), px(8)),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(page),
        Node {
            max_width: px(320),
            ..default()
        },
        children![text_field(
            Tr::new("search-placeholder"),
            &chat.search.query,
            PlayerSearchInput,
        )],
    ));
    commands.spawn((
        ChildOf(page),
        SearchResults,
        Node {
            flex_direction: FlexDirection::Column,
            max_width: px(560),
            margin: UiRect::top(px(8)),
            ..default()
        },
    ));
}

/// Enter in the name field searches.
fn search_on_enter(
    input: On<FocusedInput<KeyboardInput>>,
    fields: Query<&EditableText, With<PlayerSearchInput>>,
    mut requests: MessageWriter<ChatRequest>,
) {
    if !super::dock::is_enter_press(&input.input) {
        return;
    }
    let Ok(text) = fields.get(input.focused_entity) else {
        return;
    };
    requests.write(ChatRequest::Search(text.value().to_string()));
}

/// What a search reply lists: player names, or the server's text as is when
/// it isn't a list of names (the closed server's format is unknown; the dev
/// relay sends one name per line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchReply {
    Names(Vec<String>),
    Text(String),
}

impl SearchReply {
    pub fn parse(reply: &str) -> Self {
        let lines: Vec<&str> = reply
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        // Legacy names: 3 to 32 ASCII characters, no spaces.
        let is_name =
            |l: &&str| (1..=32).contains(&l.len()) && l.chars().all(|c| c.is_ascii_graphic());
        if lines.iter().all(is_name) {
            Self::Names(lines.into_iter().map(str::to_owned).collect())
        } else {
            Self::Text(reply.trim().to_owned())
        }
    }
}

/// A result row as drawn: name, where they are (if in a shared chatroom).
type ResultLook = (String, Option<Tr>);

/// Whether a search is pending, the reply, and the rows drawn for it.
type ShownResults = (bool, Option<String>, Vec<ResultLook>);

/// Rebuilds the results when the reply or the chatrooms change.
fn show_results(
    chat: Res<Chat>,
    lists: Query<Entity, With<SearchResults>>,
    added: Query<(), Added<SearchResults>>,
    mut shown: Local<Option<ShownResults>>,
    mut commands: Commands,
) {
    let Ok(list) = lists.single() else {
        return;
    };
    if !chat.is_changed() && added.is_empty() {
        return;
    }
    let reply = chat.search.reply.as_deref().map(SearchReply::parse);
    let looks: Vec<ResultLook> = match &reply {
        Some(SearchReply::Names(names)) => names
            .iter()
            .map(|n| (n.clone(), where_is(&chat, n)))
            .collect(),
        _ => Vec::new(),
    };
    let now = (
        chat.search.pending,
        chat.search.reply.clone(),
        looks.clone(),
    );
    if shown.as_ref() == Some(&now) && added.is_empty() {
        return;
    }
    commands.entity(list).despawn_children();
    let note = |key: &'static str| {
        (
            Tr::new(key),
            theme::font(BODY),
            TextColor(MUTED),
            Node {
                padding: UiRect::all(px(10)),
                ..default()
            },
        )
    };
    match &reply {
        _ if chat.search.pending => {
            commands.spawn((ChildOf(list), note("search-pending")));
        }
        None => {}
        Some(SearchReply::Names(names)) if names.is_empty() => {
            commands.spawn((ChildOf(list), note("search-none")));
        }
        Some(SearchReply::Text(text)) => {
            commands.spawn((
                ChildOf(list),
                Text::new(text.clone()),
                theme::font(BODY),
                TextColor(TEXT),
                Node {
                    padding: UiRect::all(px(10)),
                    ..default()
                },
            ));
        }
        Some(SearchReply::Names(_)) => {
            for (name, place) in &looks {
                spawn_result(&mut commands, list, name, place.clone(), &chat);
            }
        }
    }
    *shown = Some(now);
}

/// Where a player is, as far as this client can see: in one of its
/// chatrooms, or not.
fn where_is(chat: &Chat, name: &str) -> Option<Tr> {
    let (channel, id) = chat.reach(name)?;
    let playing = chat
        .room(channel)
        .and_then(|r| r.members.iter().find(|m| m.id == id))
        .is_some_and(|m| m.status != 0);
    Some(if playing {
        Tr::new("search-in-game")
    } else if chatroom_name(channel) == LOBBY {
        Tr::new("search-in-lobby")
    } else {
        Tr::new("search-in-chatroom").arg("name", chatroom_name(channel))
    })
}

fn spawn_result(commands: &mut Commands, list: Entity, name: &str, place: Option<Tr>, chat: &Chat) {
    let row = commands
        .spawn((
            ChildOf(list),
            SearchResultRow(name.to_owned()),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                row_gap: px(6),
                column_gap: px(10),
                padding: UiRect::axes(px(10), px(7)),
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BorderColor::all(ROW_BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(row),
        Text::new(name),
        theme::font_weight(BODY, STRONG),
        TextColor(TEXT),
        Node {
            width: px(120),
            ..default()
        },
    ));
    // The server doesn't tell other players' ratings: the column stays
    // empty, keeping the prototype's layout.
    commands.spawn((
        ChildOf(row),
        Text::default(),
        theme::font(BODY),
        TextColor(MUTED),
        Node {
            width: px(60),
            ..default()
        },
    ));
    let reachable = place.is_some();
    commands.spawn((
        ChildOf(row),
        place.unwrap_or_else(|| Tr::new("search-elsewhere")),
        theme::font(BODY),
        TextColor(MUTED),
        Node {
            flex_grow: 1.0,
            ..default()
        },
    ));
    let me = chat.me() == Some(name);
    let player = name.to_owned();
    let mut message = commands.spawn((
        ChildOf(row),
        MessagePlayerButton(name.to_owned()),
        small_button(ButtonStyle::Ghost, Tr::new("search-message")),
    ));
    if !reachable || me {
        message.insert(InteractionDisabled);
    }
    message.observe(
        move |activate: On<Activate>,
              disabled: Query<(), With<InteractionDisabled>>,
              mut requests: MessageWriter<ChatRequest>,
              mut dock: ResMut<Dock>| {
            if disabled.contains(activate.entity) {
                return;
            }
            requests.write(ChatRequest::OpenPm(player.clone()));
            dock.collapsed = false;
            dock.view = DockView::Messages;
        },
    );
    commands.spawn((
        ChildOf(row),
        ChallengePlayerButton(name.to_owned()),
        small_button(ButtonStyle::Primary, Tr::new("search-challenge")),
        InteractionDisabled,
    ));
}

/// Opens Find player.
fn open_find_player(
    mut opens: MessageReader<OpenFindPlayer>,
    mut section: ResMut<NextState<Section>>,
    mut page: ResMut<NextState<PlayPage>>,
    mut requests: MessageWriter<ChatRequest>,
) {
    for OpenFindPlayer(query) in opens.read() {
        section.set(Section::Play);
        page.set(PlayPage::FindPlayer);
        if !query.trim().is_empty() {
            requests.write(ChatRequest::Search(query.clone()));
        }
    }
}

/// The rail's Play item always leads back to the lobby page.
fn rail_play_opens_lobby(
    activate: On<Activate>,
    items: Query<&RailItem>,
    mut page: ResMut<NextState<PlayPage>>,
) {
    if items.get(activate.entity) == Ok(&RailItem(Section::Play)) {
        page.set(PlayPage::Lobby);
    }
}

pub(crate) struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_sub_state::<PlayPage>()
            .add_message::<OpenFindPlayer>()
            .add_observer(search_on_enter)
            .add_observer(rail_play_opens_lobby)
            .add_systems(OnEnter(PlayPage::Lobby), spawn_lobby_page)
            .add_systems(OnEnter(PlayPage::FindPlayer), spawn_find_player)
            .add_systems(
                Update,
                (
                    open_find_player,
                    show_results
                        .after(ChatSystems)
                        .run_if(in_state(PlayPage::FindPlayer)),
                ),
            );
    }
}
