//! Settings › Controls (prototype `controls()`, screenshots 31-33): the 7
//! Buttons with their keyboard and gamepad Bindings, press-to-bind, "Reset
//! to defaults", "Swap confirm and cancel" and the replay player's fixed
//! shortcuts.

use super::shell::{SettingsPage, SettingsTab};
use super::theme::{self, *};
use super::widgets::{ButtonStyle, button, toggle};
use crate::controls::{Bindings, GameButton, PadBinding};
use crate::i18n::{Strings, Tr};
use crate::key_labels::KeyLabels;
use crate::rebind::{Device, Input, Rebinding};
use crate::settings::Settings;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{LetterSpacing, LineHeight};
use bevy::ui::Checked;
use bevy::ui_widgets::{Activate, Button};
use fluent_bundle::FluentArgs;

/// A Binding cell, which starts press-to-bind.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingCell {
    pub button: GameButton,
    pub device: Device,
}

#[derive(Component, Debug, Clone, Copy)]
struct CellLabel;

/// The line under the table: how to cancel while waiting, or what moved.
#[derive(Component, Debug, Clone, Copy)]
pub struct ControlsNote;

#[derive(Component, Debug, Clone, Copy)]
pub struct ResetBindings;

/// The "Swap confirm and cancel" toggle.
#[derive(Component, Debug, Clone, Copy)]
pub struct SwapToggle;

const TABLE_WIDTH: f32 = 620.0;
/// The Button and Keyboard columns' shares; Gamepad takes the rest.
const BUTTON_COLUMN: f32 = 18.0;
const KEYBOARD_COLUMN: f32 = 30.0;
const CELL_PADDING: f32 = 8.0;
const CELL_MIN_WIDTH: f32 = 90.0;
const CELL_RADIUS: f32 = 5.0;
/// The form's label column (`.form`).
const FORM_LABEL: f32 = 200.0;
/// The waiting cell fades to this and back once a second.
const PULSE_LOW: f32 = 0.3;

fn button_name(button: GameButton) -> &'static str {
    match button {
        GameButton::Up => "button-up",
        GameButton::Down => "button-down",
        GameButton::Left => "button-left",
        GameButton::Right => "button-right",
        GameButton::A => "button-a",
        GameButton::B => "button-b",
        GameButton::Start => "button-start",
    }
}

fn format(strings: &Strings, id: &str, args: &[(&str, &str)]) -> String {
    let mut fluent = FluentArgs::new();
    for (name, value) in args {
        fluent.set(*name, (*value).to_owned());
    }
    strings.format(id, Some(&fluent))
}

/// What a gamepad input is called.
fn pad_label(input: PadBinding, strings: &Strings) -> String {
    use GamepadButton::*;
    // An unnamed input's code: the driver's number for it, its kind above.
    let number = |code: u32| (code & 0xffff).to_string();
    match input {
        PadBinding::Button(button) => {
            let id = match button {
                South => "pad-south",
                East => "pad-east",
                North => "pad-north",
                West => "pad-west",
                C => "pad-c",
                Z => "pad-z",
                LeftTrigger => "pad-left-shoulder",
                RightTrigger => "pad-right-shoulder",
                LeftTrigger2 => "pad-left-trigger",
                RightTrigger2 => "pad-right-trigger",
                Select => "pad-select",
                Start => "pad-start",
                Mode => "pad-mode",
                LeftThumb => "pad-left-thumb",
                RightThumb => "pad-right-thumb",
                DPadUp => "pad-dpad-up",
                DPadDown => "pad-dpad-down",
                DPadLeft => "pad-dpad-left",
                DPadRight => "pad-dpad-right",
                Other(code) => {
                    return format(strings, "pad-other-button", &[("n", &number(code))]);
                }
            };
            strings.get(id)
        }
        PadBinding::Axis { axis, positive } => {
            let sign = if positive { "+" } else { "−" };
            let stick = |stick: &str, low: &str, high: &str| {
                let way = if positive { high } else { low };
                strings.get(&std::format!("pad-{stick}-stick-{way}"))
            };
            match axis {
                GamepadAxis::LeftStickX => stick("left", "left", "right"),
                GamepadAxis::LeftStickY => stick("left", "down", "up"),
                GamepadAxis::RightStickX => stick("right", "left", "right"),
                GamepadAxis::RightStickY => stick("right", "down", "up"),
                GamepadAxis::LeftZ => format(strings, "pad-axis-left-z", &[("sign", sign)]),
                GamepadAxis::RightZ => format(strings, "pad-axis-right-z", &[("sign", sign)]),
                GamepadAxis::Other(code) => format(
                    strings,
                    "pad-axis-other",
                    &[("n", &number(code)), ("sign", sign)],
                ),
            }
        }
    }
}

/// A cell's text while not waiting; `None` when unbound.
fn binding_label(
    cell: BindingCell,
    bindings: &Bindings,
    keys: &KeyLabels,
    strings: &Strings,
) -> Option<String> {
    match cell.device {
        Device::Keyboard => bindings
            .keyboard
            .get(cell.button)
            .map(|k| keys.label(k.0, strings)),
        Device::Gamepad => bindings.gamepad.get(cell.button).map(|p| {
            let input = pad_label(p.0, strings);
            let direction = matches!(
                cell.button,
                GameButton::Up | GameButton::Down | GameButton::Left | GameButton::Right
            );
            if direction {
                format(strings, "controls-with-stick", &[("input", &input)])
            } else {
                input
            }
        }),
    }
}

/// A column of the table: its share of the width, or the rest.
fn column(share: Option<f32>) -> Node {
    Node {
        width: share.map_or(Val::Auto, percent),
        flex_grow: if share.is_none() { 1.0 } else { 0.0 },
        flex_shrink: if share.is_none() { 1.0 } else { 0.0 },
        flex_basis: share.map_or(px(0), percent),
        min_width: px(0),
        padding: UiRect::horizontal(px(CELL_PADDING)),
        ..default()
    }
}

fn table_row(commands: &mut Commands, table: Entity, padding: f32, border: Color) -> Entity {
    commands
        .spawn((
            ChildOf(table),
            Node {
                align_items: AlignItems::Center,
                padding: UiRect::vertical(px(padding)),
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BorderColor::all(border),
        ))
        .id()
}

fn spawn_controls(
    mut commands: Commands,
    page: Single<Entity, With<SettingsPage>>,
    settings: Res<Settings>,
) {
    let root = commands
        .spawn((
            ChildOf(*page),
            DespawnOnExit(SettingsTab::Controls),
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let table = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                max_width: px(TABLE_WIDTH),
                ..default()
            },
        ))
        .id();

    let head = table_row(&mut commands, table, 6.0, CARD_BORDER);
    for (share, key) in [
        (Some(BUTTON_COLUMN), "controls-column-button"),
        (Some(KEYBOARD_COLUMN), "controls-column-keyboard"),
        (None, "controls-column-gamepad"),
    ] {
        commands.spawn((
            ChildOf(head),
            column(share),
            children![(
                Tr::new(key),
                theme::font_weight(BODY, SEMIBOLD),
                CONTROL_LINE,
                TextColor(MUTED),
            )],
        ));
    }

    for game_button in GameButton::ALL {
        let row = table_row(&mut commands, table, 7.0, ROW_BORDER);
        commands.spawn((
            ChildOf(row),
            column(Some(BUTTON_COLUMN)),
            children![(
                Tr::new(button_name(game_button)),
                theme::font_weight(BODY, STRONG),
                CONTROL_LINE,
                TextColor(TEXT),
            )],
        ));
        for (share, device) in [
            (Some(KEYBOARD_COLUMN), Device::Keyboard),
            (None, Device::Gamepad),
        ] {
            let holder = commands.spawn((ChildOf(row), column(share))).id();
            commands
                .spawn((
                    ChildOf(holder),
                    BindingCell {
                        button: game_button,
                        device,
                    },
                    Button,
                    TabIndex(0),
                    ButtonStyle::Bare,
                    Hovered::default(),
                    Node {
                        min_width: px(CELL_MIN_WIDTH),
                        padding: UiRect::axes(px(10), px(4)),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(CELL_RADIUS)),
                        ..default()
                    },
                    BackgroundColor(BAR_BG),
                    BorderColor::all(CARD_BORDER),
                    children![(
                        CellLabel,
                        Text::default(),
                        theme::font(BODY),
                        CONTROL_LINE,
                        TextColor(TEXT),
                        Pickable::IGNORE,
                    )],
                ))
                .observe(move |_: On<Activate>, mut rebinding: ResMut<Rebinding>| {
                    rebinding.start(game_button, device);
                });
        }
    }

    commands.spawn((
        ChildOf(root),
        ControlsNote,
        Text::default(),
        theme::font(SMALL),
        TextColor(MUTED),
        Node {
            margin: UiRect::top(px(12)),
            display: Display::None,
            ..default()
        },
    ));

    let actions = commands
        .spawn((
            ChildOf(root),
            Node {
                margin: UiRect::top(px(14)),
                ..default()
            },
        ))
        .id();
    commands
        .spawn((
            ChildOf(actions),
            ResetBindings,
            button(ButtonStyle::Ghost, Tr::new("controls-reset")),
        ))
        .observe(
            |_: On<Activate>, mut settings: ResMut<Settings>, mut rebinding: ResMut<Rebinding>| {
                settings.controls = Bindings::default();
                rebinding.clear();
            },
        );

    let form = commands
        .spawn((
            ChildOf(root),
            Node {
                margin: UiRect::top(px(14)),
                column_gap: px(14),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(form),
        Node {
            width: px(FORM_LABEL),
            flex_shrink: 1.0,
            min_width: px(0),
            ..default()
        },
        children![(
            Tr::new("controls-swap"),
            theme::font(BODY),
            CONTROL_LINE,
            TextColor(TEXT),
        )],
    ));
    let value = commands
        .spawn((
            ChildOf(form),
            Node {
                align_items: AlignItems::Center,
                column_gap: px(4),
                min_width: px(0),
                ..default()
            },
        ))
        .id();
    let mut swap = commands.spawn((ChildOf(value), toggle(SwapToggle)));
    if settings.swap_confirm_cancel {
        swap.insert(Checked);
    }
    commands.spawn((
        ChildOf(value),
        Tr::new("controls-swap-note"),
        theme::font(SMALL),
        TextColor(MUTED),
    ));

    commands.spawn((
        ChildOf(root),
        Tr::new("controls-replay-title"),
        theme::font_weight(HEADING, STRONG),
        LetterSpacing::Px(1.0),
        LineHeight::Px(18.0),
        TextColor(MUTED),
        Node {
            margin: UiRect::new(px(0), px(0), px(18), px(8)),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(root),
        Tr::new("controls-replay-shortcuts"),
        theme::font(SMALL),
        TextColor(MUTED),
    ));
}

/// Each cell's text and look: bound, waiting (pulsing) or unbound.
fn draw_cells(
    settings: Res<Settings>,
    rebinding: Res<Rebinding>,
    keys: Res<KeyLabels>,
    strings: Res<Strings>,
    time: Res<Time<Real>>,
    mut cells: Query<(
        &BindingCell,
        &Children,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut labels: Query<(&mut Text, &mut TextColor), With<CellLabel>>,
) {
    let phase = time.elapsed_secs() * std::f32::consts::TAU;
    let pulse = 1.0 - (1.0 - PULSE_LOW) * (1.0 - phase.cos()) / 2.0;
    for (cell, children, mut fill, mut border) in &mut cells {
        let waiting = rebinding.waiting() == Some((cell.button, cell.device));
        let bound = binding_label(*cell, &settings.controls, &keys, &strings);
        let (text, back, edge, ink) = if waiting {
            let key = match cell.device {
                Device::Keyboard => "controls-press-key",
                Device::Gamepad => "controls-press-button",
            };
            let blue = ACCENT_TEXT.with_alpha(pulse);
            (strings.get(key), BAR_BG.with_alpha(pulse), blue, blue)
        } else if let Some(label) = bound {
            (label, BAR_BG, CARD_BORDER, TEXT)
        } else {
            (strings.get("controls-unbound"), AMBER_BG, AMBER, AMBER)
        };
        fill.set_if_neq(BackgroundColor(back));
        border.set_if_neq(BorderColor::all(edge));
        for child in children {
            if let Ok((mut shown, mut color)) = labels.get_mut(*child) {
                if shown.0 != text {
                    shown.0.clone_from(&text);
                }
                color.set_if_neq(TextColor(ink));
            }
        }
    }
}

fn draw_note(
    rebinding: Res<Rebinding>,
    keys: Res<KeyLabels>,
    strings: Res<Strings>,
    mut notes: Query<(&mut Text, &mut TextColor, &mut Node), With<ControlsNote>>,
) {
    let (text, color) = match (rebinding.waiting(), rebinding.moved()) {
        (Some((_, Device::Keyboard)), _) => (strings.get("controls-wait-key"), MUTED),
        (Some((_, Device::Gamepad)), _) => (strings.get("controls-wait-button"), MUTED),
        (None, Some(moved)) => {
            let (id, input) = match moved.input {
                Input::Key(key) => ("controls-moved-key", keys.label(key, &strings)),
                Input::Pad(pad) => ("controls-moved-button", pad_label(pad, &strings)),
            };
            let from = strings.get(button_name(moved.from));
            let to = strings.get(button_name(moved.to));
            (
                format(
                    &strings,
                    id,
                    &[("input", &input), ("from", &from), ("to", &to)],
                ),
                AMBER,
            )
        }
        (None, None) => (String::new(), MUTED),
    };
    for (mut shown, mut ink, mut node) in &mut notes {
        let display = if text.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        if shown.0 != text {
            shown.0.clone_from(&text);
        }
        ink.set_if_neq(TextColor(color));
    }
}

fn save_swap(toggles: Query<Has<Checked>, With<SwapToggle>>, mut settings: ResMut<Settings>) {
    for checked in &toggles {
        if settings.swap_confirm_cancel != checked {
            settings.swap_confirm_cancel = checked;
        }
    }
}

/// Leaving the tab stops waiting and drops the "moved" note.
fn leave_controls(mut rebinding: ResMut<Rebinding>) {
    rebinding.clear();
}

pub(crate) struct ControlsScreenPlugin;

impl Plugin for ControlsScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(SettingsTab::Controls), spawn_controls)
            .add_systems(OnExit(SettingsTab::Controls), leave_controls)
            .add_systems(
                Update,
                (draw_cells, draw_note, save_swap).run_if(in_state(SettingsTab::Controls)),
            );
    }
}
