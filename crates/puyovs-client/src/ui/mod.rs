//! The client's screens, after the reference prototype (#14).

pub mod arena;
pub mod charselect;
pub mod controls;
pub mod dock;
pub mod end_menu;
pub mod icons;
pub mod login;
pub mod offline;
pub mod pixels;
pub mod play;
pub mod ready_go;
pub mod rooms;
pub mod scroll;
pub mod shell;
pub mod theme;
pub mod widgets;

use bevy::prelude::*;

/// The UI camera, and the clear colour behind everything.
fn spawn_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

pub(crate) struct UiScreensPlugin;

impl Plugin for UiScreensPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(theme::APP_BG))
            .add_plugins((
                widgets::WidgetsPlugin,
                scroll::ScrollPlugin,
                login::LoginCardPlugin,
                shell::ShellPlugin,
                dock::DockPlugin,
                play::PlayPlugin,
                rooms::RoomsPlugin,
                arena::ArenaPlugin,
                ready_go::ReadyGoPlugin,
                end_menu::EndMenuPlugin,
                charselect::CharSelectPlugin,
                offline::OfflineScreenPlugin,
                controls::ControlsScreenPlugin,
            ))
            .add_systems(PreStartup, (spawn_camera, icons::draw_icons));
    }
}
