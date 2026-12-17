//! Font spike (#36): one line mixing Latin, kana, Hangul, Hanzi and Arabic,
//! drawn with the bundled OFL Latin UI font (Inter) plus Parley's system-font
//! fallback (`bevy/system_font_discovery`) for everything Inter lacks.

use bevy::prelude::*;

/// Inter (SIL OFL 1.1, see `assets/fonts/Inter-OFL.txt`), the bundled Latin UI font.
const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-VariableFont.ttf");

/// The test line: Latin, kana, Hangul, Hanzi, Arabic (each script named by its sample).
pub const SPIKE_LINE: &str = "PuyoVS ぷよぷよ ひらがな カタカナ 한국어 漢字 汉字 العربية";

/// Marks the spike text node.
#[derive(Component)]
pub struct FontSpikeLine;

fn spawn_spike_line(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let inter = fonts.add(Font::from_bytes(INTER.to_vec()));
    commands.spawn(Camera2d);
    commands.spawn((
        FontSpikeLine,
        Text::new(SPIKE_LINE),
        TextFont {
            font: FontSource::Handle(inter),
            font_size: FontSize::Px(28.0),
            ..default()
        },
        TextColor(Color::srgb_u8(0xdf, 0xe3, 0xea)),
        Node {
            position_type: PositionType::Absolute,
            left: px(24),
            top: px(24),
            ..default()
        },
    ));
}

/// Shows [`SPIKE_LINE`] in the window. Add alongside `DefaultPlugins`.
pub struct FontSpikePlugin;

impl Plugin for FontSpikePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb_u8(0x1d, 0x21, 0x27)))
            .add_systems(Startup, spawn_spike_line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(range: std::ops::RangeInclusive<char>) -> bool {
        SPIKE_LINE.chars().any(|c| range.contains(&c))
    }

    #[test]
    fn line_mixes_all_five_scripts() {
        assert!(SPIKE_LINE.chars().any(|c| c.is_ascii_alphabetic()), "latin");
        assert!(has('\u{3040}'..='\u{309f}'), "hiragana");
        assert!(has('\u{30a0}'..='\u{30ff}'), "katakana");
        assert!(has('\u{ac00}'..='\u{d7af}'), "hangul");
        assert!(has('\u{4e00}'..='\u{9fff}'), "han");
        assert!(has('\u{0600}'..='\u{06ff}'), "arabic");
    }

    #[test]
    fn plugin_spawns_the_line() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .add_plugins(FontSpikePlugin);
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Text, With<FontSpikeLine>>();
        let t: Vec<_> = q.iter(app.world()).map(|t| t.0.clone()).collect();
        assert_eq!(t, vec![SPIKE_LINE.to_string()]);
    }
}
