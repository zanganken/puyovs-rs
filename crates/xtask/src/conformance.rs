//! `cargo xtask conformance [dir | file]`: runs a local corpus of `.rvs`
//! replays through the game logic, groups failures by first diverging field,
//! and flags regressions against a baseline of previously passing files. On a
//! single file it also prints that file's Divergence report.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use puyovs_core::{
    conformance::{self, Field, GameLogic, Inconclusive, MatchLogic, Outcome, ReplaySource},
    replay::Unsupported,
    rvs::{Replay, RvsError},
};

/// What happened to one replay file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    /// The first divergence is a garbage decision too close to the measured
    /// round trip's boundary to tell (see
    /// [`conformance::ROUND_TRIP_TOLERANCE`]). Neither a pass nor a failure.
    Inconclusive {
        reason: Inconclusive,
        tick: i32,
        /// Ticks from the boundary.
        margin: u32,
    },
    /// The first diverging field, for example `p.score_val` or `kind`.
    Diverged {
        field: Field,
        tick: i32,
    },
    /// The game logic panicked.
    Panicked,
    /// The player cannot play this replay; carries the cause.
    Unsupported(Unsupported),
    /// The file would not read; carries the cause.
    Unreadable(Unreadable),
}

/// Why a file would not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    Io(io::ErrorKind),
    Replay(RvsError),
}

impl Verdict {
    /// The group a failure is counted under, or `None` for a pass. Numbers
    /// that differ from file to file (a rules number, a Seat) are left out.
    fn cause(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Passed => None,
            Self::Inconclusive { reason, .. } => Some(("inconclusive", reason.to_string())),
            Self::Diverged { field, .. } => Some(("diverged", field.to_string())),
            Self::Panicked => Some(("diverged", "panic".into())),
            Self::Unsupported(u) => Some((
                "unsupported",
                match u {
                    Unsupported::RuleSet(_) => "rule set N is not supported yet".into(),
                    Unsupported::Seat(_) => "seat N is not a human or online seat".into(),
                },
            )),
            Self::Unreadable(Unreadable::Io(kind)) => {
                Some(("unreadable", format!("io error: {kind}")))
            }
            Self::Unreadable(Unreadable::Replay(e)) => Some(("unreadable", unreadable_cause(e))),
        }
    }

    fn failed(&self) -> bool {
        !matches!(self, Self::Passed | Self::Inconclusive { .. })
    }
}

/// Reads and judges one replay. `Some` report when it did not pass.
pub fn classify(
    bytes: &[u8],
    logic: &dyn GameLogic,
    source: ReplaySource<'_>,
) -> (Verdict, Option<String>) {
    let replay = match Replay::read(bytes) {
        Ok(r) => r,
        Err(e) => return (Verdict::Unreadable(Unreadable::Replay(e)), None),
    };
    let run = panic::catch_unwind(AssertUnwindSafe(|| {
        conformance::run(source, logic, &replay)
    }));
    match run {
        Ok(Outcome::Passed) => (Verdict::Passed, None),
        Ok(Outcome::Inconclusive {
            divergence,
            reason,
            margin,
            report,
            ..
        }) => (
            Verdict::Inconclusive {
                reason,
                tick: divergence.tick,
                margin,
            },
            Some(report),
        ),
        Ok(Outcome::Diverged { divergence, report }) => (
            Verdict::Diverged {
                field: divergence.field,
                tick: divergence.tick,
            },
            Some(report),
        ),
        Ok(Outcome::Unsupported(cause)) => (Verdict::Unsupported(cause), None),
        Err(_) => (Verdict::Panicked, None),
    }
}

/// Reads and judges the replay at `path`.
pub fn classify_file(path: &Path, logic: &dyn GameLogic) -> (Verdict, Option<String>) {
    match std::fs::read(path) {
        Ok(bytes) => classify(&bytes, logic, ReplaySource::File(path)),
        Err(e) => (Verdict::Unreadable(Unreadable::Io(e.kind())), None),
    }
}

/// A short, grouping-friendly cause: the error with its numbers blanked.
fn unreadable_cause(e: &RvsError) -> String {
    e.to_string()
        .split(':')
        .next()
        .unwrap_or_default()
        .replace(|c: char| c.is_ascii_digit(), "N")
}

/// Every `.rvs` file under `dir`, sorted, as paths relative to `dir`.
pub fn find_replays(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rvs"))
            {
                out.push(path.strip_prefix(dir).unwrap_or(&path).to_path_buf());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Judges every file under `dir` on `threads` threads. Results come back sorted
/// by name (`/`-separated, relative to `dir`).
pub fn run_dir(dir: &Path, threads: usize) -> std::io::Result<Vec<(String, Verdict)>> {
    let files = find_replays(dir)?;
    let next = AtomicUsize::new(0);
    // Panics are caught and counted; keep their messages off the terminal.
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let mut results: Vec<(String, Verdict)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads.max(1))
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(rel) = files.get(i) else { break };
                        let name = rel.to_string_lossy().replace('\\', "/");
                        mine.push((name, classify_file(&dir.join(rel), &MatchLogic).0));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("worker panicked"))
            .collect()
    });
    panic::set_hook(hook);
    results.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(results)
}

/// The names of the passing files, one per line, sorted.
pub fn write_baseline(results: &[(String, Verdict)]) -> String {
    let mut out = String::new();
    for (name, v) in results {
        if *v == Verdict::Passed {
            out.push_str(name);
            out.push('\n');
        }
    }
    out
}

/// Files the baseline lists as passing that now fail. A file that has gone
/// missing is not a regression, nor is one that is now inconclusive: it
/// could have gone either way.
pub fn regressions(baseline: &str, results: &[(String, Verdict)]) -> Vec<String> {
    let was: BTreeSet<&str> = baseline.lines().filter(|l| !l.is_empty()).collect();
    results
        .iter()
        .filter(|(n, v)| v.failed() && was.contains(n.as_str()))
        .map(|(n, _)| n.clone())
        .collect()
}

/// The printed summary: totals, then each failure group with a few examples.
pub fn summary(results: &[(String, Verdict)]) -> String {
    let count = |f: fn(&Verdict) -> bool| results.iter().filter(|(_, v)| f(v)).count();
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{} files: {} passed, {} inconclusive, {} diverged, {} unsupported, {} unreadable",
        results.len(),
        count(|v| *v == Verdict::Passed),
        count(|v| matches!(v, Verdict::Inconclusive { .. })),
        count(|v| matches!(v, Verdict::Diverged { .. } | Verdict::Panicked)),
        count(|v| matches!(v, Verdict::Unsupported(_))),
        count(|v| matches!(v, Verdict::Unreadable(_))),
    );
    let mut groups: BTreeMap<(&str, String), Vec<&str>> = BTreeMap::new();
    for (name, v) in results {
        if let Some(cause) = v.cause() {
            groups.entry(cause).or_default().push(name);
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    for ((kind, cause), names) in groups {
        let _ = writeln!(s, "\n{:>6}  {kind}: {cause}", names.len());
        for n in names.iter().take(3) {
            let _ = writeln!(s, "          e.g. {n}");
        }
    }
    s
}

pub const USAGE: &str = "usage: cargo xtask conformance [dir | file] [--baseline FILE] [--write-baseline]\n  \
     dir         replays to run, searched recursively (default: corpus/rvs)\n  \
     file        one replay: also prints its Divergence report\n  \
     --baseline  baseline file (default: corpus/conformance-baseline.txt)\n  \
     --write-baseline  record the passing files as the new baseline";

/// `cargo xtask conformance` with `args` (after the command name), from the
/// workspace `root`. Returns whether it succeeded and what to print.
pub fn cli(args: &[String], root: &Path) -> (bool, String) {
    let mut target = root.join("corpus/rvs");
    let mut baseline = root.join("corpus/conformance-baseline.txt");
    let mut write = false;
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--write-baseline" => write = true,
            "--baseline" => match args.next() {
                Some(f) => baseline = PathBuf::from(f),
                None => return (false, format!("{USAGE}\n")),
            },
            "-h" | "--help" => return (true, format!("{USAGE}\n")),
            _ => target = PathBuf::from(a),
        }
    }
    let mut out = String::new();
    if target.is_file() {
        let name = target.display().to_string();
        let (verdict, report) = classify_file(&target, &MatchLogic);
        let results = [(name, verdict.clone())];
        out.push_str(&summary(&results));
        if let Some(report) = report {
            let _ = write!(out, "\n{report}");
        }
        return (!verdict.failed(), out);
    }
    // The workspace caps builds at 4 jobs; the corpus run follows suit.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let results = match run_dir(&target, threads) {
        Ok(r) => r,
        Err(e) => return (false, format!("cannot read {}: {e}\n", target.display())),
    };
    out.push_str(&summary(&results));
    if write {
        if let Err(e) = std::fs::write(&baseline, write_baseline(&results)) {
            let _ = writeln!(out, "cannot write {}: {e}", baseline.display());
            return (false, out);
        }
        let _ = writeln!(out, "\nbaseline written: {}", baseline.display());
        return (true, out);
    }
    match std::fs::read_to_string(&baseline) {
        Ok(text) => {
            let regressed = regressions(&text, &results);
            if regressed.is_empty() {
                let _ = writeln!(out, "\nno regressions against {}", baseline.display());
            } else {
                let _ = writeln!(
                    out,
                    "\nREGRESSIONS ({} passed in the baseline):",
                    regressed.len()
                );
                for n in &regressed {
                    let _ = writeln!(out, "  {n}");
                }
                return (false, out);
            }
        }
        Err(_) => {
            let _ = writeln!(
                out,
                "\nno baseline at {}; --write-baseline records one",
                baseline.display()
            );
        }
    }
    (true, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/rvs")
            .join(format!("{name}.rvs"));
        std::fs::read(p).unwrap()
    }

    fn v(field: Field) -> Verdict {
        Verdict::Diverged { field, tick: 1 }
    }

    const KIND: Field = Field::Kind;
    const AMOUNT: Field = Field::Value("g", "amount");

    fn judged(bytes: &[u8], logic: &dyn GameLogic) -> Verdict {
        classify(bytes, logic, ReplaySource::File(Path::new("x.rvs"))).0
    }

    #[test]
    fn a_passing_fixture_passes() {
        assert_eq!(
            judged(&fixture("tsu-2p-spectator-standard"), &MatchLogic),
            Verdict::Passed
        );
    }

    #[test]
    fn an_offline_replay_is_unsupported_with_its_cause() {
        // The corpus holds only online Rule Sets: a Fever replay with its
        // rules number changed to Excavation (9) stands in for an offline
        // one.
        let mut replay = fixture("fever-2p-1");
        replay[40..44].copy_from_slice(&9_i32.to_le_bytes());
        let verdict = judged(&replay, &MatchLogic);
        assert_eq!(verdict, Verdict::Unsupported(Unsupported::RuleSet(9)));
        assert_eq!(
            verdict.cause(),
            Some(("unsupported", "rule set N is not supported yet".into()))
        );
    }

    #[test]
    fn garbage_is_unreadable() {
        assert!(matches!(
            judged(b"definitely not a replay", &MatchLogic),
            Verdict::Unreadable(_)
        ));
    }

    /// Logic that recomputes nothing, so every recorded message is missing.
    struct Silent;
    struct NoObservations;
    impl conformance::Simulation for NoObservations {
        fn observations(&self) -> Vec<conformance::Observation> {
            Vec::new()
        }
        fn boards_at(&self, _: i32) -> Vec<Vec<String>> {
            Vec::new()
        }
    }
    impl GameLogic for Silent {
        fn simulate(&self, _: &Replay) -> Result<Box<dyn conformance::Simulation>, Unsupported> {
            Ok(Box::new(NoObservations))
        }
    }

    #[test]
    fn a_divergence_is_grouped_by_its_first_field() {
        assert!(matches!(
            judged(&fixture("tsu-2p-spectator-standard"), &Silent),
            Verdict::Diverged {
                field: Field::Kind,
                ..
            }
        ));
    }

    #[test]
    fn run_dir_walks_subdirectories_in_parallel_and_sorts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(
            dir.path().join("sub/b.rvs"),
            fixture("tsu-2p-spectator-standard"),
        )
        .unwrap();
        std::fs::write(dir.path().join("a.rvs"), b"junk").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"ignored").unwrap();
        let r = run_dir(dir.path(), 4).unwrap();
        let names: Vec<_> = r.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a.rvs", "sub/b.rvs"]);
        assert_eq!(r[1].1, Verdict::Passed);
    }

    /// A copy of a fixture whose first recorded `p` claims 1000 more
    /// points than its Seat scores, so that it diverges there.
    fn diverging_replay() -> Vec<u8> {
        let mut replay = Replay::read(&fixture("tsu-2p-spectator-standard")).unwrap();
        let place = replay
            .players
            .iter_mut()
            .flat_map(|p| &mut p.messages)
            .find_map(|m| match &mut m.message {
                puyovs_core::message::GameMessage::Place(p) => Some(p),
                _ => None,
            })
            .unwrap();
        place.score_val += 1000;
        replay.write().unwrap()
    }

    /// The `Re-run:` command of a corpus file's report runs that file
    /// alone, and prints its report again.
    #[test]
    fn a_files_rerun_command_runs_just_that_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub dir")).unwrap();
        let file = dir.path().join("sub dir/TSU_(1)_a.rvs");
        std::fs::write(&file, diverging_replay()).unwrap();
        std::fs::write(dir.path().join("other.rvs"), b"junk").unwrap();

        let (verdict, report) = classify_file(&file, &MatchLogic);
        assert!(matches!(verdict, Verdict::Diverged { .. }), "{verdict:?}");
        let report = report.unwrap();
        let command = report
            .lines()
            .find_map(|l| l.strip_prefix("Re-run: cargo xtask conformance "))
            .unwrap_or_else(|| panic!("{report}"));
        // The command line as a shell would split it: one quoted word.
        let word = command
            .strip_prefix('\'')
            .and_then(|w| w.strip_suffix('\''))
            .unwrap_or(command)
            .replace(r"'\''", "'");
        let (ok, out) = cli(&[word], dir.path());
        assert!(!ok, "{out}");
        assert!(out.starts_with("1 files: 0 passed"), "{out}");
        assert!(out.contains("Field:    p.score_val"), "{out}");
        assert!(out.contains(command), "{out}");
    }

    #[test]
    fn baseline_lists_passes_and_flags_only_regressions() {
        let before = vec![
            ("a.rvs".to_owned(), Verdict::Passed),
            ("b.rvs".to_owned(), Verdict::Passed),
            ("c.rvs".to_owned(), v(KIND)),
        ];
        let baseline = write_baseline(&before);
        assert_eq!(baseline, "a.rvs\nb.rvs\n");
        let after = vec![
            ("a.rvs".to_owned(), Verdict::Passed),
            ("b.rvs".to_owned(), v(AMOUNT)),
            ("c.rvs".to_owned(), Verdict::Passed),
            ("d.rvs".to_owned(), v(KIND)),
        ];
        assert_eq!(regressions(&baseline, &after), ["b.rvs"]);
    }

    fn jitter() -> Verdict {
        Verdict::Inconclusive {
            reason: Inconclusive::Forgiveness,
            tick: 1,
            margin: 1,
        }
    }

    #[test]
    fn a_pass_that_turns_inconclusive_is_not_a_regression() {
        let baseline = "a.rvs\nb.rvs\n";
        let after = vec![
            ("a.rvs".to_owned(), jitter()),
            ("b.rvs".to_owned(), v(KIND)),
        ];
        assert_eq!(regressions(baseline, &after), ["b.rvs"]);
        // Only passes go into a baseline.
        assert_eq!(write_baseline(&after), "");
    }

    #[test]
    fn summary_counts_inconclusive_files_in_their_own_group() {
        let r = vec![
            ("a".to_owned(), Verdict::Passed),
            ("b".to_owned(), jitter()),
            ("c".to_owned(), v(KIND)),
        ];
        let s = summary(&r);
        assert!(
            s.starts_with(
                "3 files: 1 passed, 1 inconclusive, 1 diverged, 0 unsupported, 0 unreadable\n"
            ),
            "{s}"
        );
        assert!(s.contains("1  inconclusive: forgiveness"), "{s}");
        assert!(s.contains("1  diverged: kind"), "{s}");
    }

    #[test]
    fn summary_groups_by_field_largest_first() {
        let r = vec![
            ("a".to_owned(), Verdict::Passed),
            ("b".to_owned(), v(KIND)),
            ("c".to_owned(), v(AMOUNT)),
            ("d".to_owned(), v(AMOUNT)),
            ("e".to_owned(), Verdict::Unsupported(Unsupported::Seat(1))),
            (
                "f".to_owned(),
                Verdict::Unreadable(Unreadable::Replay(RvsError::BadMagic)),
            ),
        ];
        let s = summary(&r);
        assert!(
            s.starts_with(
                "6 files: 1 passed, 0 inconclusive, 3 diverged, 1 unsupported, 1 unreadable\n"
            ),
            "{s}"
        );
        assert!(s.find("2  diverged: g.amount").unwrap() < s.find("1  diverged: kind").unwrap());
        assert!(s.contains("e.g. c"));
    }
}
