//! The thin Bevy plugin over `puyovs-net`.
//!
//! [`Net`] owns the [`NetHandle`], started on first use. Every frame, [`poll_net`] drains the handle's events
//! into [`NetEvent`] messages in `PreUpdate`, so any system in `Update` can
//! read them; systems send with [`Net::send`].

use bevy::prelude::*;
use puyovs_net::{Command, Event, NetHandle};
use std::sync::Mutex;

type Connect = Box<dyn Fn() -> std::io::Result<NetHandle> + Send + Sync>;

/// The app's net handle. The network thread starts on the first
/// [`Net::send`], so an offline session never opens a socket.
///
/// The app's default uses a real ENet host; tests insert one over the
/// loopback Transport ([`Net::new`]) before [`crate::ClientPlugin`].
#[derive(Resource)]
pub struct Net {
    connect: Connect,
    handle: Mutex<Option<NetHandle>>,
}

impl Net {
    /// A net handle started by `connect` when first needed.
    pub fn new(connect: impl Fn() -> std::io::Result<NetHandle> + Send + Sync + 'static) -> Self {
        Self {
            connect: Box::new(connect),
            handle: Mutex::new(None),
        }
    }

    /// Real ENet.
    pub fn enet() -> Self {
        Self::new(NetHandle::enet)
    }

    /// Sends `command`, starting the network thread first if needed. Returns
    /// the error if the thread can't be started (no socket).
    pub fn send(&self, command: Command) -> std::io::Result<()> {
        let mut handle = self.handle.lock().expect("net handle lock");
        if handle.is_none() {
            *handle = Some((self.connect)()?);
        }
        handle.as_ref().expect("started above").send(command);
        Ok(())
    }

    fn poll(&self) -> Option<Event> {
        self.handle
            .lock()
            .expect("net handle lock")
            .as_ref()?
            .poll()
    }
}

/// Something that happened on the network, as a Bevy message.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct NetEvent(pub Event);

/// Drains every waiting net event into [`NetEvent`] messages.
pub fn poll_net(net: Res<Net>, mut out: MessageWriter<NetEvent>) {
    while let Some(event) = net.poll() {
        out.write(NetEvent(event));
    }
}

/// Where [`poll_net`] runs, in `PreUpdate`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PollNetSystems;

pub(crate) struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<Net>() {
            app.insert_resource(Net::enet());
        }
        app.add_message::<NetEvent>()
            .add_systems(PreUpdate, poll_net.in_set(PollNetSystems));
    }
}
