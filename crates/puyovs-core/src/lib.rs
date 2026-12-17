//! Game logic. Must not depend on Bevy.

/// The app's semver, shared by every crate through the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_workspace_semver() {
        assert_eq!(super::VERSION, "0.1.0");
    }
}
