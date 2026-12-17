//! The Bevy client app.

use bevy::prelude::*;

pub mod font_spike;

pub mod content;

/// Text shown in the window: the app's own semver, from the workspace.
pub fn version_label() -> String {
    format!("PuyoVS {}", puyovs_core::VERSION)
}

/// Marks the on-screen version text.
#[derive(Component)]
pub struct VersionLabel;

fn spawn_version_label(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        VersionLabel,
        Text::new(version_label()),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            ..default()
        },
    ));
}

/// Core client plugin: everything except window/rendering setup.
pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Startup,
            (spawn_version_label, content::insert_builtin_content),
        );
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
pub fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: version_label(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(ClientPlugin);
    debug_tools(&mut app);
    app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_shows_workspace_semver() {
        assert_eq!(version_label(), "PuyoVS 0.1.0");
    }

    #[test]
    fn plugin_starts_without_the_built_in_content_folder() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(ClientPlugin);
        app.update();
        assert!(
            app.world()
                .get_resource::<content::BuiltinContentFolder>()
                .is_some()
        );
    }

    #[test]
    fn startup_spawns_version_text() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(ClientPlugin);
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Text, With<VersionLabel>>();
        let texts: Vec<_> = q.iter(app.world()).map(|t| t.0.clone()).collect();
        assert_eq!(texts, vec!["PuyoVS 0.1.0".to_string()]);
    }
}
