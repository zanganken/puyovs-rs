//! The headless app seam: the client's [`ClientPlugin`] on Bevy's headless
//! plugins, with a loopback net handle, a fixed server list and a temporary
//! data folder. Tests drive it as a player would: they type into fields,
//! press keys, activate buttons, and read what the screens show.
#![allow(dead_code)]

use bevy::a11y::AccessibilityPlugin;
use bevy::input::ButtonState;
use bevy::input::InputPlugin;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{InputDispatchPlugin, InputFocus, InputFocusPlugin};
use bevy::picking::DefaultPickingPlugins;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::text::{EditableText, TextPlugin};
use bevy::ui_widgets::{Activate, UiWidgetsPlugins};
use bevy::window::{ExitCondition, PrimaryWindow, WindowPlugin};
use puyovs_client::ClientPlugin;
use puyovs_client::data::DataFolder;
use puyovs_client::i18n::{Strings, Tr};
use puyovs_client::net::Net;
use puyovs_client::servers::ServerListSource;
use puyovs_client::session::{Screen, Section};
use puyovs_net::NetHandle;
use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::transport::{
    LoopbackNetwork, LoopbackTransport, PeerId, Transport, TransportEvent,
};
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The server list every test app offers.
pub const SERVERS: [&str; 3] = ["bayoen.fr", "ds-net.jp", "sinotan.ddo.jp"];

/// A headless client app over `net`, keeping its data in `data`.
pub fn app(net: &LoopbackNetwork, data: &Path) -> App {
    app_in(net, DataFolder::at(data))
}

pub fn app_in(net: &LoopbackNetwork, folder: DataFolder) -> App {
    let mut app = App::new();
    let net = net.clone();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        InputPlugin,
        InputFocusPlugin,
        InputDispatchPlugin,
        WindowPlugin {
            primary_window: Some(Window::default()),
            exit_condition: ExitCondition::DontExit,
            ..default()
        },
        AccessibilityPlugin,
        AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        (
            TransformPlugin,
            bevy::mesh::MeshPlugin,
            bevy::camera::visibility::VisibilityPlugin,
        ),
        TextPlugin,
        bevy::ui::UiPlugin,
        UiWidgetsPlugins,
        DefaultPickingPlugins,
    ))
    .init_asset::<TextureAtlasLayout>()
    .insert_resource(folder)
    .insert_resource(Net::new(move || Ok(NetHandle::spawn(net.client()))))
    .insert_resource(ServerListSource::new(|| {
        SERVERS.iter().map(|s| s.to_string()).collect()
    }))
    .add_plugins(ClientPlugin);
    app.update();
    app
}

/// Gives the UI a screen of `width` × `height` screen pixels, `dpi` of them
/// to a logical pixel. Without a renderer nothing else does: a resized
/// `Window` changes no layout, and until this is called the screen is 0 × 0.
pub fn set_screen(app: &mut App, width: u32, height: u32, dpi: f32) {
    let mut cameras = app.world_mut().query::<&mut Camera>();
    let mut camera = cameras.single_mut(app.world_mut()).expect("one camera");
    camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
        physical_size: UVec2::new(width, height),
        scale_factor: dpi,
    });
    for _ in 0..3 {
        app.update();
    }
}

/// Runs frames until `done` holds, failing after [`TIMEOUT`].
pub fn update_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        app.update();
        if done(app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn screen(app: &App) -> Screen {
    *app.world().resource::<State<Screen>>().get()
}

pub fn section(app: &App) -> Option<Section> {
    app.world()
        .get_resource::<State<Section>>()
        .map(|s| *s.get())
}

/// The single entity with component `C`.
pub fn find<C: Component>(app: &mut App) -> Entity {
    let mut q = app.world_mut().query_filtered::<Entity, With<C>>();
    q.single(app.world()).expect("exactly one such entity")
}

/// The entity with component `C` equal to `value`.
pub fn find_eq<C: Component + PartialEq>(app: &mut App, value: C) -> Entity {
    let mut q = app.world_mut().query::<(Entity, &C)>();
    q.iter(app.world())
        .find(|(_, c)| **c == value)
        .map(|(e, _)| e)
        .expect("an entity with that value")
}

/// Activates a button, as a click or Enter on it does.
pub fn activate(app: &mut App, entity: Entity) {
    app.world_mut().trigger(Activate { entity });
    app.update();
}

fn key_event(
    window: Entity,
    key_code: KeyCode,
    logical_key: Key,
    text: Option<&str>,
    state: ButtonState,
) -> KeyboardInput {
    KeyboardInput {
        key_code,
        logical_key,
        state,
        text: text.map(Into::into),
        repeat: false,
        window,
    }
}

pub fn window(app: &mut App) -> Entity {
    let mut q = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>();
    q.single(app.world()).expect("a primary window")
}

/// Presses and releases `key`, one frame each.
pub fn press(app: &mut App, key_code: KeyCode, logical_key: Key) {
    let window = window(app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(key_event(
            window,
            key_code,
            logical_key.clone(),
            None,
            state,
        ));
        app.update();
    }
}

/// Focuses `entity` and presses `key` on it.
pub fn focus_and_press(app: &mut App, entity: Entity, key_code: KeyCode, logical_key: Key) {
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(entity, bevy::input_focus::FocusCause::Navigated);
    press(app, key_code, logical_key);
}

/// Focuses the field holding component `C` and types `text` into it.
pub fn type_into<C: Component>(app: &mut App, text: &str) {
    let field = find::<C>(app);
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(field, bevy::input_focus::FocusCause::Navigated);
    let window = window(app);
    for c in text.chars() {
        let s = c.to_string();
        app.world_mut().write_message(key_event(
            window,
            KeyCode::KeyA,
            Key::Character(s.as_str().into()),
            Some(&s),
            ButtonState::Pressed,
        ));
        app.update();
    }
}

/// The text a field holds.
pub fn field_text<C: Component>(app: &mut App) -> String {
    let field = find::<C>(app);
    app.world()
        .get::<EditableText>(field)
        .expect("a text field")
        .value()
        .to_string()
}

/// Every UI string on screen, resolved.
pub fn ui_strings(app: &mut App) -> Vec<String> {
    let mut q = app.world_mut().query::<&Tr>();
    let trs: Vec<Tr> = q.iter(app.world()).cloned().collect();
    let strings = app.world().resource::<Strings>();
    trs.iter().map(|t| t.resolve(strings)).collect()
}

/// What a text node shows.
pub fn text_of(app: &mut App, entity: Entity) -> String {
    app.world()
        .get::<Text>(entity)
        .expect("a text node")
        .0
        .clone()
}

/// The texts shown by `entity` and its descendants (text spans included),
/// in tree order.
pub fn texts_under(app: &mut App, entity: Entity) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![entity];
    while let Some(e) = stack.pop() {
        let text = app
            .world()
            .get::<Text>(e)
            .map(|t| t.0.clone())
            .or_else(|| app.world().get::<TextSpan>(e).map(|t| t.0.clone()));
        if let Some(text) = text
            && !text.is_empty()
        {
            out.push(text);
        }
        if let Some(children) = app.world().get::<Children>(e) {
            stack.extend(children.iter().rev());
        }
    }
    out
}

/// A scripted server on the loopback network: the test plays the closed
/// PuyoVS server's side, packet by packet (as in puyovs-net's tests).
pub struct ScriptedServer {
    transport: LoopbackTransport,
    addr: SocketAddr,
    client: Option<PeerId>,
}

impl ScriptedServer {
    pub fn listen(net: &LoopbackNetwork, addr: &str) -> Self {
        let addr: SocketAddr = addr.parse().unwrap();
        let transport = net.listen(addr).expect("listen on the loopback network");
        Self {
            transport,
            addr,
            client: None,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The next transport event, running the app's frames meanwhile.
    fn next(&mut self, app: &mut App) -> TransportEvent {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(event) = self.transport.poll().unwrap() {
                return event;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the client"
            );
            app.update();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Waits for the client to connect and greets it with `id`.
    pub fn accept(&mut self, app: &mut App, id: u32) {
        match self.next(app) {
            TransportEvent::Connected(peer) => self.client = Some(peer),
            other => panic!("expected a connection, got {other:?}"),
        }
        self.send(ServerPacket::Connect { id });
    }

    pub fn send(&mut self, packet: ServerPacket) {
        let peer = self.client.expect("no client");
        self.transport.send(peer, &packet.encode()).unwrap();
    }

    /// A reply on a server subchannel (2 = login, 3 = register).
    pub fn reply(&mut self, subchannel: u8, text: &str) {
        self.send(ServerPacket::MesServer {
            subchannel,
            text: text.into(),
        });
    }

    /// The client's next packet.
    pub fn expect(&mut self, app: &mut App) -> ClientPacket {
        match self.next(app) {
            TransportEvent::Received { data, .. } => {
                ClientPacket::decode(&data).expect("the client sent a valid packet")
            }
            other => panic!("expected a packet, got {other:?}"),
        }
    }
}

/// The parent of the text node showing exactly `text` (a list row, a button).
pub fn parent_of_text(app: &mut App, text: &str) -> Entity {
    let mut q = app.world_mut().query::<(&Text, &ChildOf)>();
    q.iter(app.world())
        .find(|(t, _)| t.0 == text)
        .map(|(_, p)| p.parent())
        .expect("a text node with that text")
}

/// Picks "Custom server…" on the login card, once the server list has
/// arrived. The list is fetched on its own thread, and until it answers the
/// card offers only the fallback server, so picking by position earlier
/// would pick nothing.
pub fn pick_custom_server(app: &mut App) {
    use puyovs_client::servers::ServerList;
    use puyovs_client::ui::login::ServerSelect;
    use puyovs_client::ui::widgets::{Picked, Select};
    update_until(app, "the server list", |app| {
        app.world().resource::<ServerList>().fetched
    });
    let select = find::<ServerSelect>(app);
    let last = app.world().get::<Select>(select).unwrap().choices.len() - 1;
    assert_eq!(last, SERVERS.len(), "the card offers the fetched list");
    app.world_mut().trigger(Picked {
        entity: select,
        index: last,
    });
    app.update();
}

/// Picks "Custom server…" on the login card and types `addr` and the account.
pub fn fill_login_card(app: &mut App, addr: &str, user: &str, password: &str) {
    use puyovs_client::ui::login::{CustomServerInput, PasswordInput, UsernameInput};
    pick_custom_server(app);
    type_into::<CustomServerInput>(app, addr);
    type_into::<UsernameInput>(app, user);
    type_into::<PasswordInput>(app, password);
}

/// A client app signed in as `user` on the relay at `addr`, in the lobby
/// chatroom.
pub fn online_app(net: &LoopbackNetwork, data: &Path, addr: &str, user: &str) -> App {
    use puyovs_client::session::LoginRequest;
    use puyovs_client::ui::login::LoginButton;
    let mut app = app(net, data);
    fill_login_card(&mut app, addr, user, "secret");
    let connect = find_eq(&mut app, LoginButton(LoginRequest::Connect));
    activate(&mut app, connect);
    update_until(&mut app, "the lobby", |app| screen(app) == Screen::Shell);
    app
}

/// Another player on the relay, through a bare net handle.
pub struct Peer {
    pub handle: NetHandle,
    pub id: u32,
    pub name: String,
}

impl Peer {
    /// Logs `name` in at `addr`, running `app`'s frames meanwhile.
    pub fn log_in(net: &LoopbackNetwork, addr: &str, name: &str, app: &mut App) -> Self {
        use puyovs_net::{Command, Event};
        let handle = NetHandle::spawn(net.client());
        handle.send(Command::Connect {
            server: addr.into(),
            username: name.into(),
            password_md5: puyovs_net::password_md5("secret"),
        });
        let mut peer = Self {
            handle,
            id: 0,
            name: String::new(),
        };
        match peer.wait_for(app, |e| matches!(e, Event::LoggedIn { .. })) {
            Event::LoggedIn { id, name, .. } => {
                peer.id = id;
                peer.name = name;
            }
            _ => unreachable!(),
        }
        peer
    }

    /// Joins the lobby chatroom, returning who is there (itself included).
    pub fn join_lobby(&self, app: &mut App) -> Vec<puyovs_net::packet::ChannelPeer> {
        use puyovs_net::{Command, Event};
        self.handle.send(Command::JoinLobby);
        match self.wait_for(app, |e| matches!(e, Event::ChannelJoined { .. })) {
            Event::ChannelJoined { peers, .. } => peers,
            _ => unreachable!(),
        }
    }

    pub fn send(&self, command: puyovs_net::Command) {
        self.handle.send(command);
    }

    /// The next event matching `wanted`, running `app`'s frames meanwhile.
    pub fn wait_for(
        &self,
        app: &mut App,
        mut wanted: impl FnMut(&puyovs_net::Event) -> bool,
    ) -> puyovs_net::Event {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            while let Some(event) = self.handle.poll() {
                if wanted(&event) {
                    return event;
                }
            }
            assert!(Instant::now() < deadline, "timed out waiting for the peer");
            app.update();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Presses Enter on the focused entity.
pub fn press_enter(app: &mut App) {
    press(app, KeyCode::Enter, Key::Enter);
}
