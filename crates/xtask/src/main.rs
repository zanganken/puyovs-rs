//! Dev tasks: `cargo xtask <command>`. `dist` lands in a later ticket.
use std::{path::PathBuf, process::ExitCode};
use xtask::{
    conformance,
    fetch_assets::{self, GithubSource},
};

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("fetch-assets") => match run_fetch_assets() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("fetch-assets failed: {e}");
                ExitCode::FAILURE
            }
        },
        Some("conformance") => run_conformance(std::env::args().skip(2).collect()),
        Some(other) => {
            eprintln!("unknown xtask command: {other}");
            ExitCode::FAILURE
        }
        None => {
            eprintln!("usage: cargo xtask <fetch-assets | conformance>");
            ExitCode::FAILURE
        }
    }
}

fn run_fetch_assets() -> Result<(), fetch_assets::Error> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dest = root.join(puyovs_core::BUILTIN_CONTENT_DIR);
    let entries = fetch_assets::parse_manifest(fetch_assets::MANIFEST)?;
    let report = fetch_assets::fetch(&entries, &dest, &GithubSource)?;
    println!(
        "{}: {} downloaded, {} already cached ({} files, {} @ {})",
        dest.display(),
        report.downloaded,
        report.cached,
        entries.len(),
        fetch_assets::UPSTREAM,
        fetch_assets::PINNED_COMMIT
    );
    Ok(())
}

fn run_conformance(args: Vec<String>) -> ExitCode {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (ok, out) = conformance::cli(&args, &root);
    print!("{out}");
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
