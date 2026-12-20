//! The login card's server list: the community's `servers.txt`, fetched off
//! the UI thread at startup, with bayoen.fr until (or unless) it arrives.

use bevy::prelude::*;
use puyovs_net::server_list::{FALLBACK_SERVER, SERVER_LIST_URL, fetch_server_list};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, Receiver};

type Fetch = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Where the server list comes from. The app's default fetches
/// `servers.txt`; tests insert a fixed list before [`crate::ClientPlugin`].
#[derive(Resource)]
pub struct ServerListSource(Fetch);

impl ServerListSource {
    pub fn new(fetch: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Self {
        Self(Arc::new(fetch))
    }

    /// The community list, blocking up to 10 s (it runs on its own thread).
    pub fn community() -> Self {
        Self::new(|| fetch_server_list(SERVER_LIST_URL))
    }
}

/// The servers the login card offers, in list order.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct ServerList {
    pub servers: Vec<String>,
    /// False until the fetch has answered.
    pub fetched: bool,
}

impl Default for ServerList {
    fn default() -> Self {
        Self {
            servers: vec![FALLBACK_SERVER.to_owned()],
            fetched: false,
        }
    }
}

#[derive(Resource)]
struct PendingServerList(Mutex<Receiver<Vec<String>>>);

fn start_fetch(mut commands: Commands, source: Res<ServerListSource>) {
    let (tx, rx) = mpsc::channel();
    let fetch = Arc::clone(&source.0);
    let spawned = std::thread::Builder::new()
        .name("server-list".into())
        .spawn(move || {
            let _ = tx.send(fetch());
        });
    if let Err(e) = spawned {
        warn!("cannot fetch the server list: {e}");
        return;
    }
    commands.insert_resource(PendingServerList(Mutex::new(rx)));
}

fn receive_list(
    mut commands: Commands,
    pending: Res<PendingServerList>,
    mut list: ResMut<ServerList>,
) {
    let received = pending.0.lock().expect("server list lock").try_recv();
    match received {
        Ok(servers) => {
            info!("server list: {}", servers.join(", "));
            *list = ServerList {
                servers,
                fetched: true,
            };
            commands.remove_resource::<PendingServerList>();
        }
        Err(mpsc::TryRecvError::Empty) => {}
        Err(mpsc::TryRecvError::Disconnected) => {
            list.fetched = true;
            commands.remove_resource::<PendingServerList>();
        }
    }
}

pub(crate) struct ServersPlugin;

impl Plugin for ServersPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<ServerListSource>() {
            app.insert_resource(ServerListSource::community());
        }
        app.init_resource::<ServerList>()
            .add_systems(Startup, start_fetch)
            .add_systems(
                PreUpdate,
                receive_list.run_if(resource_exists::<PendingServerList>),
            );
    }
}
