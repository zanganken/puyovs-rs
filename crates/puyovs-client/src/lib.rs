//! The Bevy client app.
//!
//! [`ClientPlugin`] is everything but the platform: tests run it headless
//! over a loopback net handle and a temporary data folder ([`net::Net`] and
//! [`data::DataFolder`] inserted first). [`build_app`] adds the window,
//! rendering and fonts.

use bevy::prelude::*;

pub mod charselect;
pub mod chat;
pub mod content;
pub mod controls;
pub mod cpu;
pub mod data;
pub mod effects;
pub mod end_menu;
pub mod fonts;
pub mod i18n;
pub mod key_labels;
pub mod net;
pub mod play;
pub mod ready_go;
pub mod rebind;
pub mod servers;
pub mod session;
pub mod settings;
pub mod show;
pub mod skin;
pub mod ui;
pub mod window;

/// The window title: the app's own semver, from the workspace.
pub fn version_label() -> String {
    format!("PuyoVS {}", puyovs_core::VERSION)
}

/// Core client plugin: everything except window, rendering and fonts.
///
/// Before adding it, a test may insert a [`data::DataFolder`], a [`net::Net`]
/// and a [`servers::ServerListSource`]; otherwise the real ones are used.
pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<data::DataFolder>() {
            app.insert_resource(data::DataFolder::find());
        }
        let folder = app.world().resource::<data::DataFolder>().clone();
        app.insert_resource(settings::Settings::load(&folder.settings_file()))
            .add_plugins((
                i18n::I18nPlugin,
                chat::ChatPlugin,
                net::NetPlugin,
                servers::ServersPlugin,
                session::SessionPlugin,
                window::WindowSetupPlugin,
                ui::UiScreensPlugin,
                controls::ControlsPlugin,
                key_labels::KeyLabelsPlugin,
                rebind::RebindPlugin,
                play::PlayPlugin,
                skin::SkinPlugin,
            ))
            .add_plugins(bevy::input_focus::tab_navigation::TabNavigationPlugin)
            .add_systems(
                PreStartup,
                (data::create_folders, content::insert_builtin_content),
            )
            .add_systems(Last, settings::save_settings);
    }
}

/// Debug-only tooling: BRP and `bevy_brp_extras`. Compiled out of release builds.
#[cfg(all(debug_assertions, feature = "brp"))]
pub fn debug_tools(app: &mut App) {
    // Adds RemotePlugin + RemoteHttpPlugin itself; listens on 127.0.0.1:15702
    // (override with BRP_EXTRAS_PORT).
    app.add_plugins(bevy_brp_extras::BrpExtrasPlugin::default());
}

#[cfg(not(all(debug_assertions, feature = "brp")))]
pub fn debug_tools(_app: &mut App) {}

/// Build the full app (windowed).
///
/// Pipelined rendering is off: it draws each frame while the next one
/// already runs, which shows every move a frame later. Input feel matters
/// more here than the frame time it saves, as the arena is light to draw.
pub fn build_app() -> App {
    use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .build()
            .disable::<PipelinedRenderingPlugin>()
            .set(WindowPlugin {
                primary_window: Some(window::primary_window(version_label())),
                ..default()
            }),
    )
    .add_plugins((
        fonts::FontsPlugin,
        ClientPlugin,
        key_labels::SystemLayoutPlugin,
    ));
    debug_tools(&mut app);
    app
}
