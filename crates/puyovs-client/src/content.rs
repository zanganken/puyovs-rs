//! Content Folders. For now only the read-only built-in one: the Legacy
//! defaults fetched by `cargo xtask fetch-assets` (ADR 0006).

use bevy::prelude::*;
use puyovs_core::BUILTIN_CONTENT_DIR;
use std::path::{Path, PathBuf};

/// Env var that overrides where the built-in Content Folder is.
pub const BUILTIN_CONTENT_ENV: &str = "PUYOVS_BUILTIN_CONTENT";

/// The built-in Content Folder, if one was found. `None` is normal in tests and
/// in a checkout that never ran `cargo xtask fetch-assets`.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct BuiltinContentFolder(pub Option<PathBuf>);

/// First existing folder among: the env override, `builtin-content` next to the
/// executable (an install), and `builtin-content` at the workspace root (a dev
/// checkout).
pub fn locate_builtin_content(
    env_override: Option<&Path>,
    exe_dir: Option<&Path>,
    dev_root: Option<&Path>,
) -> Option<PathBuf> {
    env_override
        .map(Path::to_owned)
        .into_iter()
        .chain(exe_dir.map(|d| d.join(BUILTIN_CONTENT_DIR)))
        .chain(dev_root.map(|d| d.join(BUILTIN_CONTENT_DIR)))
        .find(|p| p.is_dir())
}

/// [`locate_builtin_content`] against this process's environment.
pub fn find_builtin_content() -> Option<PathBuf> {
    let env = std::env::var_os(BUILTIN_CONTENT_ENV).map(PathBuf::from);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned));
    let dev_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    locate_builtin_content(env.as_deref(), exe_dir.as_deref(), Some(&dev_root))
}

pub(crate) fn insert_builtin_content(mut commands: Commands) {
    let folder = find_builtin_content();
    match &folder {
        Some(p) => info!("built-in Content Folder: {}", p.display()),
        None => warn!("no built-in Content Folder found; run `cargo xtask fetch-assets`"),
    }
    commands.insert_resource(BuiltinContentFolder(folder));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn with_builtin(root: &Path) -> PathBuf {
        let p = root.join(BUILTIN_CONTENT_DIR);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn finds_the_folder_in_a_dev_checkout() {
        let root = tempfile::tempdir().unwrap();
        let expected = with_builtin(root.path());
        assert_eq!(
            locate_builtin_content(None, None, Some(root.path())),
            Some(expected)
        );
    }

    #[test]
    fn prefers_env_then_install_then_dev() {
        let (env, exe, dev) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        let (e, x, d) = (
            with_builtin(env.path()),
            with_builtin(exe.path()),
            with_builtin(dev.path()),
        );
        assert_eq!(
            locate_builtin_content(Some(&e), Some(exe.path()), Some(dev.path())),
            Some(e)
        );
        assert_eq!(
            locate_builtin_content(None, Some(exe.path()), Some(dev.path())),
            Some(x)
        );
        assert_eq!(
            locate_builtin_content(None, None, Some(dev.path())),
            Some(d)
        );
    }

    #[test]
    fn missing_folder_is_none() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            locate_builtin_content(
                Some(&root.path().join("nope")),
                Some(root.path()),
                Some(root.path())
            ),
            None
        );
    }
}
