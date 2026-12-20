//! The lobby's chat: the chatrooms this client is in, private conversations,
//! the server's chatroom list and player search, tracked from the net events
//! from the moment the client connects (the channel list and the lobby's join
//! reply can arrive before the shell opens).
//!
//! Screens read [`Chat`] and ask for changes with [`ChatRequest`]s. Every
//! chatroom line, private messages included, is also appended to Legacy's
//! chat log (`User/Logs/<chatroom>/<yyyy-M-d>.html`, see [`log`]).
//!
//! Server and player text (names, messages, descriptions, the MOTD) is kept
//! and shown as is; only this client's own notices are UI strings.

pub mod log;

use crate::i18n::Tr;
use crate::net::{Net, NetEvent};
use bevy::prelude::*;
use puyovs_net::packet::ChannelPeer;
use puyovs_net::subchannel::channel as sub;
use puyovs_net::version::{ChannelKind, LOBBY};
use puyovs_net::{Command, Event};

/// Legacy's chat entry limit (`ChatroomForm::on_EntryTextEdit_textChanged`).
pub const MAX_MESSAGE_CHARS: usize = 240;

/// Lines kept per chatroom or conversation.
const MAX_LINES: usize = 500;

/// A tab of the chat dock: a chatroom (by wire name) or a private
/// conversation (by the other player's name).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChatTab {
    Room(String),
    Pm(String),
}

/// A member of a chatroom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: u32,
    pub name: String,
    /// The channel status byte: 0 is available; anything else means the
    /// player is in a game (Legacy's grey "away" icon).
    pub status: u8,
}

impl From<&ChannelPeer> for Member {
    fn from(p: &ChannelPeer) -> Self {
        Self {
            id: p.id,
            name: p.name.clone(),
            status: p.status,
        }
    }
}

/// A line of chat.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatLine {
    /// A player's message.
    Said { from: String, text: String },
    /// This client's own notice (joins, leaves, errors): a UI string.
    Notice(Tr),
    /// Text from the server (the MOTD), shown as is.
    Server(String),
}

/// A chatroom this client is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Chatroom {
    /// The full wire name (`PVSL0031<name>`).
    pub channel: String,
    pub description: String,
    pub members: Vec<Member>,
    pub lines: Vec<ChatLine>,
    pub unread: u32,
}

impl Chatroom {
    /// The name after the prefix, as Legacy shows it (`Main` for the lobby).
    pub fn name(&self) -> &str {
        chatroom_name(&self.channel)
    }

    pub fn is_lobby(&self) -> bool {
        self.name() == LOBBY
    }
}

/// The name of a chatroom's wire name, after the prefix.
pub fn chatroom_name(channel: &str) -> &str {
    match ChannelKind::of(channel) {
        Some((ChannelKind::Chatroom, rest)) => rest,
        _ => channel,
    }
}

/// A private conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub with: String,
    pub lines: Vec<ChatLine>,
    pub unread: u32,
}

/// A chatroom on the server's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedChatroom {
    pub channel: String,
    pub description: String,
}

impl ListedChatroom {
    pub fn name(&self) -> &str {
        chatroom_name(&self.channel)
    }
}

/// Player search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Search {
    /// The last name searched for.
    pub query: String,
    /// Waiting for the server's reply.
    pub pending: bool,
    /// The server's last reply, as it sent it.
    pub reply: Option<String>,
}

/// A line for the chat log of a chatroom, in Legacy's wording.
#[derive(Debug, Clone, PartialEq)]
pub enum LogLine {
    /// `nick: msg`
    Said { from: String, text: String },
    /// A received private message: `<nick>: msg`.
    PrivateIn { from: String, text: String },
    /// A sent private message: `me >> nick: msg`.
    PrivateOut {
        me: String,
        to: String,
        text: String,
    },
    /// A notice, in the UI language.
    Notice(Tr),
}

/// The lobby's chat state.
#[derive(Resource, Debug, Default)]
pub struct Chat {
    me: Option<(u32, String)>,
    rooms: Vec<Chatroom>,
    conversations: Vec<Conversation>,
    listed: Vec<ListedChatroom>,
    active: Option<ChatTab>,
    /// A chatroom this client asked to join or create: its tab opens when
    /// the join reply comes.
    joining: Option<String>,
    motd: Option<String>,
    pub search: Search,
    /// Log lines not yet written: the chatroom's name and the line.
    pub(crate) to_log: Vec<(String, LogLine)>,
}

impl Chat {
    /// This client's name once logged in.
    pub fn me(&self) -> Option<&str> {
        self.me.as_ref().map(|(_, n)| n.as_str())
    }

    /// The chatrooms this client is in, in the order it joined them.
    pub fn rooms(&self) -> &[Chatroom] {
        &self.rooms
    }

    pub fn room(&self, channel: &str) -> Option<&Chatroom> {
        self.rooms.iter().find(|r| r.channel == channel)
    }

    fn room_mut(&mut self, channel: &str) -> Option<&mut Chatroom> {
        self.rooms.iter_mut().find(|r| r.channel == channel)
    }

    pub fn conversations(&self) -> &[Conversation] {
        &self.conversations
    }

    fn conversation_mut(&mut self, with: &str) -> &mut Conversation {
        if let Some(i) = self.conversations.iter().position(|c| c.with == with) {
            return &mut self.conversations[i];
        }
        self.conversations.push(Conversation {
            with: with.to_owned(),
            lines: Vec::new(),
            unread: 0,
        });
        self.conversations.last_mut().expect("just pushed")
    }

    /// The server's chatrooms: the lobby first, then by name.
    pub fn listed(&self) -> Vec<&ListedChatroom> {
        let mut list: Vec<&ListedChatroom> = self.listed.iter().collect();
        list.sort_by_key(|c| (c.name() != LOBBY, c.name().to_lowercase()));
        list
    }

    /// The dock's tabs: chatrooms, then conversations.
    pub fn tabs(&self) -> Vec<ChatTab> {
        self.rooms
            .iter()
            .map(|r| ChatTab::Room(r.channel.clone()))
            .chain(
                self.conversations
                    .iter()
                    .map(|c| ChatTab::Pm(c.with.clone())),
            )
            .collect()
    }

    /// The tab the dock shows.
    pub fn active(&self) -> Option<&ChatTab> {
        self.active.as_ref()
    }

    pub fn set_active(&mut self, tab: ChatTab) {
        if self.tabs().contains(&tab) {
            self.active = Some(tab);
        }
    }

    pub fn lines(&self, tab: &ChatTab) -> &[ChatLine] {
        match tab {
            ChatTab::Room(c) => self.room(c).map(|r| r.lines.as_slice()),
            ChatTab::Pm(w) => self
                .conversations
                .iter()
                .find(|c| c.with == *w)
                .map(|c| c.lines.as_slice()),
        }
        .unwrap_or(&[])
    }

    pub fn unread(&self, tab: &ChatTab) -> u32 {
        match tab {
            ChatTab::Room(c) => self.room(c).map_or(0, |r| r.unread),
            ChatTab::Pm(w) => self
                .conversations
                .iter()
                .find(|c| c.with == *w)
                .map_or(0, |c| c.unread),
        }
    }

    /// Unread messages over every tab.
    pub fn total_unread(&self) -> u32 {
        self.rooms.iter().map(|r| r.unread).sum::<u32>()
            + self.conversations.iter().map(|c| c.unread).sum::<u32>()
    }

    pub fn mark_read(&mut self, tab: &ChatTab) {
        match tab {
            ChatTab::Room(c) => {
                if let Some(r) = self.room_mut(c) {
                    r.unread = 0;
                }
            }
            ChatTab::Pm(w) => {
                if let Some(c) = self.conversations.iter_mut().find(|c| c.with == *w) {
                    c.unread = 0;
                }
            }
        }
    }

    /// The members shown for a tab: a chatroom's members, or a
    /// conversation's two players (when the other is still reachable).
    pub fn members(&self, tab: &ChatTab) -> Vec<Member> {
        match tab {
            ChatTab::Room(c) => self.room(c).map(|r| r.members.clone()).unwrap_or_default(),
            ChatTab::Pm(w) => {
                let mut out = Vec::new();
                if let Some((id, name)) = &self.me {
                    out.push(Member {
                        id: *id,
                        name: name.clone(),
                        status: 0,
                    });
                }
                if let Some((channel, id)) = self.reach(w) {
                    let status = self
                        .room(channel)
                        .and_then(|r| r.members.iter().find(|m| m.id == id))
                        .map_or(0, |m| m.status);
                    out.push(Member {
                        id,
                        name: w.clone(),
                        status,
                    });
                }
                out
            }
        }
    }

    /// A chatroom shared with `name` and their id there, to send them a
    /// private message (Legacy sends private messages through a chatroom).
    pub fn reach(&self, name: &str) -> Option<(&str, u32)> {
        self.rooms.iter().find_map(|r| {
            r.members
                .iter()
                .find(|m| m.name == name)
                .map(|m| (r.channel.as_str(), m.id))
        })
    }

    fn push_room(&mut self, channel: &str, line: ChatLine, log: Option<LogLine>, unread: bool) {
        let Some(room) = self.room_mut(channel) else {
            return;
        };
        room.lines.push(line);
        if room.lines.len() > MAX_LINES {
            room.lines.remove(0);
        }
        if unread {
            room.unread += 1;
        }
        let name = room.name().to_owned();
        if let Some(log) = log {
            self.to_log.push((name, log));
        }
    }

    fn push_pm(&mut self, with: &str, line: ChatLine, unread: bool) {
        let conversation = self.conversation_mut(with);
        conversation.lines.push(line);
        if conversation.lines.len() > MAX_LINES {
            conversation.lines.remove(0);
        }
        if unread {
            conversation.unread += 1;
        }
    }

    fn notice(&mut self, tr: Tr) {
        match self.active.clone() {
            Some(ChatTab::Room(c)) => self.push_room(&c, ChatLine::Notice(tr), None, false),
            Some(ChatTab::Pm(w)) => self.push_pm(&w, ChatLine::Notice(tr), false),
            None => {}
        }
    }

    fn name_of(&self, channel: &str, id: u32) -> Option<String> {
        self.room(channel)?
            .members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
    }

    /// Follows one net event.
    pub fn handle(&mut self, event: &Event) {
        match event {
            Event::Connected { .. } | Event::Disconnected { .. } => *self = Chat::default(),
            Event::LoggedIn { id, name, .. } => self.me = Some((*id, name.clone())),
            Event::NameChanged { name, .. } => {
                if let Some((_, me)) = &mut self.me {
                    *me = name.clone();
                }
            }
            Event::Motd(text) => {
                let text = motd_text(text);
                match self
                    .rooms
                    .iter()
                    .find(|r| r.is_lobby())
                    .map(|r| r.channel.clone())
                {
                    Some(lobby) => self.push_room(&lobby, ChatLine::Server(text), None, false),
                    None => self.motd = Some(text),
                }
            }
            Event::ChannelList(list) => {
                self.listed = list
                    .iter()
                    .filter(|c| is_chatroom(&c.name))
                    .map(|c| ListedChatroom {
                        channel: c.name.clone(),
                        description: c.description.clone(),
                    })
                    .collect();
            }
            Event::ChannelCreated {
                channel,
                description,
            } if is_chatroom(channel) => {
                if !self.listed.iter().any(|c| c.channel == *channel) {
                    self.listed.push(ListedChatroom {
                        channel: channel.clone(),
                        description: description.clone(),
                    });
                }
            }
            Event::ChannelDestroyed { channel } => self.listed.retain(|c| c.channel != *channel),
            Event::DescriptionChanged {
                channel,
                description,
            } => {
                if let Some(c) = self.listed.iter_mut().find(|c| c.channel == *channel) {
                    c.description = description.clone();
                }
                if let Some(r) = self.room_mut(channel) {
                    r.description = description.clone();
                }
            }
            Event::ChannelJoined {
                channel,
                description,
                peers,
            } if is_chatroom(channel) => self.joined(channel, description, peers),
            Event::JoinDenied if self.joining.take().is_some() => {
                self.notice(Tr::new("chat-join-denied"));
            }
            Event::PeerJoined { channel, peer } if self.room(channel).is_some() => {
                let room = self.room_mut(channel).expect("checked");
                if !room.members.iter().any(|m| m.id == peer.id) {
                    room.members.push(peer.into());
                }
                let tr = Tr::new("chat-peer-joined").arg("name", peer.name.as_str());
                self.push_room(
                    channel,
                    ChatLine::Notice(tr.clone()),
                    Some(LogLine::Notice(tr)),
                    false,
                );
            }
            Event::PeerLeft { channel, id, name } if self.room(channel).is_some() => {
                let room = self.room_mut(channel).expect("checked");
                room.members.retain(|m| m.id != *id);
                let tr = Tr::new("chat-peer-left").arg("name", name.as_str());
                self.push_room(
                    channel,
                    ChatLine::Notice(tr.clone()),
                    Some(LogLine::Notice(tr)),
                    false,
                );
            }
            Event::StatusChanged {
                channel,
                id,
                status,
                ..
            } => {
                if let Some(m) = self
                    .room_mut(channel)
                    .and_then(|r| r.members.iter_mut().find(|m| m.id == *id))
                {
                    m.status = *status;
                }
            }
            Event::ChannelMessage {
                channel,
                from,
                subchannel: sub::CHAT,
                text,
            } => {
                let Some(name) = self.name_of(channel, *from) else {
                    return;
                };
                self.push_room(
                    channel,
                    ChatLine::Said {
                        from: name.clone(),
                        text: text.clone(),
                    },
                    Some(LogLine::Said {
                        from: name,
                        text: text.clone(),
                    }),
                    true,
                );
            }
            // Legacy shows a private message whichever way it came.
            Event::ChannelMessage {
                channel,
                from,
                subchannel: sub::CHAT_PRIVATE,
                text,
            }
            | Event::PeerMessage {
                channel,
                from,
                subchannel: sub::CHAT_PRIVATE,
                text,
            } => {
                let Some(name) = self.name_of(channel, *from) else {
                    return;
                };
                self.push_pm(
                    &name,
                    ChatLine::Said {
                        from: name.clone(),
                        text: text.clone(),
                    },
                    true,
                );
                let room = chatroom_name(channel).to_owned();
                self.to_log.push((
                    room,
                    LogLine::PrivateIn {
                        from: name,
                        text: text.clone(),
                    },
                ));
            }
            Event::SearchResult(text) => {
                self.search.pending = false;
                self.search.reply = Some(text.clone());
            }
            _ => {}
        }
    }

    fn joined(&mut self, channel: &str, description: &str, peers: &[ChannelPeer]) {
        if self.room(channel).is_none() {
            self.rooms.push(Chatroom {
                channel: channel.to_owned(),
                description: description.to_owned(),
                members: peers.iter().map(Member::from).collect(),
                lines: Vec::new(),
                unread: 0,
            });
        }
        let tr = Tr::new("chat-joined").arg("name", chatroom_name(channel));
        self.push_room(
            channel,
            ChatLine::Notice(tr.clone()),
            Some(LogLine::Notice(tr)),
            false,
        );
        if chatroom_name(channel) == LOBBY
            && let Some(motd) = self.motd.take()
        {
            self.push_room(channel, ChatLine::Server(motd), None, false);
        }
        if self.active.is_none() || self.joining.as_deref() == Some(channel) {
            self.joining = None;
            self.active = Some(ChatTab::Room(channel.to_owned()));
        }
    }

    /// Carries out a request, returning the command to send, if any.
    fn request(&mut self, request: &ChatRequest) -> Option<Command> {
        match request {
            ChatRequest::Say(text) => {
                // One line: the input is single-line, but a paste or an
                // Enter reported as "\n" can still bring line breaks in.
                let text: String = text
                    .split(['\n', '\r'])
                    .filter(|part| !part.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let text: String = text.chars().take(MAX_MESSAGE_CHARS).collect();
                if text.trim().is_empty() {
                    return None;
                }
                let me = self.me()?.to_owned();
                match self.active.clone()? {
                    ChatTab::Room(channel) => {
                        let said = ChatLine::Said {
                            from: me.clone(),
                            text: text.clone(),
                        };
                        let log = LogLine::Said {
                            from: me,
                            text: text.clone(),
                        };
                        self.push_room(&channel, said, Some(log), false);
                        Some(Command::SendChannel {
                            channel,
                            subchannel: sub::CHAT,
                            text,
                        })
                    }
                    ChatTab::Pm(with) => {
                        let Some((channel, peer)) =
                            self.reach(&with).map(|(c, id)| (c.to_owned(), id))
                        else {
                            let tr = Tr::new("chat-pm-unreachable").arg("name", with.as_str());
                            self.push_pm(&with, ChatLine::Notice(tr), false);
                            return None;
                        };
                        let said = ChatLine::Said {
                            from: me.clone(),
                            text: text.clone(),
                        };
                        self.push_pm(&with, said, false);
                        self.to_log.push((
                            chatroom_name(&channel).to_owned(),
                            LogLine::PrivateOut {
                                me,
                                to: with,
                                text: text.clone(),
                            },
                        ));
                        Some(Command::SendPeer {
                            channel,
                            peer,
                            subchannel: sub::CHAT_PRIVATE,
                            text,
                        })
                    }
                }
            }
            ChatRequest::OpenPm(name) => {
                if self.me() == Some(name.as_str()) {
                    return None;
                }
                self.conversation_mut(name);
                self.active = Some(ChatTab::Pm(name.clone()));
                None
            }
            ChatRequest::Join(channel) => {
                if self.room(channel).is_some() {
                    self.active = Some(ChatTab::Room(channel.clone()));
                    return None;
                }
                self.joining = Some(channel.clone());
                Some(Command::JoinChannel {
                    channel: channel.clone(),
                    status: 0,
                })
            }
            ChatRequest::Create { name, description } => {
                let channel = ChannelKind::Chatroom.channel(name.trim());
                if name.trim().is_empty() {
                    return None;
                }
                if self.room(&channel).is_some() {
                    self.active = Some(ChatTab::Room(channel));
                    return None;
                }
                self.joining = Some(channel.clone());
                // As `MainWindow::on_CreateChatroomDialog_Finished`: not
                // locked, destroyed when empty.
                Some(Command::CreateChannel {
                    channel,
                    description: description.trim().to_owned(),
                    status: 0,
                    lock: false,
                    autodestroy: true,
                })
            }
            ChatRequest::Close(tab) => {
                let lobby = self
                    .rooms
                    .iter()
                    .find(|r| r.is_lobby())
                    .map(|r| ChatTab::Room(r.channel.clone()));
                let command = match tab {
                    ChatTab::Room(channel) => {
                        let room = self.room(channel)?;
                        if room.is_lobby() {
                            return None;
                        }
                        self.rooms.retain(|r| r.channel != *channel);
                        Some(Command::LeaveChannel {
                            channel: channel.clone(),
                        })
                    }
                    ChatTab::Pm(with) => {
                        self.conversations.retain(|c| c.with != *with);
                        None
                    }
                };
                if self.active.as_ref() == Some(tab) {
                    self.active = lobby.or_else(|| self.tabs().into_iter().next());
                }
                command
            }
            ChatRequest::Search(name) => {
                let name = name.trim();
                if name.is_empty() || self.search.pending {
                    return None;
                }
                self.search = Search {
                    query: name.to_owned(),
                    pending: true,
                    reply: None,
                };
                Some(Command::Search {
                    name: name.to_owned(),
                })
            }
        }
    }
}

fn is_chatroom(channel: &str) -> bool {
    matches!(ChannelKind::of(channel), Some((ChannelKind::Chatroom, _)))
}

/// The MOTD as text: the Legacy Client shows it as HTML, so tags are dropped
/// and line breaks kept.
fn motd_text(html: &str) -> String {
    let html = html
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

/// Something a screen asks of the chat.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub enum ChatRequest {
    /// Sends a message to the active tab.
    Say(String),
    /// Opens (or shows) a private conversation with a player.
    OpenPm(String),
    /// Joins a chatroom (a wire name), or shows it if already in.
    Join(String),
    /// Creates a chatroom with this name and description, and joins it.
    Create { name: String, description: String },
    /// Leaves a chatroom, or closes a conversation. The lobby stays.
    Close(ChatTab),
    /// Searches for a player by name.
    Search(String),
}

/// Follows the net events.
pub fn track_chat(mut events: MessageReader<NetEvent>, mut chat: ResMut<Chat>) {
    for NetEvent(event) in events.read() {
        chat.handle(event);
    }
}

/// Carries out the screens' requests.
pub fn handle_requests(
    mut requests: MessageReader<ChatRequest>,
    mut chat: ResMut<Chat>,
    net: Res<Net>,
) {
    for request in requests.read() {
        if let Some(command) = chat.request(request)
            && let Err(e) = net.send(command)
        {
            warn!("cannot send: {e}");
        }
    }
}

/// Where the chat systems run in `Update`: screens read [`Chat`] after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChatSystems;

pub(crate) struct ChatPlugin;

impl Plugin for ChatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chat>()
            .add_message::<ChatRequest>()
            .add_systems(
                Update,
                (track_chat, handle_requests, log::write_logs)
                    .chain()
                    .in_set(ChatSystems),
            );
    }
}
