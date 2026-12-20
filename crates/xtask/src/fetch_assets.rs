//! `cargo xtask fetch-assets`: fetch the Legacy defaults from upstream at a
//! pinned commit into the built-in Content Folder, checking a SHA-256 per file
//! (ADR 0006). The files are upstream's and are never committed here.

use sha2::{Digest, Sha256};
use std::{
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};

/// Upstream repository and the commit the manifest was generated from.
pub const UPSTREAM: &str = "puyonexus/puyovs";
pub const PINNED_COMMIT: &str = "13b628c";

/// The manifest: one `<sha256>  <path>` line per fetched file.
pub const MANIFEST: &str = include_str!("../assets.sha256");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub sha256: String,
    /// Path inside the built-in Content Folder, `/`-separated.
    pub path: String,
}

#[derive(Debug)]
pub enum Error {
    Manifest(String),
    Download {
        path: String,
        reason: String,
    },
    Mismatch {
        path: String,
        expected: String,
        actual: String,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Manifest(m) => write!(f, "bad manifest: {m}"),
            Error::Download { path, reason } => write!(f, "could not download {path}: {reason}"),
            Error::Mismatch {
                path,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "SHA-256 mismatch for {path}: expected {expected}, got {actual}"
                )
            }
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for Error {}

/// Where file bytes come from. `path` is the manifest path.
pub trait Source {
    fn get(&self, path: &str) -> Result<Vec<u8>, String>;
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub downloaded: usize,
    pub cached: usize,
}

pub fn parse_manifest(text: &str) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (hash, path) = line
            .split_once("  ")
            .ok_or_else(|| Error::Manifest(format!("expected '<sha256>  <path>': {line}")))?;
        if hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(Error::Manifest(format!("not a lowercase SHA-256: {hash}")));
        }
        let safe = !path.is_empty()
            && Path::new(path)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && !path.contains('\\');
        if !safe {
            return Err(Error::Manifest(format!("unsafe path: {path}")));
        }
        entries.push(Entry {
            sha256: hash.to_owned(),
            path: path.to_owned(),
        });
    }
    Ok(entries)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Fill `dest` with every manifest file. A file already present with the right
/// hash is kept (the cache); anything else is downloaded and verified before it
/// is written, so a mismatch never leaves a bad file behind.
pub fn fetch(entries: &[Entry], dest: &Path, source: &dyn Source) -> Result<Report, Error> {
    let mut report = Report::default();
    for entry in entries {
        let target = dest.join(&entry.path);
        if let Ok(existing) = fs::read(&target)
            && sha256_hex(&existing) == entry.sha256
        {
            report.cached += 1;
            continue;
        }
        let bytes = source.get(&entry.path).map_err(|reason| Error::Download {
            path: entry.path.clone(),
            reason,
        })?;
        let actual = sha256_hex(&bytes);
        if actual != entry.sha256 {
            return Err(Error::Mismatch {
                path: entry.path.clone(),
                expected: entry.sha256.clone(),
                actual,
            });
        }
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let tmp = target.with_extension("part");
        fs::write(&tmp, &bytes).map_err(io_err(&tmp))?;
        fs::rename(&tmp, &target).map_err(io_err(&target))?;
        report.downloaded += 1;
    }
    Ok(report)
}

/// The CJK fallback font's manifest (ADR 0009): Noto Sans CJK SC and its
/// OFL text, fetched into `fonts/` (the client's `fonts::FONTS_DIR`).
pub const FONTS_MANIFEST: &str = include_str!("../fonts.sha256");
pub const NOTO_CJK_UPSTREAM: &str = "notofonts/noto-cjk";
pub const NOTO_CJK_COMMIT: &str = "f8d157532fbfaeda587e826d4cd5b21a49186f7c";

fn download(url: &str) -> Result<Vec<u8>, String> {
    let mut response = ureq::get(url).call().map_err(|e| e.to_string())?;
    response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

/// Downloads from raw.githubusercontent.com at the pinned commit.
pub struct GithubSource;

impl GithubSource {
    /// Upstream path of a manifest path: `Data/` lives in `Assets/Data/`, the
    /// rest (`Puyo`, `Backgrounds`, `Sounds`) in `Assets/User/`.
    pub fn url(path: &str) -> String {
        let dir = if path.starts_with("Data/") {
            "Assets"
        } else {
            "Assets/User"
        };
        format!("https://raw.githubusercontent.com/{UPSTREAM}/{PINNED_COMMIT}/{dir}/{path}")
    }
}

impl Source for GithubSource {
    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        download(&Self::url(path))
    }
}

/// Downloads the CJK fallback font from `notofonts/noto-cjk` at the pinned
/// commit.
pub struct NotoCjkSource;

impl NotoCjkSource {
    /// Upstream path of a fonts manifest path, or `None` for an unknown one.
    pub fn url(path: &str) -> Option<String> {
        let upstream = match path {
            "NotoSansCJKsc-Regular.otf" => "Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf",
            "NotoSansCJK-OFL.txt" => "Sans/LICENSE",
            _ => return None,
        };
        Some(format!(
            "https://raw.githubusercontent.com/{NOTO_CJK_UPSTREAM}/{NOTO_CJK_COMMIT}/{upstream}"
        ))
    }
}

impl Source for NotoCjkSource {
    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = Self::url(path).ok_or_else(|| format!("no upstream for {path}"))?;
        download(&url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, collections::HashMap};

    struct Fake {
        files: HashMap<&'static str, Vec<u8>>,
        calls: Cell<usize>,
    }

    impl Fake {
        fn new(files: &[(&'static str, &[u8])]) -> Self {
            Self {
                files: files.iter().map(|(p, b)| (*p, b.to_vec())).collect(),
                calls: Cell::new(0),
            }
        }
    }

    impl Source for Fake {
        fn get(&self, path: &str) -> Result<Vec<u8>, String> {
            self.calls.set(self.calls.get() + 1);
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| "404".to_owned())
        }
    }

    fn entry(path: &str, bytes: &[u8]) -> Entry {
        Entry {
            sha256: sha256_hex(bytes),
            path: path.to_owned(),
        }
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn downloads_every_file_into_place() {
        let dir = tempfile::tempdir().unwrap();
        let src = Fake::new(&[("Puyo/Default.png", b"png"), ("Data/border.png", b"b")]);
        let entries = [
            entry("Puyo/Default.png", b"png"),
            entry("Data/border.png", b"b"),
        ];
        let report = fetch(&entries, dir.path(), &src).unwrap();
        assert_eq!(
            report,
            Report {
                downloaded: 2,
                cached: 0
            }
        );
        assert_eq!(fs::read(dir.path().join("Data/border.png")).unwrap(), b"b");
    }

    #[test]
    fn second_run_uses_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let src = Fake::new(&[("Data/a.png", b"a")]);
        let entries = [entry("Data/a.png", b"a")];
        fetch(&entries, dir.path(), &src).unwrap();
        let report = fetch(&entries, dir.path(), &src).unwrap();
        assert_eq!(
            report,
            Report {
                downloaded: 0,
                cached: 1
            }
        );
        assert_eq!(src.calls.get(), 1);
    }

    #[test]
    fn a_corrupted_cache_file_is_fetched_again() {
        let dir = tempfile::tempdir().unwrap();
        let src = Fake::new(&[("Data/a.png", b"a")]);
        let entries = [entry("Data/a.png", b"a")];
        fetch(&entries, dir.path(), &src).unwrap();
        fs::write(dir.path().join("Data/a.png"), b"junk").unwrap();
        assert_eq!(fetch(&entries, dir.path(), &src).unwrap().downloaded, 1);
        assert_eq!(fs::read(dir.path().join("Data/a.png")).unwrap(), b"a");
    }

    #[test]
    fn a_hash_mismatch_fails_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let src = Fake::new(&[("Data/a.png", b"tampered")]);
        let err = fetch(&[entry("Data/a.png", b"a")], dir.path(), &src).unwrap_err();
        assert!(matches!(err, Error::Mismatch { .. }), "{err}");
        assert!(!dir.path().join("Data/a.png").exists());
    }

    #[test]
    fn a_failed_download_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = fetch(&[entry("Data/a.png", b"a")], dir.path(), &Fake::new(&[])).unwrap_err();
        assert!(matches!(err, Error::Download { .. }), "{err}");
    }

    #[test]
    fn manifest_parsing_rejects_bad_lines() {
        let good = format!("# c\n\n{}  Data/a.png\n", sha256_hex(b"a"));
        assert_eq!(parse_manifest(&good).unwrap().len(), 1);
        assert!(parse_manifest("abc  Data/a.png").is_err());
        assert!(parse_manifest(&format!("{}  ../x", sha256_hex(b"a"))).is_err());
        assert!(parse_manifest(&format!("{}  /etc/x", sha256_hex(b"a"))).is_err());
        assert!(parse_manifest(&format!("{} Data/a.png", sha256_hex(b"a"))).is_err());
    }

    #[test]
    fn shipped_manifest_lists_only_the_wanted_files() {
        let entries = parse_manifest(MANIFEST).unwrap();
        assert!(entries.len() > 100);
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert!(paths.contains(&"Puyo/Default.png"));
        for p in &paths {
            assert!(
                p.starts_with("Backgrounds/Forest/")
                    || p.starts_with("Sounds/Default/")
                    || p.starts_with("Data/")
                    || *p == "Puyo/Default.png",
                "unexpected {p}"
            );
            assert!(
                !p.ends_with(".ico") && !p.ends_with("arial.ttf") && !p.ends_with("Settings.json")
            );
            assert!(!p.starts_with("Language/"));
        }
    }

    #[test]
    fn every_font_file_has_a_pinned_upstream() {
        let entries = parse_manifest(FONTS_MANIFEST).unwrap();
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["NotoSansCJKsc-Regular.otf", "NotoSansCJK-OFL.txt"]);
        assert_eq!(
            NotoCjkSource::url("NotoSansCJKsc-Regular.otf").unwrap(),
            "https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf"
        );
        assert!(NotoCjkSource::url("other.otf").is_none());
    }

    #[test]
    fn urls_point_at_the_pinned_commit() {
        assert_eq!(
            GithubSource::url("Puyo/Default.png"),
            "https://raw.githubusercontent.com/puyonexus/puyovs/13b628c/Assets/User/Puyo/Default.png"
        );
        assert_eq!(
            GithubSource::url("Data/border.png"),
            "https://raw.githubusercontent.com/puyonexus/puyovs/13b628c/Assets/Data/border.png"
        );
    }
}
