//! The reference prototype's shared tokens (#14): colours, type sizes and
//! the shell's geometry. Later screens take their look from here.

use bevy::prelude::*;

const fn rgb(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Surfaces.
pub const APP_BG: Color = rgb(0x1d2127);
/// Top bar, rail, inputs.
pub const BAR_BG: Color = rgb(0x15181d);
pub const DOCK_BG: Color = rgb(0x181b20);
/// Cards, the login card, modal cards.
pub const CARD_BG: Color = rgb(0x252b33);
/// Selected row, active rail item, active vtab.
pub const SELECTED_BG: Color = rgb(0x2b3440);
pub const HOVER_BG: Color = rgb(0x232830);

// Borders.
/// Bars, dock, panels.
pub const BAR_BORDER: Color = rgb(0x2c323b);
/// Cards, inputs, ghost buttons' fill.
pub const CARD_BORDER: Color = rgb(0x323a45);

// Scrollbars: thin, no track.
pub const SCROLLBAR_THUMB: Color = rgb(0x3a4250);
/// While the pointer is over the scrolling area.
pub const SCROLLBAR_THUMB_HOVER: Color = rgb(0x566074);

// Text.
pub const TEXT: Color = rgb(0xdfe3ea);
pub const MUTED: Color = rgb(0x8a94a3);

// Accents and status.
pub const ACCENT: Color = rgb(0x3a7bd5);
pub const ACCENT_TEXT: Color = rgb(0x7fb8ff);
pub const ONLINE: Color = rgb(0x44cc44);
pub const ERROR: Color = rgb(0xe07a6a);
pub const AMBER: Color = rgb(0xe0b050);
/// Behind amber text: an unbound Binding cell.
pub const AMBER_BG: Color = rgb(0x3a3018);
/// Ready and "you" text.
pub const GREEN: Color = rgb(0x6fcf8a);
/// Row dividers.
pub const ROW_BORDER: Color = rgb(0x262c34);
/// Text on the amber badge.
pub const ON_AMBER: Color = rgb(0x222222);
pub const WHITE: Color = Color::WHITE;

/// Opacity of inactive rail items and the top bar's gear.
pub const DIM: f32 = 0.6;
/// Opacity of disabled buttons.
pub const DISABLED: f32 = 0.5;

// Type scale (px).
pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 12.0;
/// Chat lines and the Users list.
pub const CHAT: f32 = 13.0;
/// Section headings (`h2`): uppercase, letter-spaced, muted.
pub const HEADING: f32 = 13.0;
/// Member list headers, counts, badges.
pub const TINY: f32 = 11.0;
pub const RAIL_LABEL: f32 = 10.0;
pub const RAIL_ICON: f32 = 20.0;
pub const LOGIN_BRAND: f32 = 22.0;
pub const BOLD: u16 = 800;
pub const SEMIBOLD: u16 = 600;
/// `<b>`: names in chat, chatroom names.
pub const STRONG: u16 = 700;

// Radii (px).
pub const BUTTON_RADIUS: f32 = 6.0;
pub const LOGIN_CARD_RADIUS: f32 = 10.0;
pub const RAIL_ITEM_RADIUS: f32 = 8.0;

// Shell geometry (px).
pub const TOP_BAR_HEIGHT: f32 = 44.0;
pub const RAIL_WIDTH: f32 = 64.0;
pub const RAIL_ITEM_WIDTH: f32 = 56.0;
/// The dock is `clamp(240px, 24vw, 340px)` wide.
pub const DOCK_MIN_WIDTH: f32 = 240.0;
pub const DOCK_WIDTH_VW: f32 = 24.0;
pub const DOCK_MAX_WIDTH: f32 = 340.0;
/// The collapsed dock's strip.
pub const DOCK_COLLAPSED_WIDTH: f32 = 40.0;
/// The main panel's padding: 16px 20px, or 12px all round in windows
/// narrower than [`NARROW_WINDOW`].
pub const MAIN_PADDING: (f32, f32) = (16.0, 20.0);
pub const MAIN_PADDING_NARROW: f32 = 12.0;
pub const NARROW_WINDOW: f32 = 760.0;
pub const LOGIN_CARD_WIDTH: f32 = 360.0;
pub const LOGIN_CARD_PADDING: f32 = 26.0;

/// A `TextFont` of `size` px at the default weight.
pub fn font(size: f32) -> TextFont {
    TextFont::from_font_size(size)
}

/// A `TextFont` of `size` px at `weight`.
pub fn font_weight(size: f32, weight: u16) -> TextFont {
    TextFont {
        weight: bevy::text::FontWeight(weight),
        ..TextFont::from_font_size(size)
    }
}

/// Line height of text in controls (buttons, fields, selects): the
/// prototype's `line-height: normal` for 14px text, which makes a field 36px
/// and a button 33px tall.
pub const CONTROL_LINE: bevy::text::LineHeight = bevy::text::LineHeight::Px(19.0);
