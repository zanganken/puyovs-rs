//! The arena's art: the built-in default puyo skin and background (Legacy's
//! `Puyo/Default.png` and `Backgrounds/Forest/`, ADR 0006), and character
//! select's frames (`Data/CharSelect/`).
//!
//! Without a built-in Content Folder (tests, a checkout that never fetched
//! the assets) every image is `None` and the arena draws the reference
//! prototype's placeholder look instead. Settings › Skins (#64) will pick
//! other skins and backgrounds from the Content Folders.

use crate::content::BuiltinContentFolder;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use std::path::Path;

/// The puyo skin in use (a 512×512 sheet on a 32 px grid) and the
/// background's images.
#[derive(Resource, Debug, Clone, Default)]
pub struct ArenaSkin {
    pub puyo: Option<Handle<Image>>,
    pub background: Background,
    pub char_select: CharSelectArt,
}

/// Character select's frames (Legacy `Data/CharSelect/`). Character art
/// itself (icons, portraits, names) comes from character Bundles (#64,
/// #65); without one a slot is drawn as a placeholder.
#[derive(Debug, Clone, Default)]
pub struct CharSelectArt {
    /// A grid cell's frame (67×56).
    pub holder: Option<Handle<Image>>,
    /// A player's cursor (67×56).
    pub cursor: Option<Handle<Image>>,
    /// The drop-pattern pieces (112×24: doublet 16 wide, then triplet,
    /// mirrored triplet, quadruplet and big, 24 wide each).
    pub dropset: Option<Handle<Image>>,
    /// The banner under a name (256×48).
    pub name_holder: Option<Handle<Image>>,
    /// Digits 0-9 then P, 24×32 each.
    pub player_number: Option<Handle<Image>>,
}

/// A background folder's images (`Backgrounds/<Name>/`).
#[derive(Debug, Clone, Default)]
pub struct Background {
    /// 640×480 behind everything.
    pub back: Option<Handle<Image>>,
    /// Behind the local player's field and the opponents' (192×336).
    pub field1: Option<Handle<Image>>,
    pub field2: Option<Handle<Image>>,
    /// Frames around the fields (218×374), centred on them.
    pub border1: Option<Handle<Image>>,
    pub border2: Option<Handle<Image>>,
    /// Next-piece holders (65×124): R for the local player, L for the others.
    pub next_r: Option<Handle<Image>>,
    pub next_l: Option<Handle<Image>>,
    /// Score digits: 0-9 then ×, 20×34 each.
    pub score: Option<Handle<Image>>,
    pub win: Option<Handle<Image>>,
    pub lose: Option<Handle<Image>>,
}

/// The built-in skin and background.
pub const DEFAULT_PUYO: &str = "Puyo/Default.png";
pub const DEFAULT_BACKGROUND: &str = "Backgrounds/Forest";
pub const CHAR_SELECT: &str = "Data/CharSelect";

/// Decodes the PNG at `path` into `images`, or logs why it can't.
fn load_png(path: &Path, images: &mut Assets<Image>) -> Option<Handle<Image>> {
    let bytes = std::fs::read(path)
        .map_err(|e| warn!("cannot read {}: {e}", path.display()))
        .ok()?;
    let image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| warn!("cannot decode {}: {e}", path.display()))
    .ok()?;
    Some(images.add(image))
}

impl ArenaSkin {
    /// The skin and background in `folder`.
    pub fn load(folder: &Path, images: &mut Assets<Image>) -> Self {
        let bg = folder.join(DEFAULT_BACKGROUND);
        let mut image = |name: &str| load_png(&bg.join(name), images);
        let background = Background {
            back: image("back.png"),
            field1: image("field1.png"),
            field2: image("field2.png"),
            border1: image("border1.png"),
            border2: image("border2.png"),
            next_r: image("nextR.png"),
            next_l: image("nextL.png"),
            score: image("score.png"),
            win: image("win.png"),
            lose: image("lose.png"),
        };
        let cs = folder.join(CHAR_SELECT);
        let mut image = |name: &str| load_png(&cs.join(name), images);
        let char_select = CharSelectArt {
            holder: image("charHolder.png"),
            cursor: image("charSelect.png"),
            dropset: image("dropset.png"),
            name_holder: image("nameHolder.png"),
            player_number: image("playernumber.png"),
        };
        Self {
            puyo: load_png(&folder.join(DEFAULT_PUYO), images),
            background,
            char_select,
        }
    }
}

fn load_skin(
    folder: Res<BuiltinContentFolder>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let skin = match &folder.0 {
        Some(path) => ArenaSkin::load(path, &mut images),
        None => ArenaSkin::default(),
    };
    commands.insert_resource(skin);
}

pub(crate) struct SkinPlugin;

impl Plugin for SkinPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ArenaSkin>()
            .add_systems(Startup, load_skin);
    }
}
