//! `Settings.json` in the data folder: loaded at startup, saved whenever the
//! [`Settings`] resource changes.
//!
//! Every field has a default and unknown fields are kept out of the way, so
//! later tickets add their settings here without breaking older files.

use crate::data::DataFolder;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The player's settings, as saved in `Settings.json`.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The server picked on the login card: a host from the server list, or
    /// the custom one.
    pub server: String,
    /// The host typed after choosing "Custom server…", empty if never used.
    pub custom_server: String,
    /// Whether the login card's server select is on "Custom server…".
    pub use_custom_server: bool,
    pub username: String,
    /// The MD5 hex of the password (what the server receives), kept only
    /// while "Remember me" is on. The real password is never written.
    pub password: String,
    /// "Remember me": keep the password's hash for the next start.
    pub remember_me: bool,
    /// The keyboard and gamepad Bindings of the 7 Buttons.
    pub controls: crate::controls::Bindings,
    /// B confirms and A cancels in the in-arena menus. Local only: it is
    /// never sent to peers.
    pub swap_confirm_cancel: bool,
    /// Legacy's "Save chat logs": chat goes to `User/Logs/`.
    pub save_chat_logs: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: puyovs_net::server_list::FALLBACK_SERVER.to_owned(),
            custom_server: String::new(),
            use_custom_server: false,
            username: String::new(),
            password: String::new(),
            remember_me: true,
            controls: crate::controls::Bindings::default(),
            swap_confirm_cancel: false,
            save_chat_logs: true,
        }
    }
}

impl Settings {
    /// Reads `path`. A missing file gives the defaults; an unreadable one is
    /// logged and also gives the defaults (it is overwritten on next save).
    pub fn load(path: &Path) -> Self {
        let mut settings = Self::read(path);
        // Older files held the plain-text password: never use it.
        if !is_md5_hex(&settings.password) {
            settings.password.clear();
        }
        settings
    }

    fn read(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                warn!(
                    "{} is not valid settings ({e}); using defaults",
                    path.display()
                );
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                warn!("cannot read {}: {e}; using defaults", path.display());
                Self::default()
            }
        }
    }

    /// Writes `path` through a temporary file, so a crash mid-write never
    /// leaves a truncated `Settings.json`.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

/// Whether `text` is a lowercase hex MD5 (32 characters).
pub fn is_md5_hex(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn save_settings(settings: Res<Settings>, folder: Res<DataFolder>) {
    if settings.is_changed() && !settings.is_added() {
        let path = folder.settings_file();
        if let Err(e) = settings.save(&path) {
            error!("cannot save {}: {e}", path.display());
        }
    }
}
