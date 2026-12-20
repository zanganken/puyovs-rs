//! The login card (prototype state `login`, screenshot 01): server select,
//! username, password, "Remember me", Connect, "Play offline
//! instead" and "Plays with PuyoVS Build 31", centred on the app background.
//! Below the fields it adds what the prototype lacks: the status line
//! (connecting, errors) and the register prompt.

use super::theme::{self, *};
use super::widgets::{
    ButtonStyle, Choice, Masked, Picked, Select, button, checkbox, select, text_field,
};
use crate::i18n::Tr;
use crate::servers::ServerList;
use crate::session::{LoginForm, LoginRequest, LoginStatus, Screen};
use crate::settings::Settings;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::{Checked, InteractionDisabled};
use bevy::ui_widgets::Activate;

/// The login screen's root.
#[derive(Component, Debug, Clone, Copy)]
pub struct LoginCard;

/// The server select. Its last choice is "Custom server…".
#[derive(Component, Debug, Clone, Copy)]
pub struct ServerSelect;

/// The custom server's text (shown while "Custom server…" is chosen).
#[derive(Component, Debug, Clone, Copy)]
pub struct CustomServerInput;

#[derive(Component, Debug, Clone, Copy)]
pub struct UsernameInput;

#[derive(Component, Debug, Clone, Copy)]
pub struct PasswordInput;

/// What the password field's stand-in for a saved hash holds.
const SAVED_PASSWORD: &str = "••••••••";

/// "Remember me".
#[derive(Component, Debug, Clone, Copy)]
pub struct RememberMeBox;

/// The status line: connecting, the register prompt, or an error.
#[derive(Component, Debug, Clone, Copy)]
pub struct LoginMessage;

/// A login card button, and the request it makes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginButton(pub LoginRequest);

/// The Register / Cancel pair, shown instead of Connect after the server
/// said the account doesn't exist.
#[derive(Component, Debug, Clone, Copy)]
struct RegisterRow;

fn server_choices(list: &ServerList, form: &LoginForm) -> (Vec<Choice>, usize) {
    let mut servers = list.servers.clone();
    if !form.server.is_empty() && !servers.contains(&form.server) {
        servers.push(form.server.clone());
    }
    let selected = if form.custom {
        servers.len()
    } else {
        servers.iter().position(|s| *s == form.server).unwrap_or(0)
    };
    let mut choices: Vec<Choice> = servers.into_iter().map(Choice::Plain).collect();
    choices.push(Choice::Ui(Tr::new("login-custom-server")));
    (choices, selected)
}

fn spawn_login_card(mut commands: Commands, form: Res<LoginForm>, list: Res<ServerList>) {
    let (choices, selected) = server_choices(&list, &form);
    let root = commands
        .spawn((
            LoginCard,
            TabGroup::new(0),
            DespawnOnExit(Screen::Login),
            Node {
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(APP_BG),
        ))
        .id();
    let card = commands
        .spawn((
            ChildOf(root),
            Node {
                width: px(LOGIN_CARD_WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: px(10),
                padding: UiRect::all(px(LOGIN_CARD_PADDING)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(LOGIN_CARD_RADIUS)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(CARD_BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(card),
        Tr::new("brand"),
        theme::font_weight(LOGIN_BRAND, BOLD),
        TextColor(ACCENT_TEXT),
    ));
    commands.spawn((ChildOf(card), select(choices, selected, ServerSelect)));
    let custom = commands
        .spawn((
            ChildOf(card),
            text_field(
                Tr::new("login-custom-server-placeholder"),
                &form.custom_server,
                CustomServerInput,
            ),
        ))
        .id();
    if !form.custom {
        commands
            .entity(custom)
            .entry::<Node>()
            .and_modify(|mut n| n.display = Display::None);
    }
    commands.spawn((
        ChildOf(card),
        text_field(
            Tr::new("login-username-placeholder"),
            &form.username,
            UsernameInput,
        ),
    ));
    // A saved hash can't be shown: the field holds a masked stand-in, and
    // Connect sends the hash until the field is edited.
    let (stand_in, masked) = if form.saved_hash.is_empty() {
        (String::new(), Masked::default())
    } else {
        (
            Masked::bullets(SAVED_PASSWORD),
            Masked::with_secret(SAVED_PASSWORD),
        )
    };
    commands.spawn((
        ChildOf(card),
        text_field(
            Tr::new("login-password-placeholder"),
            &stand_in,
            (PasswordInput, masked),
        ),
    ));
    let auto = commands
        .spawn((
            ChildOf(card),
            checkbox(Tr::new("login-remember"), RememberMeBox),
        ))
        .id();
    if form.remember_me {
        commands.entity(auto).insert(Checked);
    }
    commands.spawn((
        ChildOf(card),
        LoginMessage,
        Text::default(),
        theme::font(13.0),
        TextColor(MUTED),
        Node {
            display: Display::None,
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(card),
        LoginButton(LoginRequest::Connect),
        button(ButtonStyle::Primary, Tr::new("login-connect")),
    ));
    let row = commands
        .spawn((
            ChildOf(card),
            RegisterRow,
            Node {
                display: Display::None,
                column_gap: px(8),
                ..default()
            },
        ))
        .id();
    for (request, style, label) in [
        (LoginRequest::Cancel, ButtonStyle::Ghost, "login-cancel"),
        (
            LoginRequest::Register,
            ButtonStyle::Primary,
            "login-register",
        ),
    ] {
        commands
            .spawn((
                ChildOf(row),
                LoginButton(request),
                button(style, Tr::new(label)),
            ))
            .entry::<Node>()
            .and_modify(|mut n| n.flex_grow = 1.0);
    }
    commands.spawn((
        ChildOf(card),
        LoginButton(LoginRequest::PlayOffline),
        button(ButtonStyle::Ghost, Tr::new("login-offline")),
    ));
    commands.spawn((
        ChildOf(card),
        Tr::new("login-plays-with"),
        theme::font(SMALL),
        TextColor(MUTED),
        TextLayout::justify(Justify::Center),
        Node {
            align_self: AlignSelf::Center,
            ..default()
        },
    ));
}

fn press_login_button(
    activate: On<Activate>,
    buttons: Query<&LoginButton>,
    mut requests: MessageWriter<LoginRequest>,
) {
    if let Ok(LoginButton(request)) = buttons.get(activate.entity) {
        requests.write(*request);
    }
}

fn pick_server(
    picked: On<Picked>,
    selects: Query<&Select, With<ServerSelect>>,
    mut form: ResMut<LoginForm>,
) {
    let Ok(select) = selects.get(picked.entity) else {
        return;
    };
    if picked.index + 1 == select.choices.len() {
        form.custom = true;
    } else if let Some(Choice::Plain(server)) = select.choices.get(picked.index) {
        form.custom = false;
        form.server = server.clone();
    }
}

/// Copies the fields into the [`LoginForm`].
fn read_fields(
    mut form: ResMut<LoginForm>,
    mut settings: ResMut<Settings>,
    custom: Query<&EditableText, With<CustomServerInput>>,
    username: Query<&EditableText, With<UsernameInput>>,
    password: Query<&Masked, With<PasswordInput>>,
    auto: Query<Has<Checked>, With<RememberMeBox>>,
) {
    let text = |t: &EditableText| t.value().to_string();
    let mut next = form.clone();
    if let Ok(t) = custom.single() {
        next.custom_server = text(t);
    }
    if let Ok(t) = username.single() {
        next.username = text(t);
    }
    if let Ok(m) = password.single() {
        // Any change to the stand-in drops the saved hash, here and on disk.
        if !next.saved_hash.is_empty() && m.secret() != SAVED_PASSWORD {
            next.saved_hash.clear();
            settings.password.clear();
        }
        if next.saved_hash.is_empty() {
            next.password = m.secret().to_owned();
        }
    }
    if let Ok(checked) = auto.single() {
        next.remember_me = checked;
    }
    form.set_if_neq(next);
}

/// Shows the custom server field while "Custom server…" is chosen, and
/// refreshes the select when the server list arrives.
fn follow_form(
    form: Res<LoginForm>,
    list: Res<ServerList>,
    mut selects: Query<&mut Select, With<ServerSelect>>,
    custom: Query<&ChildOf, With<CustomServerInput>>,
    mut nodes: Query<&mut Node>,
) {
    if list.is_changed() || form.is_changed() {
        let (choices, selected) = server_choices(&list, &form);
        for mut select in &mut selects {
            let next = Select {
                choices: choices.clone(),
                selected,
            };
            select.set_if_neq(next);
        }
    }
    if form.is_changed() {
        for parent in &custom {
            if let Ok(mut node) = nodes.get_mut(parent.parent()) {
                let display = if form.custom {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
            }
        }
    }
}

/// Shows the status line, and the buttons that fit the status.
fn show_status(
    status: Res<LoginStatus>,
    mut message: Query<(Entity, &mut Node, &mut TextColor), With<LoginMessage>>,
    buttons: Query<(Entity, &LoginButton)>,
    mut rows: Query<&mut Node, (With<RegisterRow>, Without<LoginMessage>)>,
    mut nodes: Query<&mut Node, (Without<RegisterRow>, Without<LoginMessage>)>,
    added: Query<(), Added<LoginMessage>>,
    mut commands: Commands,
) {
    if !status.is_changed() && added.is_empty() {
        return;
    }
    for (entity, mut node, mut color) in &mut message {
        match status.message() {
            Some(tr) => {
                commands.entity(entity).insert(tr);
                node.display = Display::Flex;
            }
            None => {
                commands.entity(entity).remove::<Tr>();
                node.display = Display::None;
            }
        }
        color.0 = match &*status {
            LoginStatus::Failed(_) => ERROR,
            LoginStatus::AskRegister { .. } => TEXT,
            _ => MUTED,
        };
    }
    let asking = matches!(*status, LoginStatus::AskRegister { .. });
    for mut row in &mut rows {
        row.display = if asking { Display::Flex } else { Display::None };
    }
    for (entity, button) in &buttons {
        let disable = match button.0 {
            LoginRequest::Connect => {
                if let Ok(mut node) = nodes.get_mut(entity) {
                    node.display = if asking { Display::None } else { Display::Flex };
                }
                status.busy()
            }
            LoginRequest::PlayOffline => status.busy(),
            LoginRequest::Register | LoginRequest::Cancel => false,
        };
        if disable {
            commands.entity(entity).insert(InteractionDisabled);
        } else {
            commands.entity(entity).remove::<InteractionDisabled>();
        }
    }
}

pub(crate) struct LoginCardPlugin;

impl Plugin for LoginCardPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(press_login_button)
            .add_observer(pick_server)
            .add_systems(OnEnter(Screen::Login), spawn_login_card)
            .add_systems(
                Update,
                (read_fields, follow_form, show_status)
                    .chain()
                    .run_if(in_state(Screen::Login))
                    .before(crate::session::handle_login_requests),
            );
    }
}
