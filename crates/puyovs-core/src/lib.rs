//! Game logic. Must not depend on Bevy.

pub mod conformance;
pub mod game;
mod legacy_float;
pub mod message;
pub mod replay;
pub mod rvs;

/// The app's semver, shared by every crate through the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Folder name of the read-only built-in Content Folder: the Legacy defaults
/// fetched by `cargo xtask fetch-assets` (ADR 0006). Never committed.
/// A path shared by the client and xtask, not game logic.
pub const BUILTIN_CONTENT_DIR: &str = "builtin-content";

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_workspace_semver() {
        assert_eq!(super::VERSION, "0.1.0");
    }
}
