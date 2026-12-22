//! The shell's widgets in the prototype's look: buttons, text fields (with
//! IME, placeholders and password masking), a checkbox and a select.
//!
//! Behaviour comes from `bevy::ui_widgets` (Button, Checkbox, TextInput over
//! EditableText); this module adds the looks and what Bevy's text field
//! lacks.

use super::icons::{Icon, Icons};
use super::theme::{self, *};
use crate::i18n::Tr;
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, EditableTextSystems, FontCx, LayoutCx, TextEdit};
use bevy::ui::{Checked, InteractionDisabled};
use bevy::ui_widgets::{Activate, Button, Checkbox, TextInput, checkbox_self_update};

/// A button's look.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Blue: the screen's main action.
    Primary,
    /// Slate: secondary actions.
    Ghost,
    /// Text only (rail items, tabs, the gear): no fill of its own.
    Bare,
}

/// How much a hovered button lightens (the prototype has no hover look; this
/// keeps it subtle).
const HOVER_MIX: f32 = 0.06;

impl ButtonStyle {
    fn fill(self, hovered: bool) -> Color {
        match (self, hovered) {
            (ButtonStyle::Primary, false) => ACCENT,
            (ButtonStyle::Primary, true) => ACCENT.mix(&WHITE, HOVER_MIX),
            (ButtonStyle::Ghost, false) => CARD_BORDER,
            (ButtonStyle::Ghost, true) => CARD_BORDER.mix(&WHITE, HOVER_MIX),
            (ButtonStyle::Bare, _) => Color::NONE,
        }
    }
}

/// A full-width button labelled with a UI string.
pub fn button(style: ButtonStyle, label: Tr) -> impl Bundle {
    (
        Button,
        TabIndex(0),
        style,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(14), px(7)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(BUTTON_RADIUS)),
            ..default()
        },
        BackgroundColor(style.fill(false)),
        children![(label, theme::font(BODY), CONTROL_LINE, TextColor(WHITE))],
    )
}

/// Hover and disabled looks of [`button`]s.
fn style_buttons(
    mut buttons: Query<(
        &ButtonStyle,
        &Hovered,
        Has<InteractionDisabled>,
        &mut BackgroundColor,
        &Children,
    )>,
    mut labels: Query<&mut TextColor>,
) {
    for (style, hovered, disabled, mut fill, children) in &mut buttons {
        // A bare button's fill belongs to its screen (the active rail item,
        // a selected tab, a hovered row).
        if *style == ButtonStyle::Bare {
            continue;
        }
        let alpha = if disabled { DISABLED } else { 1.0 };
        let color = style
            .fill(hovered.0 && !disabled)
            .with_alpha(style.fill(false).alpha() * alpha);
        fill.set_if_neq(BackgroundColor(color));
        for child in children {
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(WHITE.with_alpha(alpha)));
            }
        }
    }
}

/// The frame of a text field or select: `.field-in`.
fn field_frame() -> (Node, BackgroundColor, BorderColor) {
    (
        Node {
            width: percent(100),
            padding: UiRect::axes(px(9), px(8)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(BUTTON_RADIUS)),
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(BAR_BG),
        BorderColor::all(CARD_BORDER),
    )
}

/// A text field's frame. Its child with [`TextInput`] holds the text.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct TextField;

/// The placeholder shown while a field is empty (a child of the
/// [`TextField`]; screens may change its [`Tr`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct Placeholder;

/// A text field's look. The login card and Settings use the default; the chat
/// dock's input and Users filter take the prototype's dock styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldLook {
    /// `.field-in`: dark inset with a grey border.
    #[default]
    Default,
    /// The dock's message input (`.input`): a card-coloured box with no
    /// border until focused, 8px from the dock's edges.
    Chat,
    /// The Users tab's filter (`.mfind`): smaller, 12px text.
    Filter,
}

/// The border a [`TextField`] shows while not focused, if not the default
/// grey.
#[derive(Component, Debug, Clone, Copy)]
struct IdleBorder(Color);

/// A password field: the field shows one bullet per character, and the
/// characters are kept here.
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct Masked {
    secret: String,
}

impl Masked {
    /// A field already holding `secret` (its bullets are `text_field`'s
    /// `initial` text).
    pub fn with_secret(secret: &str) -> Self {
        Self {
            secret: secret.to_owned(),
        }
    }

    /// `secret`'s bullets, for a field's `initial` text.
    pub fn bullets(secret: &str) -> String {
        std::iter::repeat_n(BULLET, secret.chars().count()).collect()
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }
}

const BULLET: char = '•';

/// A single-line text field with a placeholder. `input` goes on the entity
/// that holds the text (a marker the screen queries it by, plus
/// [`Masked::default()`] for a password field).
pub fn text_field(placeholder: Tr, initial: &str, input: impl Bundle) -> impl Bundle {
    text_field_look(FieldLook::Default, placeholder, initial, input)
}

/// A [`text_field`] with another look.
pub fn text_field_look(
    look: FieldLook,
    placeholder: Tr,
    initial: &str,
    input: impl Bundle,
) -> impl Bundle {
    let (mut frame, mut fill, mut border) = field_frame();
    let mut idle = CARD_BORDER;
    let mut size = BODY;
    let mut line = CONTROL_LINE;
    let mut left = 9.0;
    match look {
        FieldLook::Default => {}
        FieldLook::Chat => {
            frame.width = Val::Auto;
            frame.margin = UiRect::all(px(8));
            frame.padding = UiRect::all(px(7));
            fill = BackgroundColor(CARD_BG);
            idle = Color::NONE;
            left = 7.0;
        }
        FieldLook::Filter => {
            frame.width = Val::Auto;
            frame.margin = UiRect::new(px(12), px(12), px(4), px(6));
            frame.padding = UiRect::axes(px(8), px(5));
            frame.border_radius = BorderRadius::all(px(5));
            fill = BackgroundColor(CARD_BG);
            idle = Color::NONE;
            size = SMALL;
            line = bevy::text::LineHeight::Px(15.0);
            left = 8.0;
        }
    }
    border = if idle == CARD_BORDER {
        border
    } else {
        BorderColor::all(idle)
    };
    (
        TextField,
        IdleBorder(idle),
        frame,
        fill,
        border,
        children![
            (
                input,
                TextInput,
                TabIndex(0),
                EditableText::new(initial),
                theme::font(size),
                line,
                TextColor(TEXT),
                Node {
                    flex_grow: 1.0,
                    ..default()
                },
            ),
            (
                Placeholder,
                placeholder,
                theme::font(size),
                line,
                TextColor(MUTED),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(left),
                    ..default()
                },
            ),
        ],
    )
}

/// Shows each placeholder only while its field is empty and not composing.
fn show_placeholders(
    fields: Query<&Children, With<TextField>>,
    inputs: Query<&EditableText>,
    mut placeholders: Query<&mut Visibility, With<Placeholder>>,
) {
    for children in &fields {
        let empty = children
            .iter()
            .filter_map(|c| inputs.get(c).ok())
            .any(|t| t.value().into_iter().all(str::is_empty) && !t.is_composing());
        for child in children.iter() {
            if let Ok(mut visibility) = placeholders.get_mut(child) {
                let wanted = if empty {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                visibility.set_if_neq(wanted);
            }
        }
    }
}

/// Outlines the focused field in the accent blue.
fn outline_focus(
    focus: Res<InputFocus>,
    mut fields: Query<(&Children, &mut BorderColor, &IdleBorder), With<TextField>>,
    added: Query<(), Added<TextField>>,
) {
    if !focus.is_changed() && added.is_empty() {
        return;
    }
    for (children, mut border, idle) in &mut fields {
        let focused = focus.get().is_some_and(|f| children.contains(&f));
        let color = if focused { ACCENT } else { idle.0 };
        if border.top != color {
            *border = BorderColor::all(color);
        }
    }
}

/// Keeps a password field's characters in [`Masked`] and shows bullets.
///
/// After Bevy applies the frame's edits, whatever differs from the bullets
/// shown before is the edit: kept bullets at either end are kept characters,
/// the rest in between is newly typed or pasted.
fn mask_passwords(
    mut fields: Query<(&mut EditableText, &mut Masked)>,
    mut font_cx: ResMut<FontCx>,
    mut layout_cx: ResMut<LayoutCx>,
) {
    for (mut text, mut masked) in &mut fields {
        if text.is_composing() {
            continue;
        }
        let shown: Vec<char> = text.editor().raw_text().chars().collect();
        let old = masked.secret.chars().count();
        if shown.len() == old && shown.iter().all(|&c| c == BULLET) {
            continue;
        }
        let prefix = shown.iter().take(old).take_while(|&&c| c == BULLET).count();
        let suffix = shown[prefix..]
            .iter()
            .rev()
            .take(old - prefix)
            .take_while(|&&c| c == BULLET)
            .count();
        let typed: String = shown[prefix..shown.len() - suffix].iter().collect();
        let kept: Vec<char> = masked.secret.chars().collect();
        let secret: String = kept[..prefix]
            .iter()
            .copied()
            .chain(typed.chars())
            .chain(kept[old - suffix..].iter().copied())
            .collect();
        let caret = text.editor().raw_text()[..text.editor().raw_selection().focus().index()]
            .chars()
            .count();
        let bullets: String = std::iter::repeat_n(BULLET, secret.chars().count()).collect();
        masked.secret = secret;
        let editor = &mut text.editor;
        editor.set_text(&bullets);
        editor
            .driver(&mut font_cx.context, &mut layout_cx.0)
            .move_to_byte(caret * BULLET.len_utf8());
    }
}

/// Text fields (not password ones) whose text changed.
type EditedPlainFields = (With<TextInput>, Without<Masked>, Changed<EditableText>);

/// Keeps text fields on one line: the text input inserts the "\n" that some
/// Enter presses carry (BRP's `send_keys`, some layouts), and pastes can
/// bring line breaks. Password fields keep their own bookkeeping.
fn keep_single_line(mut fields: Query<&mut EditableText, EditedPlainFields>) {
    for mut text in &mut fields {
        if text.is_composing() {
            continue;
        }
        let value = text.value().to_string();
        if value.contains(['\n', '\r']) {
            let one_line: String = value
                .split(['\n', '\r'])
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            set_field_text(&mut text, one_line.trim());
        }
    }
}

/// Replaces a field's text (for example when a screen restores a value).
pub fn set_field_text(text: &mut EditableText, value: &str) {
    text.clear();
    text.queue_edit(TextEdit::Insert(value.into()));
}

/// A checkbox with a UI-string label: `<input type=checkbox> label`. Insert
/// [`Checked`] to tick it.
pub fn checkbox(label: Tr, marker: impl Bundle) -> impl Bundle {
    (
        marker,
        Checkbox,
        TabIndex(0),
        Hovered::default(),
        Node {
            align_items: AlignItems::Center,
            column_gap: px(7),
            padding: UiRect::left(px(4)),
            ..default()
        },
        children![
            (
                CheckBox,
                Node {
                    width: px(13),
                    height: px(13),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(3)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(MUTED),
            ),
            (label, theme::font(BODY), CONTROL_LINE, TextColor(TEXT)),
        ],
    )
}

/// The box drawn for a checkbox.
#[derive(Component, Debug, Clone, Copy)]
struct CheckBox;

fn setup_checkboxes(added: Query<Entity, Added<Checkbox>>, mut commands: Commands) {
    for entity in &added {
        commands.entity(entity).observe(checkbox_self_update);
    }
}

fn style_checkboxes(
    checkboxes: Query<(Has<Checked>, &Children), With<Checkbox>>,
    mut boxes: Query<
        (
            Entity,
            &mut BackgroundColor,
            &mut BorderColor,
            Option<&Children>,
        ),
        With<CheckBox>,
    >,
    icons: Option<Res<Icons>>,
    mut commands: Commands,
) {
    for (checked, children) in &checkboxes {
        for child in children {
            let Ok((entity, mut fill, mut border, marks)) = boxes.get_mut(*child) else {
                continue;
            };
            let color = if checked { ACCENT } else { MUTED };
            fill.set_if_neq(BackgroundColor(if checked { ACCENT } else { Color::NONE }));
            if border.top != color {
                *border = BorderColor::all(color);
            }
            let marked = marks.is_some_and(|m| !m.is_empty());
            if checked
                && !marked
                && let Some(icons) = &icons
            {
                commands.entity(entity).with_child((
                    ImageNode::new(icons.get(Icon::Check)).with_color(WHITE),
                    Node {
                        width: px(11),
                        height: px(11),
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
            } else if !checked && marked {
                commands.entity(entity).despawn_children();
            }
        }
    }
}

/// An on/off switch: `.toggle`. Insert [`Checked`] to turn it on.
pub fn toggle(marker: impl Bundle) -> impl Bundle {
    (
        marker,
        Switch,
        Checkbox,
        TabIndex(0),
        Hovered::default(),
        Node {
            width: px(34),
            height: px(18),
            flex_shrink: 0.0,
            border_radius: BorderRadius::all(px(9)),
            ..default()
        },
        BackgroundColor(CARD_BORDER),
        children![(
            Node {
                position_type: PositionType::Absolute,
                top: px(2),
                left: px(2),
                width: px(14),
                height: px(14),
                border_radius: BorderRadius::all(px(7)),
                ..default()
            },
            BackgroundColor(MUTED),
            Pickable::IGNORE,
        )],
    )
}

#[derive(Component, Debug, Clone, Copy)]
struct Switch;

fn style_toggles(
    mut toggles: Query<(Has<Checked>, &Children, &mut BackgroundColor), With<Switch>>,
    mut knobs: Query<(&mut Node, &mut BackgroundColor), Without<Switch>>,
) {
    for (on, children, mut fill) in &mut toggles {
        fill.set_if_neq(BackgroundColor(if on { ACCENT } else { CARD_BORDER }));
        for child in children {
            if let Ok((mut node, mut knob)) = knobs.get_mut(*child) {
                let left = px(if on { 18 } else { 2 });
                if node.left != left {
                    node.left = left;
                }
                knob.set_if_neq(BackgroundColor(if on { WHITE } else { MUTED }));
            }
        }
    }
}

/// One choice of a [`Select`].
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    /// Shown as is (a server host, a player name).
    Plain(String),
    /// A UI string.
    Ui(Tr),
}

/// A dropdown select: the frame shows the chosen entry and a chevron, and
/// opens a list of every choice under itself.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Select {
    pub choices: Vec<Choice>,
    pub selected: usize,
}

/// Sent to a [`Select`] when the player picks a choice.
#[derive(EntityEvent, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picked {
    pub entity: Entity,
    pub index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
struct SelectLabel;

/// The open list of a select.
#[derive(Component, Debug, Clone, Copy)]
struct SelectList;

/// A row of an open select's list.
#[derive(Component, Debug, Clone, Copy)]
struct SelectRow {
    select: Entity,
    index: usize,
}

/// A select over `choices`, with `selected` chosen.
pub fn select(choices: Vec<Choice>, selected: usize, marker: impl Bundle) -> impl Bundle {
    let (mut frame, fill, border) = field_frame();
    frame.justify_content = JustifyContent::SpaceBetween;
    frame.padding = UiRect::axes(px(13), px(8.5));
    (
        marker,
        Select { choices, selected },
        Button,
        TabIndex(0),
        Hovered::default(),
        frame,
        fill,
        border,
        children![
            (
                SelectLabel,
                Text::default(),
                theme::font(BODY),
                CONTROL_LINE,
                TextColor(TEXT),
                Pickable::IGNORE
            ),
            (
                SelectChevron,
                Pickable::IGNORE,
                Node {
                    width: px(14),
                    height: px(14),
                    ..default()
                }
            ),
        ],
    )
}

#[derive(Component, Debug, Clone, Copy)]
struct SelectChevron;

fn choice_bundle(choice: &Choice) -> (Text, Option<Tr>) {
    match choice {
        Choice::Plain(s) => (Text::new(s.clone()), None),
        Choice::Ui(tr) => (Text::default(), Some(tr.clone())),
    }
}

/// Shows each select's chosen entry, and draws its chevron.
fn show_selections(
    selects: Query<(&Select, &Children), Changed<Select>>,
    mut labels: Query<&mut Text, With<SelectLabel>>,
    chevrons: Query<Entity, (With<SelectChevron>, Without<ImageNode>)>,
    icons: Option<Res<Icons>>,
    mut commands: Commands,
) {
    for (select, children) in &selects {
        for child in children {
            if let Ok(mut label) = labels.get_mut(*child) {
                match select.choices.get(select.selected) {
                    Some(Choice::Plain(s)) => {
                        commands.entity(*child).remove::<Tr>();
                        label.0 = s.clone();
                    }
                    Some(Choice::Ui(tr)) => {
                        commands.entity(*child).insert(tr.clone());
                    }
                    None => label.0.clear(),
                }
            }
            if let (Ok(chevron), Some(icons)) = (chevrons.get(*child), &icons) {
                commands
                    .entity(chevron)
                    .insert(ImageNode::new(icons.get(Icon::Chevron)).with_color(TEXT));
            }
        }
    }
}

/// Opens or closes a select's list when it is activated.
fn toggle_select(
    activate: On<Activate>,
    selects: Query<(&Select, Option<&Children>)>,
    lists: Query<(), With<SelectList>>,
    mut commands: Commands,
) {
    let Ok((select, children)) = selects.get(activate.entity) else {
        return;
    };
    let open: Vec<Entity> = children
        .into_iter()
        .flatten()
        .copied()
        .filter(|c| lists.contains(*c))
        .collect();
    if !open.is_empty() {
        for list in open {
            commands.entity(list).despawn();
        }
        return;
    }
    let select_entity = activate.entity;
    commands.entity(select_entity).with_children(|parent| {
        parent
            .spawn((
                SelectList,
                Node {
                    position_type: PositionType::Absolute,
                    top: percent(100),
                    left: px(-1),
                    right: px(-1),
                    margin: UiRect::top(px(2)),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::vertical(px(4)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(BUTTON_RADIUS)),
                    ..default()
                },
                GlobalZIndex(100),
                BackgroundColor(BAR_BG),
                BorderColor::all(CARD_BORDER),
            ))
            .with_children(|list| {
                for (index, choice) in select.choices.iter().enumerate() {
                    let (text, tr) = choice_bundle(choice);
                    list.spawn((
                        SelectRow {
                            select: select_entity,
                            index,
                        },
                        Button,
                        Hovered::default(),
                        Node {
                            padding: UiRect::axes(px(13), px(6)),
                            ..default()
                        },
                        BackgroundColor(if index == select.selected {
                            SELECTED_BG
                        } else {
                            Color::NONE
                        }),
                    ))
                    .with_children(|row| {
                        let mut label = row.spawn((
                            text,
                            theme::font(BODY),
                            CONTROL_LINE,
                            TextColor(TEXT),
                            Pickable::IGNORE,
                        ));
                        if let Some(tr) = tr {
                            label.insert(tr);
                        }
                    });
                }
            });
    });
}

/// Picks the activated row's choice and closes the list.
fn pick_row(
    activate: On<Activate>,
    rows: Query<(&SelectRow, &ChildOf)>,
    mut selects: Query<&mut Select>,
    mut commands: Commands,
) {
    let Ok((row, parent)) = rows.get(activate.entity) else {
        return;
    };
    if let Ok(mut select) = selects.get_mut(row.select) {
        if select.selected != row.index {
            select.selected = row.index;
        }
        commands.trigger(Picked {
            entity: row.select,
            index: row.index,
        });
    }
    commands.entity(parent.parent()).despawn();
}

fn hover_rows(
    mut rows: Query<(&SelectRow, &Hovered, &mut BackgroundColor), Changed<Hovered>>,
    selects: Query<&Select>,
) {
    for (row, hovered, mut fill) in &mut rows {
        let selected = selects
            .get(row.select)
            .is_ok_and(|s| s.selected == row.index);
        fill.0 = if hovered.0 || selected {
            SELECTED_BG
        } else {
            Color::NONE
        };
    }
}

pub(crate) struct WidgetsPlugin;

impl Plugin for WidgetsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(toggle_select)
            .add_observer(pick_row)
            .add_systems(
                Update,
                (
                    style_buttons,
                    setup_checkboxes,
                    style_checkboxes,
                    style_toggles,
                    show_selections,
                    hover_rows,
                    show_placeholders,
                    outline_focus,
                    keep_single_line,
                ),
            )
            .add_systems(
                PostUpdate,
                mask_passwords
                    .after(EditableTextSystems)
                    .before(bevy::ui::widget::update_editable_text_layout),
            );
    }
}
