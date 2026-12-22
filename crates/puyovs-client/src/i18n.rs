//! UI strings through Fluent. English only for now (#72 adds the other
//! languages and live switching).
//!
//! A text node that shows a UI string carries a [`Tr`] instead of setting its
//! [`Text`] directly; [`localize`] fills the text in, and refills it whenever
//! the [`Tr`] or the [`Strings`] change. Server and player text is never
//! translated, so it is written to [`Text`] as is.

use bevy::prelude::*;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use std::borrow::Cow;
use unic_langid::LanguageIdentifier;

/// The English source files, one per area. Later tickets add theirs here.
const ENGLISH: &[(&str, &str)] = &[
    ("shell.ftl", include_str!("../assets/i18n/en/shell.ftl")),
    ("offline.ftl", include_str!("../assets/i18n/en/offline.ftl")),
    (
        "characters.ftl",
        include_str!("../assets/i18n/en/characters.ftl"),
    ),
    ("lobby.ftl", include_str!("../assets/i18n/en/lobby.ftl")),
    (
        "controls.ftl",
        include_str!("../assets/i18n/en/controls.ftl"),
    ),
];

/// The loaded UI language.
#[derive(Resource)]
pub struct Strings {
    bundle: FluentBundle<FluentResource>,
}

impl Strings {
    /// The built-in English strings.
    pub fn english() -> Self {
        let lang: LanguageIdentifier = "en".parse().expect("a valid language tag");
        let mut bundle = FluentBundle::new_concurrent(vec![lang]);
        // No Unicode isolation marks around placeables: player names and
        // hosts are shown as is.
        bundle.set_use_isolating(false);
        for (name, source) in ENGLISH {
            let resource = FluentResource::try_new((*source).to_owned())
                .unwrap_or_else(|(_, errors)| panic!("{name} does not parse: {errors:?}"));
            bundle
                .add_resource(resource)
                .unwrap_or_else(|errors| panic!("{name} redefines messages: {errors:?}"));
        }
        Self { bundle }
    }

    /// Whether `key` exists.
    pub fn has(&self, key: &str) -> bool {
        self.bundle.has_message(key)
    }

    /// The string for `key` with `args`. A missing key is logged and shown
    /// as the key itself, never as a blank.
    pub fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        let Some(pattern) = self.bundle.get_message(key).and_then(|m| m.value()) else {
            warn!("missing UI string: {key}");
            return key.to_owned();
        };
        let mut errors = Vec::new();
        let text = self.bundle.format_pattern(pattern, args, &mut errors);
        if !errors.is_empty() {
            warn!("UI string {key}: {errors:?}");
        }
        text.into_owned()
    }

    /// The string for `key`, without arguments.
    pub fn get(&self, key: &str) -> String {
        self.format(key, None)
    }
}

/// An argument of a [`Tr`].
#[derive(Debug, Clone, PartialEq)]
pub enum TrArg {
    Text(String),
    Number(i64),
}

impl From<&str> for TrArg {
    fn from(s: &str) -> Self {
        Self::Text(s.to_owned())
    }
}

impl From<String> for TrArg {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}

impl From<i64> for TrArg {
    fn from(n: i64) -> Self {
        Self::Number(n)
    }
}

impl From<u32> for TrArg {
    fn from(n: u32) -> Self {
        Self::Number(n.into())
    }
}

/// A UI string shown by this text node: a Fluent key and its arguments.
#[derive(Component, Debug, Clone, PartialEq)]
#[require(Text)]
pub struct Tr {
    pub key: &'static str,
    pub args: Vec<(&'static str, TrArg)>,
}

impl Tr {
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            args: Vec::new(),
        }
    }

    pub fn arg(mut self, name: &'static str, value: impl Into<TrArg>) -> Self {
        self.args.push((name, value.into()));
        self
    }

    /// This string in `strings`.
    pub fn resolve(&self, strings: &Strings) -> String {
        if self.args.is_empty() {
            return strings.get(self.key);
        }
        let mut args = FluentArgs::new();
        for (name, value) in &self.args {
            let value = match value {
                TrArg::Text(s) => FluentValue::String(Cow::Borrowed(s.as_str())),
                TrArg::Number(n) => FluentValue::from(*n),
            };
            args.set(*name, value);
        }
        strings.format(self.key, Some(&args))
    }
}

/// Fills in the text of every new or changed [`Tr`], or of all of them when
/// the [`Strings`] change.
pub fn localize(strings: Res<Strings>, mut texts: Query<(Ref<Tr>, &mut Text)>) {
    let all = strings.is_changed();
    for (tr, mut text) in &mut texts {
        if all || tr.is_changed() {
            let value = tr.resolve(&strings);
            if text.0 != value {
                text.0 = value;
            }
        }
    }
}

/// Where [`localize`] runs: after UI code changed [`Tr`]s in `Update`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LocalizeSystems;

pub(crate) struct I18nPlugin;

impl Plugin for I18nPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Strings::english())
            .add_systems(PostUpdate, localize.in_set(LocalizeSystems));
    }
}
