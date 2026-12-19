//! `cargo xtask conformance [dir]`: runs a local corpus of `.rvs` replays through
//! the game logic, groups failures by first diverging field, and flags
//! regressions against a baseline of previously passing files.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use puyovs_core::{
    conformance::{self, GameLogic, MatchLogic, Outcome},
    replay::ReplayPlayer,
    rvs::Replay,
};

/// What happened to one replay file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    /// The first divergence is a garbage decision too close to the measured
    /// round trip's boundary to tell (see
    /// [`conformance::ROUND_TRIP_TOLERANCE`]). Neither a pass nor a failure.
    Inconclusive {
        /// `forgiveness` or `drop amount`.
        reason: String,
        tick: i32,
        /// Ticks from the boundary.
        margin: u32,
    },
    /// The first diverging field, for example `p.score_val` or `kind`.
    Diverged {
        field: String,
        tick: i32,
    },
    /// The player cannot play this replay yet; carries the cause.
    Unsupported(String),
    /// The file would not read; carries the cause.
    Unreadable(String),
}

impl Verdict {
    /// The group a failure is counted under, or `None` for a pass.
    fn cause(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Passed => None,
            Self::Inconclusive { reason, .. } => Some(("inconclusive", reason.clone())),
            Self::Diverged { field, .. } => Some(("diverged", field.clone())),
            Self::Unsupported(c) => Some(("unsupported", c.clone())),
            Self::Unreadable(c) => Some(("unreadable", c.clone())),
        }
    }
}

/// Reads and judges one replay.
pub fn classify(bytes: &[u8], logic: &dyn GameLogic) -> Verdict {
    let replay = match Replay::read(bytes) {
        Ok(r) => r,
        Err(e) => return Verdict::Unreadable(unreadable_cause(&e)),
    };
    if let Err(u) = ReplayPlayer::new(&replay) {
        return Verdict::Unsupported(u.to_string().replace(|c: char| c.is_ascii_digit(), "N"));
    }
    let run = panic::catch_unwind(AssertUnwindSafe(|| {
        conformance::run("corpus", logic, &replay)
    }));
    match run {
        Ok(Outcome::Passed) => Verdict::Passed,
        Ok(Outcome::Inconclusive {
            divergence,
            reason,
            margin,
            ..
        }) => Verdict::Inconclusive {
            reason: reason.to_string(),
            tick: divergence.tick,
            margin,
        },
        Ok(Outcome::Diverged { divergence, .. }) => Verdict::Diverged {
            field: divergence.field,
            tick: divergence.tick,
        },
        Ok(Outcome::NotImplemented) => Verdict::Unsupported("not implemented".into()),
        Err(_) => Verdict::Diverged {
            field: "panic".into(),
            tick: 0,
        },
    }
}

/// A short, grouping-friendly cause: the error with its numbers blanked.
fn unreadable_cause(e: &puyovs_core::rvs::RvsError) -> String {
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
/// by name (`/`-separated).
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
                        let verdict = match std::fs::read(dir.join(rel)) {
                            Ok(bytes) => classify(&bytes, &MatchLogic),
                            Err(e) => Verdict::Unreadable(format!("io error: {e}")),
                        };
                        mine.push((name, verdict));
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
        .filter(|(n, v)| {
            !matches!(v, Verdict::Passed | Verdict::Inconclusive { .. }) && was.contains(n.as_str())
        })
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
        count(|v| matches!(v, Verdict::Diverged { .. })),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/rvs")
            .join(format!("{name}.rvs"));
        std::fs::read(p).unwrap()
    }

    fn v(field: &str) -> Verdict {
        Verdict::Diverged {
            field: field.into(),
            tick: 1,
        }
    }

    #[test]
    fn a_passing_fixture_passes() {
        assert_eq!(
            classify(&fixture("tsu-2p-spectator-standard"), &MatchLogic),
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
        assert_eq!(
            classify(&replay, &MatchLogic),
            Verdict::Unsupported("rule set N is not supported yet".into())
        );
    }

    #[test]
    fn garbage_is_unreadable() {
        assert!(matches!(
            classify(b"definitely not a replay", &MatchLogic),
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
        fn simulate(
            &self,
            _: &Replay,
        ) -> Result<Box<dyn conformance::Simulation>, conformance::NotImplemented> {
            Ok(Box::new(NoObservations))
        }
    }

    #[test]
    fn a_divergence_is_grouped_by_its_first_field() {
        assert!(matches!(
            classify(&fixture("tsu-2p-spectator-standard"), &Silent),
            Verdict::Diverged { field, .. } if field == "kind"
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

    #[test]
    fn baseline_lists_passes_and_flags_only_regressions() {
        let before = vec![
            ("a.rvs".to_owned(), Verdict::Passed),
            ("b.rvs".to_owned(), Verdict::Passed),
            ("c.rvs".to_owned(), v("kind")),
        ];
        let baseline = write_baseline(&before);
        assert_eq!(baseline, "a.rvs\nb.rvs\n");
        let after = vec![
            ("a.rvs".to_owned(), Verdict::Passed),
            ("b.rvs".to_owned(), v("g.amount")),
            ("c.rvs".to_owned(), Verdict::Passed),
            ("d.rvs".to_owned(), v("kind")),
        ];
        assert_eq!(regressions(&baseline, &after), ["b.rvs"]);
    }

    fn jitter() -> Verdict {
        Verdict::Inconclusive {
            reason: "forgiveness".into(),
            tick: 1,
            margin: 1,
        }
    }

    #[test]
    fn a_pass_that_turns_inconclusive_is_not_a_regression() {
        let baseline = "a.rvs\nb.rvs\n";
        let after = vec![
            ("a.rvs".to_owned(), jitter()),
            ("b.rvs".to_owned(), v("kind")),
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
            ("c".to_owned(), v("kind")),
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
            ("b".to_owned(), v("kind")),
            ("c".to_owned(), v("g.amount")),
            ("d".to_owned(), v("g.amount")),
            ("e".to_owned(), Verdict::Unsupported("cpu".into())),
            ("f".to_owned(), Verdict::Unreadable("bad".into())),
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
