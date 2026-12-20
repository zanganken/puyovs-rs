//! Friendly Rooms outside the Room itself: the rules string a challenge and
//! a Room description carry (`Client/common.cpp` `createRulesetString` /
//! `readRulesetString`), the Room description (`Puyolib/Game.cpp`
//! `sendDescription`, read as `Client/mainwindow.cpp` `addMatchRoom` does),
//! Room names, and Room passwords.
//!
//! A Room password never reaches the server: its hash is the part of the
//! channel name after the `:`, and each client checks it before joining
//! (`Client/passworddialog.cpp`).
//!
//! Rust Clients add one field Legacy doesn't know, `firstTo:<n>`, to the
//! challenge text and the description, so the Series' win count reaches
//! the other Rust players. Legacy reads both strings key by key and skips
//! keys it doesn't know.

use std::sync::atomic::{AtomicU32, Ordering};

use puyovs_core::game::{ColorCount, RoomOptions, RuleSetKind};

use crate::room::RoomConfig;
use crate::session::md5_hex;
use crate::version::ChannelKind;

/// The most Seats a rules string can ask for. Legacy has no limit; this
/// keeps a peer's text from making the Room allocate without bound.
const MAX_SEATS: usize = 255;

/// The character a Room starts with until the app sets its own
/// (`account/defaultcharacter`, 2 by default).
const DEFAULT_CHARACTER: u8 = 2;

/// A Room's rules as a challenge or a Room description carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomRules {
    pub rule_set: RuleSetKind,
    /// How many Seats the Room has (`Nplayers`).
    pub seats: usize,
    pub options: RoomOptions,
}

impl RoomRules {
    /// `rule_set` with its defaults (`RuleSetInfo::setRules`): fixed at 4
    /// colours, target point 70 in Tsu and 120 in the Fever Rule Sets.
    pub fn new(rule_set: RuleSetKind, seats: usize) -> Self {
        Self {
            rule_set,
            seats,
            options: RoomOptions {
                target_point: if rule_set == RuleSetKind::Tsu {
                    70
                } else {
                    120
                },
                margin_time: 192,
                required_chain: 0,
                puyo_to_clear: 4,
                quick_drop: false,
                color_count: ColorCount::Fixed(4),
                fever_power: 100,
                initial_fever_count: 0,
            },
        }
    }

    /// Whether these are the Rule Set's defaults (Legacy's `custom` off).
    pub fn is_default(&self) -> bool {
        self.options == Self::new(self.rule_set, self.seats).options
    }

    /// `createRulesetString`: `rules:<name>|default|Nplayers:<n>` for the
    /// defaults, otherwise every option.
    pub fn to_wire(&self) -> String {
        let name = rule_set_name(self.rule_set);
        if self.is_default() {
            return format!("rules:{name}|default|Nplayers:{}", self.seats);
        }
        let o = &self.options;
        format!(
            "rules:{name}|marginTime:{}|targetPoint:{}|requiredChain:{}|initialFeverCount:{}|feverPower:{}|puyoToClear:{}|quickDrop:{}|colors:{}|Nplayers:{}",
            o.margin_time,
            o.target_point,
            o.required_chain,
            o.initial_fever_count,
            o.fever_power,
            o.puyo_to_clear,
            i32::from(o.quick_drop),
            colors_value(o.color_count),
            self.seats,
        )
    }

    /// `readRulesetString`: reads the keys it knows from any `|`-separated
    /// text (a challenge, a description), in order, over Tsu's defaults. A
    /// `rules` key starts again from that Rule Set's defaults.
    pub fn parse(text: &str) -> Self {
        let mut rules = Self::new(RuleSetKind::Tsu, 2);
        for item in text.split('|') {
            let parts: Vec<&str> = item.split(':').collect();
            let value = if parts.len() == 2 {
                to_int(parts[1])
            } else {
                0
            };
            let o = &mut rules.options;
            match parts[0] {
                "rules" if parts.len() > 1 => {
                    if let Some(kind) = rule_set_of(parts[1]) {
                        rules = Self::new(kind, 2);
                    }
                }
                "marginTime" => o.margin_time = value,
                "targetPoint" => o.target_point = value,
                "requiredChain" => o.required_chain = value,
                "initialFeverCount" => o.initial_fever_count = value,
                "feverPower" => o.fever_power = value,
                "puyoToClear" => o.puyo_to_clear = value,
                "quickDrop" => o.quick_drop = value != 0,
                "colors" => o.color_count = color_count(value),
                "Nplayers" => rules.seats = usize::try_from(value).unwrap_or(0).min(MAX_SEATS),
                _ => {}
            }
        }
        rules
    }

    /// A [`RoomConfig`] to take a Seat in `channel` under these rules.
    /// It plays character 2 until the app sets
    /// [`character`](RoomConfig::character).
    pub fn room_config(&self, channel: String, first_to: Option<u32>, me: u32) -> RoomConfig {
        RoomConfig {
            channel,
            description: String::new(),
            rule_set: self.rule_set,
            options: self.options,
            seats: self.seats,
            spectate: false,
            character: DEFAULT_CHARACTER,
            first_to,
            me,
        }
    }
}

/// A Series' win count as Rust Clients write it: `firstTo:<n>`.
pub(crate) fn first_to_field(first_to: Option<u32>) -> Option<String> {
    first_to.map(|n| format!("firstTo:{n}"))
}

/// The `firstTo:<n>` field of a challenge or description, if any (0 reads
/// as none).
pub(crate) fn parse_first_to(text: &str) -> Option<u32> {
    text.split('|')
        .find_map(|item| item.strip_prefix("firstTo:"))
        .and_then(|n| n.trim().parse().ok())
        .filter(|&n| n > 0)
}

/// `QString::toInt`: anything that isn't a number reads as 0.
fn to_int(text: &str) -> i32 {
    text.trim().parse().unwrap_or(0)
}

fn rule_set_name(kind: RuleSetKind) -> &'static str {
    match kind {
        RuleSetKind::Tsu => "Tsu",
        RuleSetKind::Fever => "Fever",
        RuleSetKind::Fever15 => "Fever(15th)",
        RuleSetKind::EndlessFeverVs => "EndlessFeverVS",
        // Offline only: no Room is ever made for these.
        RuleSetKind::OfflineTsu => "Tsu",
        RuleSetKind::Endless => "Endless",
        RuleSetKind::OfflineFever => "Fever",
        RuleSetKind::EndlessFever => "EndlessFever",
        RuleSetKind::NonStopFever => "EndlessFeverVS",
    }
}

fn rule_set_of(name: &str) -> Option<RuleSetKind> {
    match name {
        "Tsu" => Some(RuleSetKind::Tsu),
        "Fever" => Some(RuleSetKind::Fever),
        "Fever(15th)" => Some(RuleSetKind::Fever15),
        "EndlessFeverVS" => Some(RuleSetKind::EndlessFeverVs),
        _ => None,
    }
}

/// The wire's `colors`: 3-5 fixes them, 0 lets players choose.
fn colors_value(colors: ColorCount) -> i32 {
    match colors {
        ColorCount::Fixed(n @ 3..=5) => i32::from(n),
        _ => 0,
    }
}

fn color_count(value: i32) -> ColorCount {
    match value {
        3..=5 => ColorCount::Fixed(value as u8),
        _ => ColorCount::PlayersChoose,
    }
}

/// The hash of a Room password that goes into the Room's name
/// (`getCryptographicHash`: lowercase hex MD5 of the password twice, then
/// `pvs`).
pub fn room_password_hash(password: &str) -> String {
    md5_hex(&format!("{password}{password}pvs"))
}

/// Names a new friendly Room: `PVSM0031` + `nick` + `id` (5 digits) + a
/// counter (3 digits) + `:` + the password's hash, if any
/// (`ChatroomForm::on_ChallengeButton_clicked`). The counter is shared by
/// every Room this process names.
pub fn new_friendly_room(nick: &str, id: u32, password: Option<&str>) -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let counter = (COUNTER.fetch_add(1, Ordering::Relaxed) + 1) % 1000;
    let hash = password
        .filter(|p| !p.is_empty())
        .map(room_password_hash)
        .unwrap_or_default();
    ChannelKind::FriendlyRoom.channel(&format!("{nick}{id:05}{counter:03}:{hash}"))
}

/// The password hash in a friendly Room's name, if it has one.
fn password_hash_of(channel: &str) -> Option<&str> {
    channel.split(':').nth(1).filter(|hash| !hash.is_empty())
}

/// Why [`RoomListing::join`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinRefused {
    /// The Room is locked and no password was given.
    PasswordNeeded,
    WrongPassword,
}

/// A friendly Room as the Rooms list shows it, read from its channel name
/// and description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomListing {
    pub channel: String,
    pub rules: RoomRules,
    /// Whether the description says the rules are custom (`custom:1`).
    pub custom: bool,
    pub first_to: Option<u32>,
    /// Seats taken (`current`).
    pub players: usize,
    /// Each seated player's name and Series wins (`currentscore`).
    pub scores: Vec<(String, u32)>,
}

impl RoomListing {
    /// Reads a channel from the channel list. `None` when it isn't a
    /// friendly Room of this version, has no description, isn't
    /// `type:friendly`, or has nobody seated (`addMatchRoom`).
    pub fn parse(channel: &str, description: &str) -> Option<Self> {
        if description.is_empty() {
            return None;
        }
        let (ChannelKind::FriendlyRoom, _) = ChannelKind::of(channel)? else {
            return None;
        };
        let mut listing = Self {
            channel: channel.to_owned(),
            rules: RoomRules::parse(description),
            custom: false,
            first_to: parse_first_to(description),
            players: 0,
            scores: Vec::new(),
        };
        for item in description.split('|') {
            let (key, value) = item.split_once(':').unwrap_or((item, ""));
            match key {
                "type" if value != "friendly" => return None,
                "custom" => listing.custom = value == "1",
                "current" => {
                    let current = to_int(value);
                    if current <= 0 {
                        return None;
                    }
                    listing.players = current as usize;
                }
                "currentscore" => {
                    listing.scores = value
                        .lines()
                        .filter_map(|line| {
                            let (name, wins) = line.rsplit_once(" - ")?;
                            Some((name.to_owned(), wins.trim().parse().unwrap_or(0)))
                        })
                        .collect();
                }
                _ => {}
            }
        }
        Some(listing)
    }

    /// Needs a password to join or watch.
    pub fn locked(&self) -> bool {
        password_hash_of(&self.channel).is_some()
    }

    /// A [`RoomConfig`] to take a Seat, once the password (if the Room is
    /// locked) matches. Set [`spectate`](RoomConfig::spectate) to watch
    /// instead.
    pub fn join(&self, password: Option<&str>, me: u32) -> Result<RoomConfig, JoinRefused> {
        if let Some(hash) = password_hash_of(&self.channel) {
            match password.filter(|p| !p.is_empty()) {
                None => return Err(JoinRefused::PasswordNeeded),
                Some(p) if room_password_hash(p) != hash => {
                    return Err(JoinRefused::WrongPassword);
                }
                Some(_) => {}
            }
        }
        Ok(self
            .rules
            .room_config(self.channel.clone(), self.first_to, me))
    }
}

/// A friendly Room's description (`Game::sendDescription`), with
/// `firstTo` after `custom` when the Series has a win count.
pub(crate) fn room_description(
    rules: &RoomRules,
    first_to: Option<u32>,
    channel: &str,
    scores: &[(String, u32)],
) -> String {
    let o = &rules.options;
    let mut text = format!(
        "type:friendly|rules:{}|marginTime:{}|targetPoint:{}|requiredChain:{}|initialFeverCount:{}|feverPower:{}|puyoToClear:{}|quickDrop:{}|Nplayers:{}|colors:{}|current:{}|custom:{}",
        rule_set_name(rules.rule_set),
        o.margin_time,
        o.target_point,
        o.required_chain,
        o.initial_fever_count,
        o.fever_power,
        o.puyo_to_clear,
        i32::from(o.quick_drop),
        rules.seats,
        colors_value(o.color_count),
        scores.len(),
        i32::from(!rules.is_default()),
    );
    if let Some(field) = first_to_field(first_to) {
        text.push('|');
        text.push_str(&field);
    }
    text.push_str("|channelname:");
    text.push_str(channel);
    text.push_str("|currentscore:");
    for (name, wins) in scores {
        text.push_str(&format!("{name} - {wins}\n"));
    }
    text
}
