//! Signing in: the login card's flow over the net handle, and the session it
//! leads to (online, or offline without an account).
//!
//! The login card's widgets fill [`LoginForm`] and write [`LoginRequest`]s;
//! this module talks to the server and moves the app from
//! [`Screen::Login`] to [`Screen::Shell`].

use crate::data::DataFolder;
use crate::i18n::Tr;
use crate::net::{Net, NetEvent};
use crate::settings::Settings;
use bevy::prelude::*;
use puyovs_net::{Command, Event, LoginRejection, RankedReply, UserLevel};

/// The app's top level: the login card, or the shell (top bar, rail, panels).
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Screen {
    #[default]
    Login,
    Shell,
}

/// The shell's areas, one per nav rail item. Each later screen fills
/// [`crate::ui::shell::MainPanel`] while its section is active.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Screen = Screen::Shell)]
pub enum Section {
    /// The lobby: ranked cards and friendly rooms.
    #[default]
    Play,
    /// Chatrooms.
    Rooms,
    Replays,
    /// Offline setup and games.
    Offline,
    Settings,
}

impl Section {
    /// The rail's order.
    pub const ALL: [Section; 5] = [
        Section::Play,
        Section::Rooms,
        Section::Replays,
        Section::Offline,
        Section::Settings,
    ];
}

/// Who the player is in the shell.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// Played offline, without an account or a connection.
    Offline,
    Online {
        /// The host as the player chose it.
        server: String,
        /// The nickname the server accepted.
        name: String,
        level: UserLevel,
        /// Peer id on the server.
        id: u32,
        /// The ranked rating once the server has sent one.
        rating: Option<String>,
    },
}

/// What the login card's fields hold.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub struct LoginForm {
    /// The selected server host, or the typed one when `custom` is on.
    pub server: String,
    pub custom: bool,
    pub custom_server: String,
    pub username: String,
    /// What was typed this run, if anything.
    pub password: String,
    /// The saved hash, until the password field is edited.
    pub saved_hash: String,
    /// "Remember me".
    pub remember_me: bool,
}

impl LoginForm {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            server: settings.server.clone(),
            custom: settings.use_custom_server,
            custom_server: settings.custom_server.clone(),
            username: settings.username.clone(),
            password: String::new(),
            saved_hash: settings.password.clone(),
            remember_me: settings.remember_me,
        }
    }

    /// The hash the server receives: the saved one until the field is
    /// edited, else the typed password's. Empty when there is neither.
    pub fn password_hash(&self) -> String {
        if !self.saved_hash.is_empty() {
            self.saved_hash.clone()
        } else if self.password.is_empty() {
            String::new()
        } else {
            puyovs_net::password_md5(&self.password)
        }
    }

    /// The host to connect to.
    pub fn host(&self) -> &str {
        if self.custom {
            self.custom_server.trim()
        } else {
            self.server.trim()
        }
    }
}

/// A button on the login card.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRequest {
    Connect,
    /// Register the unknown account, after the server said it doesn't exist.
    Register,
    /// Don't register; hang up.
    Cancel,
    PlayOffline,
}

/// Why signing in failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    /// A field is empty.
    Missing,
    WrongPassword {
        name: String,
    },
    NameTaken {
        name: String,
    },
    TooManyAccounts,
    NameRefused {
        name: String,
    },
    TempBanned {
        seconds: u32,
    },
    Unreachable {
        server: String,
    },
    Lost {
        server: String,
    },
}

impl LoginError {
    /// The message the login card shows.
    pub fn message(&self) -> Tr {
        match self {
            LoginError::Missing => Tr::new("login-error-missing"),
            LoginError::WrongPassword { name } => {
                Tr::new("login-error-password").arg("name", name.as_str())
            }
            LoginError::NameTaken { name } => {
                Tr::new("login-error-name-taken").arg("name", name.as_str())
            }
            LoginError::TooManyAccounts => Tr::new("login-error-too-many"),
            LoginError::NameRefused { name } => {
                Tr::new("login-error-name-refused").arg("name", name.as_str())
            }
            LoginError::TempBanned { seconds } => {
                Tr::new("login-error-banned").arg("minutes", seconds.div_ceil(60).max(1))
            }
            LoginError::Unreachable { server } => {
                Tr::new("login-error-unreachable").arg("server", server.as_str())
            }
            LoginError::Lost { server } => {
                Tr::new("login-error-lost").arg("server", server.as_str())
            }
        }
    }
}

/// Where signing in stands.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub enum LoginStatus {
    #[default]
    Idle,
    /// Connecting and logging in to `server` as `name`.
    Connecting {
        server: String,
        name: String,
    },
    /// The server has no account `name`: register it, or cancel.
    AskRegister {
        server: String,
        name: String,
    },
    Registering {
        server: String,
        name: String,
    },
    Failed(LoginError),
}

impl LoginStatus {
    /// Waiting on the server.
    pub fn busy(&self) -> bool {
        matches!(
            self,
            LoginStatus::Connecting { .. } | LoginStatus::Registering { .. }
        )
    }

    /// The line the login card shows under the fields, if any.
    pub fn message(&self) -> Option<Tr> {
        match self {
            LoginStatus::Idle => None,
            LoginStatus::Connecting { server, .. } => {
                Some(Tr::new("login-connecting").arg("server", server.as_str()))
            }
            LoginStatus::AskRegister { server, name } => Some(
                Tr::new("login-register-prompt")
                    .arg("name", name.as_str())
                    .arg("server", server.as_str()),
            ),
            LoginStatus::Registering { name, .. } => {
                Some(Tr::new("login-registering").arg("name", name.as_str()))
            }
            LoginStatus::Failed(error) => Some(error.message()),
        }
    }
}

fn start_login(form: &LoginForm, status: &mut LoginStatus, net: &Net) {
    let (server, name) = (form.host().to_owned(), form.username.trim().to_owned());
    let hash = form.password_hash();
    if server.is_empty() || name.is_empty() || hash.is_empty() {
        *status = LoginStatus::Failed(LoginError::Missing);
        return;
    }
    let command = Command::Connect {
        server: server.clone(),
        username: name.clone(),
        password_md5: hash,
    };
    *status = match net.send(command) {
        Ok(()) => LoginStatus::Connecting { server, name },
        Err(e) => {
            warn!("cannot start the network: {e}");
            LoginStatus::Failed(LoginError::Unreachable { server })
        }
    };
}

/// Handles the login card's buttons.
pub fn handle_login_requests(
    mut requests: MessageReader<LoginRequest>,
    form: Res<LoginForm>,
    mut status: ResMut<LoginStatus>,
    net: Res<Net>,
    mut commands: Commands,
    mut next_screen: ResMut<NextState<Screen>>,
    mut next_section: ResMut<NextState<Section>>,
) {
    for request in requests.read() {
        match request {
            LoginRequest::Connect if !status.busy() => start_login(&form, &mut status, &net),
            LoginRequest::Register => {
                if let LoginStatus::AskRegister { server, name } = &*status {
                    let next = LoginStatus::Registering {
                        server: server.clone(),
                        name: name.clone(),
                    };
                    let _ = net.send(Command::Register);
                    *status = next;
                }
            }
            LoginRequest::Cancel => {
                if !matches!(*status, LoginStatus::Idle | LoginStatus::Failed(_)) {
                    let _ = net.send(Command::Disconnect);
                    *status = LoginStatus::Idle;
                }
            }
            LoginRequest::PlayOffline if !status.busy() => {
                commands.insert_resource(Session::Offline);
                next_screen.set(Screen::Shell);
                next_section.set(Section::Offline);
                *status = LoginStatus::Idle;
            }
            _ => {}
        }
    }
}

/// Follows the server's replies while signing in, and the connection while
/// online.
#[allow(clippy::too_many_arguments)]
pub fn follow_login(
    mut events: MessageReader<NetEvent>,
    mut status: ResMut<LoginStatus>,
    form: Res<LoginForm>,
    mut settings: ResMut<Settings>,
    session: Option<ResMut<Session>>,
    net: Res<Net>,
    mut commands: Commands,
    mut next_screen: ResMut<NextState<Screen>>,
) {
    let mut session = session;
    for NetEvent(event) in events.read() {
        let (server, name) = match &*status {
            LoginStatus::Connecting { server, name }
            | LoginStatus::AskRegister { server, name }
            | LoginStatus::Registering { server, name } => (server.clone(), name.clone()),
            _ => (String::new(), String::new()),
        };
        match event {
            Event::LoggedIn {
                id,
                name: accepted,
                level,
            } if status.busy() => {
                commands.insert_resource(Session::Online {
                    server: server.clone(),
                    name: accepted.clone(),
                    level: *level,
                    id: *id,
                    rating: None,
                });
                remember_account(&mut settings, &form);
                let _ = net.send(Command::JoinLobby);
                *status = LoginStatus::Idle;
                next_screen.set(Screen::Shell);
            }
            Event::UnknownAccount if status.busy() => {
                *status = LoginStatus::AskRegister { server, name };
            }
            Event::LoginRejected(rejection) if status.busy() => {
                *status = LoginStatus::Failed(match rejection {
                    LoginRejection::WrongPassword => LoginError::WrongPassword { name },
                    LoginRejection::TempBanned { seconds } => {
                        LoginError::TempBanned { seconds: *seconds }
                    }
                    LoginRejection::NameNotAccepted => LoginError::NameRefused { name },
                    LoginRejection::TooManyAccounts => LoginError::TooManyAccounts,
                    LoginRejection::RegistrationRefused => LoginError::NameTaken { name },
                });
            }
            Event::ConnectFailed { reason } if status.busy() => {
                info!("cannot reach {server}: {reason}");
                *status = LoginStatus::Failed(LoginError::Unreachable { server });
            }
            Event::Disconnected { requested: false } => {
                if status.busy() || matches!(*status, LoginStatus::AskRegister { .. }) {
                    *status = LoginStatus::Failed(LoginError::Lost { server });
                } else if let Some(Session::Online { server, .. }) = session.as_deref() {
                    // Until reconnecting exists (#63), losing the server
                    // returns to the login card.
                    *status = LoginStatus::Failed(LoginError::Lost {
                        server: server.clone(),
                    });
                    commands.remove_resource::<Session>();
                    next_screen.set(Screen::Login);
                }
            }
            Event::Ranked(RankedReply::Rating { rating, .. }) => {
                if let Some(Session::Online { rating: mine, .. }) = session.as_deref_mut() {
                    *mine = Some(rating.clone());
                }
            }
            _ => {}
        }
    }
}

/// Saves the account that just logged in. The password's hash is only kept
/// for "Remember me"; with it off, a hash saved earlier is dropped now.
fn remember_account(settings: &mut Settings, form: &LoginForm) {
    settings.use_custom_server = form.custom;
    if form.custom {
        settings.custom_server = form.custom_server.trim().to_owned();
    } else {
        settings.server = form.server.clone();
    }
    settings.username = form.username.trim().to_owned();
    settings.remember_me = form.remember_me;
    settings.password = if form.remember_me {
        form.password_hash()
    } else {
        String::new()
    };
}

/// On exit, "Remember me" off drops the hash saved earlier. Saves at once:
/// the settings saver won't run again.
fn forget_on_exit(
    mut exits: MessageReader<AppExit>,
    form: Res<LoginForm>,
    mut settings: ResMut<Settings>,
    folder: Res<DataFolder>,
) {
    if exits.read().next().is_none() {
        return;
    }
    settings.remember_me = form.remember_me;
    if !form.remember_me {
        settings.password.clear();
    }
    let path = folder.settings_file();
    if let Err(e) = settings.save(&path) {
        error!("cannot save {}: {e}", path.display());
    }
}

pub(crate) struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        let form = LoginForm::from_settings(app.world().resource::<Settings>());
        app.init_state::<Screen>()
            .add_sub_state::<Section>()
            .init_resource::<LoginStatus>()
            .insert_resource(form)
            .add_message::<LoginRequest>()
            .add_systems(Last, forget_on_exit)
            .add_systems(Update, (handle_login_requests, follow_login).chain());
    }
}
