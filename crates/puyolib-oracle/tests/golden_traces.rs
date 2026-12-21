//! Every committed golden trace replays through Rust Remote Seats (Local
//! Seats, from the buttons held, for an offline one) and shows
//! the same board, next queue, score, garbage queues and Phase (and in
//! Fever, fever state) as headless Puyolib at every Tick.

use std::path::{Path, PathBuf};

use puyolib_oracle::{SeatState, Trace, check};

fn traces() -> Vec<(String, PathBuf)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces");
    let mut found: Vec<_> = std::fs::read_dir(&dir)
        .expect("traces folder")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    found.sort();
    found
}

fn load(path: &Path) -> Trace {
    Trace::parse(&std::fs::read_to_string(path).expect("readable trace")).expect("valid trace")
}

fn trace(name: &str) -> Trace {
    let (_, path) = traces()
        .into_iter()
        .find(|(n, _)| n == name)
        .expect("trace exists");
    load(&path)
}

const TRACES: [&str; 16] = [
    "efvs-custom-options",
    "efvs-default",
    "efvs-offline",
    "fever-custom-options",
    "fever-default",
    "fever-offline",
    "fever-offline-late-offset",
    "fever15-custom-options",
    "fever15-default",
    "tsu-counter-attack",
    "tsu-custom-colours",
    "tsu-custom-options",
    "tsu-default",
    "tsu-loss-confirm-seat1-wins",
    "tsu-loss-confirm-seat2-wins",
    "tsu-offline",
];

#[test]
fn trace_list_is_the_committed_set() {
    let on_disk: Vec<String> = traces().into_iter().map(|(n, _)| n).collect();
    assert_eq!(on_disk, TRACES);
}

macro_rules! trace_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() {
                match check($name, &trace($name)) {
                    Ok(summary) => println!("{}: pass ({summary})", $name),
                    Err(report) => panic!("{report}"),
                }
            }
        )*

        /// Each trace's test, by its function name, and its trace.
        const TRACE_TESTS: &[(&str, &str)] = &[$((stringify!($test), $name)),*];
    };
}

/// A report's `Re-run:` command runs exactly the failing trace's test: its
/// `--exact` filter is that test's function name.
#[test]
fn a_traces_rerun_command_selects_its_own_test() {
    assert_eq!(TRACE_TESTS.len(), TRACES.len());
    for (test, name) in TRACE_TESTS {
        let mut t = trace(name);
        // Any divergence will do: a score Seat 1 never has.
        for record in &mut t.ticks {
            record.seats[0].score += 1_000_000;
        }
        let report = check(name, &t).expect_err("must diverge");
        assert!(
            report.contains(&format!(
                "Re-run: cargo test -p puyolib-oracle --test golden_traces -- {test} --exact --nocapture"
            )),
            "{report}"
        );
    }
}

trace_tests! {
    efvs_custom_options => "efvs-custom-options",
    efvs_default => "efvs-default",
    efvs_offline => "efvs-offline",
    fever_custom_options => "fever-custom-options",
    fever_default => "fever-default",
    fever_offline => "fever-offline",
    fever_offline_late_offset => "fever-offline-late-offset",
    fever15_custom_options => "fever15-custom-options",
    fever15_default => "fever15-default",
    tsu_counter_attack => "tsu-counter-attack",
    tsu_custom_colours => "tsu-custom-colours",
    tsu_custom_options => "tsu-custom-options",
    tsu_default => "tsu-default",
    tsu_loss_confirm_seat1_wins => "tsu-loss-confirm-seat1-wins",
    tsu_loss_confirm_seat2_wins => "tsu-loss-confirm-seat2-wins",
    tsu_offline => "tsu-offline",
}

/// Each time one of Legacy's Seats reached its garbage drop with garbage
/// due: `true` if it fell, `false` if Legacy forgave the turn and kept it
/// for a later one.
fn drops(t: &Trace) -> Vec<bool> {
    let nuisance = |s: &SeatState| s.board.matches('o').count();
    // FALLGARBAGE, the Phase after the drop.
    const FALL_GARBAGE: i32 = 42;
    let mut drops = Vec::new();
    for w in t.ticks.windows(2) {
        for (before, after) in w[0].seats.iter().zip(&w[1].seats) {
            if after.phase != FALL_GARBAGE || before.phase == FALL_GARBAGE {
                continue;
            }
            let due = if after.fever == Some(1) {
                after.fever_gq.unwrap_or(0)
            } else {
                after.gq
            };
            if nuisance(after) > nuisance(before) {
                drops.push(true);
            } else if due > 0 {
                drops.push(false);
            }
        }
    }
    drops
}

/// The offline traces hold both sides of Legacy's drop timing: turns on
/// which the garbage due fell, and turns Legacy forgave, where it waited for
/// a later one. Their own tests above compare the board and both garbage
/// trays with Legacy's on every Tick, so a drop a turn early or late here
/// is a divergence.
#[test]
fn the_offline_traces_cover_garbage_that_falls_and_garbage_that_waits() {
    for name in ["efvs-offline", "fever-offline", "tsu-offline"] {
        let drops = drops(&trace(name));
        assert!(drops.contains(&true), "{name}: no garbage dropped");
        assert!(drops.contains(&false), "{name}: no garbage forgiven");
    }
}

#[test]
fn the_tsu_traces_cover_garbage_and_forgiveness() {
    for name in [
        "tsu-default",
        "tsu-custom-options",
        "tsu-custom-colours",
        "tsu-counter-attack",
    ] {
        let t = trace(name);
        let sent = |prefix: &str| {
            t.ticks
                .iter()
                .flat_map(|r| &r.out)
                .filter(|(_, m)| m.starts_with(prefix))
                .count()
        };
        assert!(sent("g|") > 0, "{name}: no garbage dropped");
        assert!(sent("l") > 0, "{name}: nobody lost");
        let forgiven: usize = t.ticks.iter().map(|r| r.forgiven.len()).sum();
        assert!(forgiven > 0, "{name}: no garbage forgiven");
    }
}

#[test]
fn the_fever_traces_cover_fevers_offsets_and_every_shape() {
    for name in ["fever-default", "fever15-default"] {
        let t = trace(name);
        let sent = |m: &str| {
            t.ticks
                .iter()
                .flat_map(|r| &r.out)
                .filter(|(_, s)| s == m)
                .count()
        };
        assert!(sent("fe") > 0, "{name}: no fever ended");
        assert!(sent("fc") > 0, "{name}: no fever went on");
        assert!(sent("fo") > 0, "{name}: no offset");
        let in_fever = |seat: usize| t.ticks.iter().any(|r| r.seats[seat].fever == Some(1));
        assert!(in_fever(0) && in_fever(1), "{name}: a Seat never in fever");
        // Accord deals triplets, transposed triplets, quadruplets and big
        // pieces in its first 16 pieces.
        assert_eq!(t.header.seats[0].character, 0, "{name}");
        let placed = t
            .ticks
            .iter()
            .flat_map(|r| &r.out)
            .filter(|(s, m)| *s == 0 && m.starts_with("p|"))
            .count();
        assert!(placed >= 16, "{name}: only {placed} pieces");
    }
}

#[test]
fn every_online_rule_set_has_a_custom_options_trace() {
    for rule_set in ["tsu", "fever", "fever15", "efvs"] {
        let custom = TRACES.iter().map(|n| (n, trace(n))).find(|(_, t)| {
            let o = t.header.options;
            t.header.rule_set == rule_set
                && o.margin_time != 192
                && o.required_chain > 0
                && (rule_set == "tsu" || o.fever_power != 100)
        });
        assert!(custom.is_some(), "{rule_set}: no custom room options");
    }
    // Fixed colours other than the default 4, in each Rule Set.
    for rule_set in ["tsu", "fever", "fever15", "efvs"] {
        assert!(
            TRACES
                .iter()
                .map(|n| trace(n))
                .any(|t| t.header.rule_set == rule_set
                    && t.header.seats.iter().all(|s| s.colors != 4)),
            "{rule_set}: only 4 colours"
        );
    }
}

#[test]
fn the_endless_fever_vs_trace_outlasts_its_fever_time() {
    let t = trace("efvs-default");
    assert_eq!(t.header.rule_set, "efvs");
    // Both Seats start with a full gauge and 270 garbage on the normal tray.
    let first = &t.ticks[0];
    for s in &first.seats {
        assert_eq!((s.fever_count, s.gq), (Some(7), 270));
    }
    // 99 seconds of fever time, which never run down: no fever ends, though
    // the match goes on past them, and everyone stays in fever.
    let started = t
        .ticks
        .iter()
        .find(|r| r.seats.iter().all(|s| s.fever == Some(1)))
        .expect("both Seats in fever")
        .t;
    let last = t.ticks.last().expect("records").t;
    assert!(last > started + 99 * 60, "ends at Tick {last}");
    let sent = |m: &str| {
        t.ticks
            .iter()
            .flat_map(|r| &r.out)
            .filter(|(_, s)| s == m)
            .count()
    };
    assert_eq!(sent("fe"), 0);
    assert!(sent("fc") > 0 && sent("fo") > 0 && sent("l") > 0);
}

/// Legacy Rule `forgive-garbage`: every online trace has turns where a Seat had
/// garbage due when it sent `n`, and the Rust Remote Seats agree each time
/// (the desync check computes the `g` or `n` they expect).
#[test]
fn forgive_garbage() {
    for name in TRACES.into_iter().filter(|n| !n.contains("-offline")) {
        let t = trace(name);
        let forgiven: usize = t.ticks.iter().map(|r| r.forgiven.len()).sum();
        assert!(forgiven > 0, "{name}: no garbage forgiven");
        check(name, &t).unwrap_or_else(|report| panic!("{report}"));
    }
}

/// Legacy Rule `fever-chain-length`: the fever traces lengthen the fever
/// chain after a success and shorten it by 1 and by 2 after failures,
/// always within 3-15, and the Rust Seats follow every step.
#[test]
fn fever_chain_length() {
    let mut steps = std::collections::BTreeSet::new();
    for name in TRACES.iter().filter(|n| !n.starts_with("tsu")) {
        let t = trace(name);
        for seat in 0..2 {
            let lengths: Vec<i32> = t
                .ticks
                .iter()
                .filter_map(|r| r.seats[seat].fever_chain)
                .collect();
            assert!(lengths.iter().all(|l| (3..=15).contains(l)), "{name}");
            steps.extend(lengths.windows(2).map(|w| w[1] - w[0]).filter(|d| *d != 0));
        }
        check(name, &t).unwrap_or_else(|report| panic!("{report}"));
    }
    for step in [1, -1, -2] {
        assert!(steps.contains(&step), "no fever chain step of {step}");
    }
}

/// The `tsu-default` trace with seat 2's score raised by 1000 on the first
/// record after Tick 1000 where it has scored, and optionally an x87 note
/// there. Returns the trace and the record's Tick.
fn tampered(x87: bool) -> (Trace, u64) {
    let (_, path) = traces()
        .into_iter()
        .find(|(n, _)| n == "tsu-default")
        .expect("trace exists");
    let text = std::fs::read_to_string(path).expect("readable trace");
    let mut tick = None;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let mut v: serde_json::Value = serde_json::from_str(line).expect("json line");
            let t = v.get("t").and_then(|t| t.as_u64());
            if let Some(t) = t
                && tick.is_none()
                && t > 1000
                && v["seats"][1]["score"].as_i64() > Some(0)
            {
                tick = Some(t);
                let score = v["seats"][1]["score"].as_i64().unwrap();
                v["seats"][1]["score"] = (score + 1000).into();
                if x87 {
                    v["x87"] = serde_json::json!([[1, "attack v32=1 x87=2"]]);
                }
            }
            v.to_string()
        })
        .collect();
    let trace = Trace::parse(&lines.join("\n")).expect("valid trace");
    (trace, tick.expect("a record to tamper with"))
}

#[test]
fn a_tampered_trace_reports_the_first_divergence() {
    let (t, tick) = tampered(false);
    let report = check("tsu-default", &t).expect_err("must diverge");
    assert!(report.contains(&format!("Tick:     {tick}")), "{report}");
    assert!(report.contains("Seat:     2"), "{report}");
    assert!(report.contains("Field:    score"), "{report}");
    assert!(report.contains("Seat 2 Legacy | Seat 2 Rust"), "{report}");
    assert!(report.contains("Last 10 messages"), "{report}");
    assert!(
        report.contains(
            "Re-run: cargo test -p puyolib-oracle --test golden_traces -- tsu_default --exact --nocapture"
        ),
        "{report}"
    );
}

#[test]
fn a_trace_that_ends_mid_turn_is_compared_up_to_its_end() {
    // Cut `tsu-default` just after a Seat's `p`: Legacy's last state is that
    // Tick's, while the Rust Seat plays the rest of the turn.
    let (_, path) = traces()
        .into_iter()
        .find(|(n, _)| n == "tsu-default")
        .expect("trace exists");
    let text = std::fs::read_to_string(path).expect("readable trace");
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines
        .iter()
        .skip(200)
        .position(|l| l.contains("\"p|"))
        .expect("a placement")
        + 201;
    let t = Trace::parse(&lines[..=cut].join("\n")).expect("valid trace");
    check("tsu-default", &t).expect("compared only up to the last record");
}

#[test]
fn an_x87_note_ends_the_comparison_for_that_seat() {
    let (t, _) = tampered(true);
    let summary = check("tsu-default", &t).expect("not compared past the x87 note");
    assert!(summary.contains("x87"), "{summary}");
}
