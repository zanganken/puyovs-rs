//! The font setup (font spike #36, ADR 0009).
//!
//! 1. Inter, the bundled OFL Latin UI font, is the default font of every
//!    text node.
//! 2. Whatever Inter lacks falls back to the system fonts through Parley
//!    (`bevy/system_font_discovery`).
//! 3. Noto Sans CJK SC comes last, on every OS, for the CJK scripts: it is
//!    appended to Parley's fallback list for Han, kana, Hangul and Bopomofo,
//!    after the system's own choice.
//!
//! Noto Sans CJK SC is 16 MB, so it isn't committed: `cargo xtask
//! fetch-assets` fetches it (pinned, with a SHA-256) into `fonts/`, and
//! packages ship it beside the program with its licence. Without it the
//! client still runs, with system fallback only.

use bevy::prelude::*;
use bevy::text::FontCx;
use fontique::Script;
use std::path::{Path, PathBuf};

/// Inter (SIL OFL 1.1, see `assets/fonts/Inter-OFL.txt`).
const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-VariableFont.ttf");

/// The folder holding the fetched fonts, beside the program or at the
/// workspace root of a dev checkout.
pub const FONTS_DIR: &str = "fonts";

/// The last fallback font's file inside [`FONTS_DIR`].
pub const CJK_FALLBACK_FILE: &str = "NotoSansCJKsc-Regular.otf";

/// Its family name, as the font names itself.
pub const CJK_FALLBACK_FAMILY: &str = "Noto Sans CJK SC";

/// The scripts whose fallback list ends with the CJK font.
pub const CJK_SCRIPTS: [Script; 5] = [
    Script::from_bytes(*b"Hani"),
    Script::from_bytes(*b"Hira"),
    Script::from_bytes(*b"Kana"),
    Script::from_bytes(*b"Hang"),
    Script::from_bytes(*b"Bopo"),
];

/// First existing CJK fallback font among: `fonts/` next to the executable
/// (an install), and `fonts/` at the workspace root (a dev checkout).
pub fn locate_cjk_fallback(exe_dir: Option<&Path>, dev_root: Option<&Path>) -> Option<PathBuf> {
    exe_dir
        .into_iter()
        .chain(dev_root)
        .map(|d| d.join(FONTS_DIR).join(CJK_FALLBACK_FILE))
        .find(|p| p.is_file())
}

/// [`locate_cjk_fallback`] for this executable and checkout.
pub fn find_cjk_fallback() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned));
    let dev_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    locate_cjk_fallback(exe_dir.as_deref(), Some(&dev_root))
}

/// The loaded CJK fallback font. The resource holds the font's only strong
/// handle, so it lives as long as the app: dropping it removes the asset,
/// and Bevy then clears Parley's collection, fallbacks included.
#[derive(Resource)]
struct PendingCjkFallback(#[allow(dead_code)] Handle<Font>);

/// Makes Inter the default font (the font of `TextFont::default()`).
fn install_ui_font(mut fonts: ResMut<Assets<Font>>) {
    fonts
        .insert(AssetId::default(), Font::from_bytes(INTER.to_vec()))
        .expect("the default font slot is free");
}

fn load_cjk_fallback(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let Some(path) = find_cjk_fallback() else {
        warn!(
            "{CJK_FALLBACK_FILE} not found; CJK text relies on system fonts only (run `cargo xtask fetch-assets`)"
        );
        return;
    };
    match std::fs::read(&path) {
        Ok(bytes) => {
            info!("CJK fallback font: {}", path.display());
            commands.insert_resource(PendingCjkFallback(fonts.add(Font::from_bytes(bytes))));
        }
        Err(e) => warn!("cannot read {}: {e}", path.display()),
    }
}

/// Appends the CJK font to each CJK script's fallback list, after the
/// families the system picked, once it is in the collection, and again if
/// the collection is ever rebuilt without it.
fn append_cjk_fallback(mut font_cx: ResMut<FontCx>) {
    let collection = &mut font_cx.bypass_change_detection().context.collection;
    let Some(noto) = collection.family_id(CJK_FALLBACK_FAMILY) else {
        return;
    };
    for script in CJK_SCRIPTS {
        let mut families: Vec<_> = collection.fallback_families(script).collect();
        if !families.contains(&noto) {
            families.push(noto);
            collection.set_fallbacks(script, families.into_iter());
        }
    }
}

pub struct FontsPlugin;

impl Plugin for FontsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, (install_ui_font, load_cjk_fallback))
            .add_systems(
                PostUpdate,
                append_cjk_fallback
                    .run_if(resource_exists::<PendingCjkFallback>)
                    .after(bevy::text::load_font_assets_into_font_collection),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_font(root: &Path) -> PathBuf {
        let dir = root.join(FONTS_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(CJK_FALLBACK_FILE);
        std::fs::write(&file, b"font").unwrap();
        file
    }

    #[test]
    fn the_installed_font_beats_the_checkouts() {
        let (exe, dev) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (x, d) = (with_font(exe.path()), with_font(dev.path()));
        assert_eq!(
            locate_cjk_fallback(Some(exe.path()), Some(dev.path())),
            Some(x)
        );
        assert_eq!(locate_cjk_fallback(None, Some(dev.path())), Some(d));
    }

    #[test]
    fn no_font_anywhere_is_none() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            locate_cjk_fallback(Some(root.path()), Some(root.path())),
            None
        );
    }
}
