//! The window: a 640×480 logical-pixel minimum (Legacy's game window), and
//! F11 to toggle fullscreen.

use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode, WindowResizeConstraints};
use std::num::NonZero;

pub const MIN_WIDTH: f32 = 640.0;
pub const MIN_HEIGHT: f32 = 480.0;

/// The primary window's starting setup. Vsync stays on (Bevy's default
/// present mode), with at most one frame queued for the display instead
/// of Bevy's two, so a move reaches the screen a frame sooner.
pub fn primary_window(title: String) -> Window {
    Window {
        title,
        desired_maximum_frame_latency: NonZero::new(1),
        resolution: (1366, 768).into(),
        resize_constraints: WindowResizeConstraints {
            min_width: MIN_WIDTH,
            min_height: MIN_HEIGHT,
            ..default()
        },
        ..default()
    }
}

/// F11 switches the primary window between windowed and borderless
/// fullscreen on its current monitor.
pub fn toggle_fullscreen(
    keys: Res<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    for mut window in &mut windows {
        window.mode = match window.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}

pub(crate) struct WindowSetupPlugin;

impl Plugin for WindowSetupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, toggle_fullscreen);
    }
}
