//! The net handle: `send(Command)` / `poll() -> Event`, backed by a network
//! thread that services the Transport every few milliseconds, so acks and
//! pings keep flowing however rarely the app polls.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::packet::{ChannelInfo, ChannelPeer};
use crate::session::Session;
use crate::transport::{EnetTransport, Transport};

/// How long the network thread waits for a command before servicing the
/// Transport again.
pub(crate) const SERVICE_INTERVAL: Duration = Duration::from_millis(2);

/// Something for the network thread to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Connects to `server` (`host` or `host:port`; the port defaults to
    /// 2424) and logs in as `username`, sending `password_md5` (see
    /// [`crate::password_md5`]) as the proof. Ignored while connected.
    Connect {
        server: String,
        username: String,
        password_md5: String,
    },
    /// Registers the account after [`Event::UnknownAccount`], then logs in.
    Register,
    /// Hangs up. [`Event::Disconnected`] follows.
    Disconnect,
    /// Creates-or-joins the lobby chatroom, `PVSL0031Main`.
    JoinLobby,
    /// Asks for the ranked player counts (`getrankedcount|31`).
    /// [`Event::RankedCount`] follows.
    RankedCount,
    /// Enters the ranked queue (`new|31|<rules>`). Replies arrive as
    /// [`Event::Ranked`].
    EnterRankedQueue(RankedRules),
    /// Asks the ranked queue for an opponent again (`find|<rules>`).
    FindRankedMatch(RankedRules),
    /// Tells the ranked queue this client pressed Rematch (`accept`).
    RankedAccept,
    /// Reports this client's loss of a ranked Match (`score`).
    RankedScore,
    /// Leaves the ranked queue, forfeiting a Series in progress (`quit`).
    RankedQuit,
    /// Creates `channel` (a full wire name) if it doesn't exist, then joins
    /// it with `status`.
    CreateChannel {
        channel: String,
        description: String,
        status: u8,
        lock: bool,
        autodestroy: bool,
    },
    /// Joins an existing channel with `status`.
    JoinChannel {
        channel: String,
        status: u8,
    },
    LeaveChannel {
        channel: String,
    },
    /// A message to every other member of `channel`.
    SendChannel {
        channel: String,
        subchannel: u8,
        text: String,
    },
    /// A message to one member of `channel`.
    SendPeer {
        channel: String,
        peer: u32,
        subchannel: u8,
        text: String,
    },
    /// A request to the server on a server subchannel.
    SendServer {
        subchannel: u8,
        text: String,
    },
    ChangeStatus {
        channel: String,
        status: u8,
    },
    ChangeDescription {
        channel: String,
        description: String,
    },
    RequestChannelList,
    /// Asks for the message of the day again. [`Event::Motd`] follows. The
    /// session asks once by itself after login.
    RequestMotd,
    /// Searches for a player by name. [`Event::SearchResult`] follows.
    Search {
        name: String,
    },
    /// Asks the server for another nickname once logged in.
    /// [`Event::NameChanged`] or [`Event::NameDenied`] follows.
    Rename {
        name: String,
    },
}

/// The two ranked queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankedRules {
    Tsu,
    Fever,
}

/// A reply from the ranked queue, read as `GameManager::
/// rankedMatchmessageReceived` does. The closed server's side isn't public;
/// these are the formats the Legacy Client reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RankedReply {
    /// `empty`: no opponent yet.
    Waiting,
    /// `match|<room>|<opponent>|<rating>|<rating deviation>|<wins>|<losses>|<first to>`:
    /// both players create-or-join `room` and play the Series there.
    Matched(RankedMatch),
    /// `end`: the Series is over; leave the Room.
    SeriesEnded,
    /// `result|<rating>|<rating deviation>`: this client's new rating.
    Rating { rating: String, deviation: String },
}

/// The opponent the ranked queue found, and where to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedMatch {
    /// The Room's full wire name, chosen by the server.
    pub channel: String,
    pub opponent: String,
    /// The opponent's rating and deviation, shown as the server wrote them.
    pub rating: String,
    pub deviation: String,
    pub wins: u32,
    pub losses: u32,
    /// The win count that ends the Series.
    pub first_to: u32,
}

/// An account's level, from the login reply `ok:<level>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserLevel {
    Player,
    Admin,
    Moderator,
}

/// Why a login ended without logging in. The session hangs up after each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRejection {
    /// `passfail`.
    WrongPassword,
    /// `tempBanned|<seconds left>`.
    TempBanned { seconds: u32 },
    /// The server refused the name and every underscored retry of it.
    NameNotAccepted,
    /// The register reply `countfail`: too many accounts from this address.
    TooManyAccounts,
    /// Any other register reply: the name is taken or illegal.
    RegistrationRefused,
}

/// Something that happened on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The server accepted the connection and assigned `id`; the login
    /// request is on its way.
    Connected {
        id: u32,
    },
    /// Logged in, with the nickname the server accepted (the username, or it
    /// with underscores appended if it was in use). The MOTD request is on
    /// its way.
    LoggedIn {
        id: u32,
        name: String,
        level: UserLevel,
    },
    /// `namefail`: no such account. Answer with [`Command::Register`] or
    /// [`Command::Disconnect`].
    UnknownAccount,
    /// The account was registered; the login request is on its way again.
    Registered,
    LoginRejected(LoginRejection),
    /// The server could not be reached.
    ConnectFailed {
        reason: String,
    },
    /// The connection ended. `requested` is false when the server or the
    /// network dropped it.
    Disconnected {
        requested: bool,
    },
    /// The message of the day, as the server sent it (the Legacy Client shows
    /// it as HTML).
    Motd(String),
    /// The reply to [`Command::Search`], as the server sent it. The closed
    /// server's format is unknown; the dev relay sends one name per line, and
    /// an empty text for no match.
    SearchResult(String),
    /// The server accepted a [`Command::Rename`].
    NameChanged {
        name: String,
        old_name: String,
    },
    /// The server refused a [`Command::Rename`]: the name is in use.
    NameDenied,
    /// The ranked player counts (`<x>|<tsu>|<fever>`; `x` is not used).
    RankedCount {
        tsu: u32,
        fever: u32,
    },
    /// A reply from the ranked queue.
    Ranked(RankedReply),
    /// A server message the session doesn't handle itself (kicks, user
    /// info, ...).
    ServerMessage {
        subchannel: u8,
        text: String,
    },
    ChannelMessage {
        channel: String,
        from: u32,
        subchannel: u8,
        text: String,
    },
    /// A message sent to this client only.
    PeerMessage {
        channel: String,
        from: u32,
        subchannel: u8,
        text: String,
    },
    /// This client joined `channel`; `peers` includes itself.
    ChannelJoined {
        channel: String,
        description: String,
        peers: Vec<ChannelPeer>,
    },
    /// A create or join was refused. The server doesn't say which channel.
    JoinDenied,
    PeerJoined {
        channel: String,
        peer: ChannelPeer,
    },
    PeerLeft {
        channel: String,
        id: u32,
        name: String,
    },
    ChannelList(Vec<ChannelInfo>),
    ChannelCreated {
        channel: String,
        description: String,
    },
    ChannelDestroyed {
        channel: String,
    },
    DescriptionChanged {
        channel: String,
        description: String,
    },
    DescriptionDenied,
    StatusChanged {
        channel: String,
        id: u32,
        status: u8,
        old: u8,
    },
}

/// The app's end of the network thread.
///
/// Dropping it hangs up and stops the thread.
pub struct NetHandle {
    commands: Option<Sender<Command>>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
}

impl NetHandle {
    /// Starts a network thread over `transport`.
    pub fn spawn(transport: impl Transport + 'static) -> Self {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("puyovs-net".into())
            .spawn(move || run(Session::new(Box::new(transport), event_tx), command_rx))
            .expect("spawn the network thread");
        Self {
            commands: Some(command_tx),
            events: event_rx,
            thread: Some(thread),
        }
    }

    /// Starts a network thread over a real ENet host.
    pub fn enet() -> std::io::Result<Self> {
        Ok(Self::spawn(EnetTransport::client()?))
    }

    pub fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            // The thread only stops when the handle is dropped.
            let _ = commands.send(command);
        }
    }

    /// The next event, if one is waiting. Never blocks.
    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for NetHandle {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut session: Session, commands: Receiver<Command>) {
    loop {
        match commands.recv_timeout(SERVICE_INTERVAL) {
            Ok(command) => session.command(command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                session.shut_down();
                return;
            }
        }
        session.service();
    }
}
