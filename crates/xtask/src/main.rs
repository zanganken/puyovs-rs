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

const CONFORMANCE_USAGE: &str = "usage: cargo xtask conformance [dir] [--baseline FILE] [--write-baseline]\n  \
     dir         replays to run (default: corpus/rvs)\n  \
     --baseline  baseline file (default: corpus/conformance-baseline.txt)\n  \
     --write-baseline  record the passing files as the new baseline";

fn run_conformance(args: Vec<String>) -> ExitCode {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut dir = root.join("corpus/rvs");
    let mut baseline = root.join("corpus/conformance-baseline.txt");
    let mut write = false;
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--write-baseline" => write = true,
            "--baseline" => match args.next() {
                Some(f) => baseline = PathBuf::from(f),
                None => {
                    eprintln!("{CONFORMANCE_USAGE}");
                    return ExitCode::FAILURE;
                }
            },
            "-h" | "--help" => {
                println!("{CONFORMANCE_USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => dir = PathBuf::from(a),
        }
    }
    // The workspace caps builds at 4 jobs; the corpus run follows suit.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let results = match conformance::run_dir(&dir, threads) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("cannot read {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    };
    print!("{}", conformance::summary(&results));
    if write {
        if let Err(e) = std::fs::write(&baseline, conformance::write_baseline(&results)) {
            eprintln!("cannot write {}: {e}", baseline.display());
            return ExitCode::FAILURE;
        }
        println!("\nbaseline written: {}", baseline.display());
        return ExitCode::SUCCESS;
    }
    match std::fs::read_to_string(&baseline) {
        Ok(text) => {
            let regressed = conformance::regressions(&text, &results);
            if regressed.is_empty() {
                println!("\nno regressions against {}", baseline.display());
            } else {
                println!(
                    "\nREGRESSIONS ({} passed in the baseline):",
                    regressed.len()
                );
                for n in &regressed {
                    println!("  {n}");
                }
                return ExitCode::FAILURE;
            }
        }
        Err(_) => println!(
            "\nno baseline at {}; --write-baseline records one",
            baseline.display()
        ),
    }
    ExitCode::SUCCESS
}
