//! Font spike (#36): `cargo run -p puyovs-client --example font_spike`
//! Opens a window showing one line of Latin, kana, Hangul, Hanzi and Arabic.
use bevy::prelude::*;
use puyovs_client::font_spike::FontSpikePlugin;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "font spike".into(),
            resolution: (900, 120).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(FontSpikePlugin);
    puyovs_client::debug_tools(&mut app);
    app.run();
}
