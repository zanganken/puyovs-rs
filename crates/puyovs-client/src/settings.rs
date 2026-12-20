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
#[derive(Resource, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Only kept while "Sign in automatically" is on.
    pub password: String,
    /// "Sign in automatically": connect at startup with the saved account.
    pub auto_sign_in: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: puyovs_net::server_list::FALLBACK_SERVER.to_owned(),
            custom_server: String::new(),
            use_custom_server: false,
            username: String::new(),
            password: String::new(),
            auto_sign_in: true,
        }
    }
}

impl Settings {
    /// Reads `path`. A missing file gives the defaults; an unreadable one is
    /// logged and also gives the defaults (it is overwritten on next save).
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                warn!("{} is not valid settings ({e}); using defaults", path.display());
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

    /// The host the login card connects to.
    pub fn effective_server(&self) -> &str {
        if self.use_custom_server {
            self.custom_server.trim()
        } else {
            &self.server
        }
    }
}

pub(crate) fn save_settings(settings: Res<Settings>, folder: Res<DataFolder>) {
    if settings.is_changed() && !settings.is_added() {
        let path = folder.settings_file();
        if let Err(e) = settings.save(&path) {
            error!("cannot save {}: {e}", path.display());
        }
    }
}
