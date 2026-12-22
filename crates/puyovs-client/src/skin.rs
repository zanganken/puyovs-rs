//! The arena's art: the built-in default puyo skin and background (Legacy's
//! `Puyo/Default.png` and `Backgrounds/Forest/`, ADR 0006), and character
//! select's frames (`Data/CharSelect/`), and the attack light
//! (`Data/Light*.png`).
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
#[derive(Resource, Debug, Clone)]
pub struct ArenaSkin {
    pub puyo: Option<Handle<Image>>,
    /// Where a quadruplet half turns, pixels from its left edge, read from
    /// the sheet as Legacy does (`Game::loadImages`).
    pub quad_centre: f32,
    pub background: Background,
    pub char_select: CharSelectArt,
    /// The fever field's background, 30 frames (`Data/Fever/f0-29.png`).
    pub fever_back: Vec<Handle<Image>>,
    /// The end-of-match menu's entries (`Data/Menu/menu<i><j>.png`, 200×40):
    /// Rematch, Select Character, Quit; `[i][0]` idle, `[i][1]` selected.
    pub menu: [[Option<Handle<Image>>; 2]; 3],
    pub light: LightArt,
}

/// The attack and defence light's images (Legacy `Data/Light.png`,
/// `Light_s.png`, `Light_hit.png`).
#[derive(Debug, Clone, Default)]
pub struct LightArt {
    /// The flying light (128×128).
    pub ball: Option<Handle<Image>>,
    /// A piece of its tail (24×24).
    pub tail: Option<Handle<Image>>,
    /// The star where it lands (96×96).
    pub hit: Option<Handle<Image>>,
}

impl Default for ArenaSkin {
    fn default() -> Self {
        Self {
            puyo: None,
            quad_centre: DEFAULT_QUAD_CENTRE,
            background: Background::default(),
            char_select: CharSelectArt::default(),
            fever_back: Vec::new(),
            menu: Default::default(),
            light: LightArt::default(),
        }
    }
}

/// A quadruplet's pivot when the sheet has none to read.
pub const DEFAULT_QUAD_CENTRE: f32 = 32.0;

/// `Game::loadImages`: the first column from the right, scanning left
/// from x 352 on row 448, whose pixel is more than 50 opaque.
pub fn quad_centre(sheet: &Image) -> f32 {
    for i in 0..32u32 {
        if let Ok(c) = sheet.get_color_at(352 - i, 448)
            && c.alpha() * 255.0 > 50.0
        {
            return (32 - i) as f32;
        }
    }
    DEFAULT_QUAD_CENTRE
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
    /// The chain word: digits 0-9, 20×42 each, then "Chain!" (90×42).
    pub chain: Option<Handle<Image>>,
    pub win: Option<Handle<Image>>,
    pub lose: Option<Handle<Image>>,
    /// The fever gauge's lights (160×80: four sizes, glows below).
    pub fever_gauge: Option<Handle<Image>>,
    /// Fever time digits, 20×28 each.
    pub fever_counter: Option<Handle<Image>>,
    /// READY and GO at the start of a round (`Animation/ready.png`,
    /// `Animation/go.png`).
    pub ready: Option<Handle<Image>>,
    pub go: Option<Handle<Image>>,
}

/// The built-in skin and background.
pub const DEFAULT_PUYO: &str = "Puyo/Default.png";
pub const DEFAULT_BACKGROUND: &str = "Backgrounds/Forest";
pub const CHAR_SELECT: &str = "Data/CharSelect";
pub const FEVER_BACK: &str = "Data/Fever";
pub const MENU: &str = "Data/Menu";
pub const DATA: &str = "Data";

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
            chain: image("chain.png"),
            win: image("win.png"),
            lose: image("lose.png"),
            fever_gauge: image("fgauge.png"),
            fever_counter: image("fcounter.png"),
            ready: image("Animation/ready.png"),
            go: image("Animation/go.png"),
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
        let fever = folder.join(FEVER_BACK);
        let fever_back = (0..30)
            .map_while(|i| load_png(&fever.join(format!("f{i}.png")), images))
            .collect();
        let menu_dir = folder.join(MENU);
        let menu = std::array::from_fn(|i| {
            std::array::from_fn(|j| load_png(&menu_dir.join(format!("menu{i}{j}.png")), images))
        });
        let data = folder.join(DATA);
        let light = LightArt {
            ball: load_png(&data.join("Light.png"), images),
            tail: load_png(&data.join("Light_s.png"), images),
            hit: load_png(&data.join("Light_hit.png"), images),
        };
        let puyo = load_png(&folder.join(DEFAULT_PUYO), images);
        let quad_centre = puyo
            .as_ref()
            .and_then(|h| images.get(h))
            .map_or(DEFAULT_QUAD_CENTRE, quad_centre);
        Self {
            puyo,
            quad_centre,
            background,
            char_select,
            fever_back,
            menu,
            light,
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
