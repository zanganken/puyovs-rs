//! The data folder: where `Settings.json` and the writable `User/` live.
//!
//! Normally the per-user data folder from `dirs` (`%APPDATA%\PuyoVS-rs\`,
//! `~/Library/Application Support/PuyoVS-rs/`, `$XDG_DATA_HOME/puyovs-rs/`).
//! When a file named `portable` sits next to the program, both live beside
//! the program instead.

use bevy::prelude::*;
use std::path::{Path, PathBuf};

/// The marker file that turns on portable mode.
pub const PORTABLE_MARKER: &str = "portable";

/// The settings file inside the data folder.
pub const SETTINGS_FILE: &str = "Settings.json";

/// The player's writable Content Folder (music and Playlists, replays, chat
/// logs, their own Bundles) inside the data folder.
pub const USER_DIR: &str = "User";

/// The per-user folder's name under the OS data directory.
#[cfg(target_os = "linux")]
pub const APP_DIR: &str = "puyovs-rs";
#[cfg(not(target_os = "linux"))]
pub const APP_DIR: &str = "PuyoVS-rs";

/// Where this client keeps `Settings.json` and `User/`.
///
/// Insert it before [`crate::ClientPlugin`] to use another folder (tests use
/// a temporary one); otherwise the plugin finds it with [`DataFolder::locate`].
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct DataFolder {
    root: PathBuf,
    portable: bool,
}

impl DataFolder {
    /// A data folder at `root` (not portable).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            portable: false,
        }
    }

    /// Beside the program when `exe_dir` holds a `portable` file, else
    /// `APP_DIR` under the OS data directory. `None` if neither is known.
    pub fn locate(exe_dir: Option<&Path>, os_data_dir: Option<&Path>) -> Option<Self> {
        if let Some(exe_dir) = exe_dir
            && exe_dir.join(PORTABLE_MARKER).is_file()
        {
            return Some(Self {
                root: exe_dir.to_owned(),
                portable: true,
            });
        }
        os_data_dir.map(|d| Self::at(d.join(APP_DIR)))
    }

    /// [`DataFolder::locate`] for this executable and user, falling back to
    /// the working directory if the OS has no data directory.
    pub fn find() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_owned));
        Self::locate(exe_dir.as_deref(), dirs::data_dir().as_deref())
            .unwrap_or_else(|| Self::at(APP_DIR))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_portable(&self) -> bool {
        self.portable
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join(SETTINGS_FILE)
    }

    pub fn user_dir(&self) -> PathBuf {
        self.root.join(USER_DIR)
    }
}

/// Makes sure the data folder and its `User/` exist.
pub(crate) fn create_folders(folder: Res<DataFolder>) {
    let user = folder.user_dir();
    if let Err(e) = std::fs::create_dir_all(&user) {
        error!("cannot create {}: {e}", user.display());
    } else {
        info!(
            "data folder: {}{}",
            folder.root().display(),
            if folder.is_portable() {
                " (portable)"
            } else {
                ""
            }
        );
    }
}
