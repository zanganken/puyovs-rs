//! The replay-conformance harness: runs game logic over a recorded [`Replay`],
//! compares every recorded value the logic recomputes, and on failure renders
//! a Divergence report that stops at the first Divergence.
//!
//! The game logic itself sits behind the [`GameLogic`] seam: [`MatchLogic`]
//! runs [`Match`](crate::game::Match) through the [`ReplayPlayer`], and
//! reports why for replays it cannot play.
//!
//! What a Tick comparison can show: every Seat of a replay is a Remote or a
//! Replayed Seat, re-simulated from its recorded messages, so each message
//! is used at the Tick it arrived, and its observation carries that
//! recorded arrival Tick. A `.tick` field (such as `g.tick`) therefore only
//! differs when a message is missing or extra; a message the peer sent at
//! the wrong time shows up through the values it is checked against, or as
//! a missing message. The golden traces check timing against Legacy itself.

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::path::Path;

use crate::game::{BOARD_WIDTH, Diagnostic, Event, Problem, RoundTripMargin};
use crate::message::GameMessage;
use crate::replay::{ReplayPlayer, Unsupported, fed};
use crate::rvs::Replay;

/// A recorded or recomputed value stamped with its Tick, for one Seat (the
/// index into [`Replay::players`]).
///
/// Kinds and their named values: `p` (`color1`, `color2`, `color_big`,
/// `score_val`), `g` (`amount`), and the bare `n`, `l`, `fe`, `fc`, `fo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub tick: i32,
    pub seat: usize,
    pub kind: &'static str,
    pub values: Vec<(&'static str, i32)>,
}

/// The observation a recorded message makes, if it carries one.
fn observe(seat: usize, tick: i32, message: &GameMessage) -> Option<Observation> {
    let (kind, values) = match message {
        GameMessage::Place(p) => (
            "p",
            vec![
                ("color1", p.color1),
                ("color2", p.color2),
                ("color_big", p.color_big),
                ("score_val", p.score_val),
            ],
        ),
        GameMessage::Garbage { amount } => ("g", vec![("amount", *amount)]),
        GameMessage::NoGarbage => ("n", vec![]),
        GameMessage::Lose => ("l", vec![]),
        GameMessage::FeverEnd => ("fe", vec![]),
        GameMessage::FeverContinue => ("fc", vec![]),
        GameMessage::FeverOffset => ("fo", vec![]),
        _ => return None,
    };
    Some(Observation {
        tick,
        seat,
        kind,
        values,
    })
}

/// What the harness compares against: the values the replay recorded.
pub fn expected_observations(replay: &Replay) -> Vec<Observation> {
    replay
        .players
        .iter()
        .enumerate()
        .flat_map(|(seat, p)| {
            p.messages
                .iter()
                .filter_map(move |m| observe(seat, m.tick, &m.message))
        })
        .collect()
}

/// One completed run of game logic over a replay.
pub trait Simulation {
    /// Everything the logic recomputed, per Seat in the order it produced it.
    fn observations(&self) -> Vec<Observation>;
    /// ASCII board lines for every Seat at `tick`, one entry per Seat.
    fn boards_at(&self, tick: i32) -> Vec<Vec<String>>;
    /// For a recomputed `g` or `n` of `seat` at `tick` that disagrees with
    /// the recording: by how many Ticks the measured round trip to the peer
    /// would have to be off for the recording to be right, if any change
    /// of it would do (see [`Problem::Desync`]).
    fn round_trip_margin(&self, _seat: usize, _tick: i32) -> Option<RoundTripMargin> {
        None
    }
}

/// The seam between the harness and the game logic.
pub trait GameLogic {
    /// Runs the logic over `replay`, or says why it cannot.
    fn simulate(&self, replay: &Replay) -> Result<Box<dyn Simulation>, Unsupported>;
}

/// The real game logic: [`Match`] driven by the [`ReplayPlayer`].
///
/// Every Seat is re-simulated from its recorded messages: a Remote Seat, or
/// for the recording player's own Seat a Replayed Seat, which records only
/// its own `p`. A recorded message's values are what the Seat's own client
/// computed; this logic's values are what [`Match`] computed when it used
/// that message, as reported by a desync [`Diagnostic`]. A message never
/// used (left in the queue, or thrown away unread) recomputes nothing,
/// unless a Seat won: the Match was decided with that message still in the
/// queue, so Legacy never read it either and it is not checked. (The `p` or
/// `n` a peer sends as it confirms a loss with `o` arrives that way.)
pub struct MatchLogic;

/// Ticks played past the end of the recording, so that the last messages
/// can still be used.
const SLACK: u32 = 600;

impl GameLogic for MatchLogic {
    fn simulate(&self, replay: &Replay) -> Result<Box<dyn Simulation>, Unsupported> {
        let mut player = ReplayPlayer::new(replay)?;
        let start = player.clone();
        let last = replay
            .players
            .iter()
            .flat_map(|p| &p.messages)
            .map(|m| m.tick)
            .chain([replay.duration])
            .max()
            .unwrap_or(0)
            .max(0) as u32;
        let mut problems: HashMap<(usize, u32), Problem> = HashMap::new();
        while player.view().tick() < last + SLACK {
            for e in player.tick().events {
                if let Event::Diagnostic(Diagnostic {
                    seat,
                    message: Some(index),
                    problem,
                }) = e
                {
                    problems.insert((seat, index), problem);
                }
            }
        }
        let view = player.view();
        let decided = (0..view.seat_count()).any(|i| view.seat(i).won());
        let mut observations = Vec::new();
        let mut margins = HashMap::new();
        for (seat, p) in replay.players.iter().enumerate() {
            let fed: Vec<_> = p.messages.iter().filter(|m| fed(&m.message)).collect();
            // The queue keeps the last messages that went into it unused.
            let mut unused = player.view().seat(seat).queued_messages();
            let mut used = vec![true; fed.len()];
            for (j, m) in fed.iter().enumerate().rev() {
                if unused == 0 {
                    break;
                }
                if !matches!(m.message, GameMessage::Ack | GameMessage::LoseAck) {
                    used[j] = false;
                    unused -= 1;
                }
            }
            for (j, m) in fed.iter().enumerate() {
                let message = match problems.get(&(seat, j as u32)) {
                    _ if !used[j] && decided => &m.message,
                    _ if !used[j] => continue,
                    Some(Problem::Discarded) => continue,
                    Some(Problem::Desync {
                        computed,
                        round_trip_margin,
                        ..
                    }) => {
                        if let Some(margin) = round_trip_margin {
                            margins.insert((seat, m.tick), *margin);
                        }
                        computed
                    }
                    _ => &m.message,
                };
                observations.extend(observe(seat, m.tick, message));
            }
        }
        Ok(Box::new(MatchSimulation {
            start,
            observations,
            margins,
        }))
    }
}

struct MatchSimulation {
    start: ReplayPlayer,
    observations: Vec<Observation>,
    margins: HashMap<(usize, i32), RoundTripMargin>,
}

impl Simulation for MatchSimulation {
    fn observations(&self) -> Vec<Observation> {
        self.observations.clone()
    }

    fn round_trip_margin(&self, seat: usize, tick: i32) -> Option<RoundTripMargin> {
        self.margins.get(&(seat, tick)).copied()
    }

    fn boards_at(&self, tick: i32) -> Vec<Vec<String>> {
        let mut player = self.start.clone();
        player.seek(tick.max(0) as u32);
        let view = player.view();
        (0..view.seat_count())
            .map(|i| board_rows(&view.seat(i).board_string()))
            .collect()
    }
}

/// Rows a Divergence report draws of a board: the 12 visible ones and the
/// 13th.
pub const REPORT_ROWS: usize = 13;

/// A board as [`SeatView::board_string`](crate::game::SeatView::board_string)
/// writes it, as the [`REPORT_ROWS`] lines a Divergence report draws, top
/// row first.
pub fn board_rows(board: &str) -> Vec<String> {
    let cells: Vec<char> = board
        .chars()
        .chain(std::iter::repeat('.'))
        .take(BOARD_WIDTH * REPORT_ROWS)
        .collect();
    cells
        .chunks(BOARD_WIDTH)
        .rev()
        .map(|row| row.iter().collect())
        .collect()
}

/// The first point where the logic and the recording disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    pub tick: i32,
    /// Index into [`Replay::players`].
    pub seat: usize,
    /// For example `g.amount`, `p.score_val`, `l.tick`, or `kind`.
    pub field: Field,
    pub expected: String,
    pub actual: String,
}

/// What a [`Divergence`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    /// The kind of message: one side has one the other lacks or differs.
    Kind,
    /// The Tick of a message of this kind (`l.tick`).
    Tick(&'static str),
    /// A named value of a message of this kind (`g.amount`).
    Value(&'static str, &'static str),
    /// Anything else a check compares, by name (the golden traces' `board`,
    /// `phase`, ...).
    Named(&'static str),
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kind => f.write_str("kind"),
            Self::Tick(kind) => write!(f, "{kind}.tick"),
            Self::Value(kind, name) => write!(f, "{kind}.{name}"),
            Self::Named(name) => f.write_str(name),
        }
    }
}

/// How far, in Ticks, the measured round trip to a peer may be from the one
/// that decided its garbage, so that a decision this close to the boundary
/// is [`Outcome::Inconclusive`]. A spectator's round trips get more: see
/// [`tolerance`].
///
/// Whether a peer's garbage was forgiven, and how much of it it had seen come
/// due, depends on when it came due on the peer's own client. The recording
/// only bounds that through the round trip from a drop to the peer's `d`,
/// counted in whole Ticks: a message sent late in one Tick and one sent early
/// in the next are a Tick apart here whatever the real delay, and each
/// round trip differs from the last by that jitter. So a decision within one
/// Tick of the boundary can go either way, and its desync tells nothing.
pub const ROUND_TRIP_TOLERANCE: u32 = 1;

/// How far off the round trip behind a garbage decision may be before its
/// desync counts.
///
/// A round trip measured from this client's own drops spans one network
/// path and back, and stays within [`ROUND_TRIP_TOLERANCE`]. A spectator's
/// spans two peers' paths (each peer's `d` against the other Seat's drop),
/// and jumps by several Ticks from one turn to the next, so for it the
/// tolerance is the spread of its recent round trips when that is wider.
pub fn tolerance(margin: &RoundTripMargin) -> u32 {
    margin
        .spectator_spread
        .map_or(ROUND_TRIP_TOLERANCE, |spread| {
            spread.max(ROUND_TRIP_TOLERANCE)
        })
}

/// Whether a garbage decision this far from the boundary could be jitter.
pub fn inconclusive(margin: &RoundTripMargin) -> bool {
    margin.ticks <= tolerance(margin)
}

/// Why a Divergence is [`Outcome::Inconclusive`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inconclusive {
    /// `n` where the other side has `g`, or the reverse: whether garbage
    /// was forgiven.
    Forgiveness,
    /// `g` amounts that differ: how much garbage the peer had seen come due.
    DropAmount,
}

impl std::fmt::Display for Inconclusive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Forgiveness => "forgiveness",
            Self::DropAmount => "drop amount",
        })
    }
}

/// The result of running one replay.
#[derive(Debug)]
pub enum Outcome {
    /// The logic cannot play this replay.
    Unsupported(Unsupported),
    Passed,
    /// The first Divergence is a garbage decision within [`tolerance`] of
    /// the measured round trip's boundary: it could be jitter, so it is
    /// neither a pass nor a Divergence.
    Inconclusive {
        divergence: Divergence,
        reason: Inconclusive,
        /// Ticks the round trip would have to be off for the recording to be
        /// right.
        margin: u32,
        /// The [`tolerance`] it was within, in Ticks.
        tolerance: u32,
        report: String,
    },
    Diverged {
        divergence: Divergence,
        report: String,
    },
}

fn describe(o: &Observation) -> String {
    let mut s = o.kind.to_owned();
    for (name, v) in &o.values {
        let _ = write!(s, " {name}={v}");
    }
    s
}

fn compare(seat: usize, e: Option<&Observation>, a: Option<&Observation>) -> Option<Divergence> {
    let mk = |tick: i32, field: Field, expected: String, actual: String| {
        Some(Divergence {
            tick,
            seat,
            field,
            expected,
            actual,
        })
    };
    match (e, a) {
        (None, None) => None,
        (Some(e), None) => mk(e.tick, Field::Kind, describe(e), "<nothing>".into()),
        (None, Some(a)) => mk(a.tick, Field::Kind, "<nothing>".into(), describe(a)),
        (Some(e), Some(a)) => {
            let tick = e.tick.min(a.tick);
            if e.kind != a.kind {
                return mk(tick, Field::Kind, describe(e), describe(a));
            }
            if e.tick != a.tick {
                return mk(
                    tick,
                    Field::Tick(e.kind),
                    e.tick.to_string(),
                    a.tick.to_string(),
                );
            }
            for ((name, ev), (_, av)) in e.values.iter().zip(&a.values) {
                if ev != av {
                    return mk(
                        tick,
                        Field::Value(e.kind, name),
                        ev.to_string(),
                        av.to_string(),
                    );
                }
            }
            None
        }
    }
}

/// Finds the first Divergence (smallest Tick, then lowest Seat), if any.
pub fn first_divergence(expected: &[Observation], actual: &[Observation]) -> Option<Divergence> {
    let seats = expected
        .iter()
        .chain(actual)
        .map(|o| o.seat)
        .max()
        .map_or(0, |m| m + 1);
    (0..seats)
        .filter_map(|seat| {
            let e: Vec<_> = expected.iter().filter(|o| o.seat == seat).collect();
            let a: Vec<_> = actual.iter().filter(|o| o.seat == seat).collect();
            (0..e.len().max(a.len()))
                .find_map(|i| compare(seat, e.get(i).copied(), a.get(i).copied()))
        })
        .min_by_key(|d| (d.tick, d.seat))
}

/// How many recorded messages a Divergence report lists.
pub const LAST_MESSAGES: usize = 10;

/// One column of boards in a Divergence report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardColumn {
    pub header: String,
    /// Lines top row first, as [`board_rows`] gives them.
    pub rows: Vec<String>,
}

/// Everything a Divergence report shows, for the replay harness and the
/// golden traces alike.
#[derive(Debug, Clone)]
pub struct DivergenceReport<'a> {
    /// What diverged: a fixture, a replay file, a golden trace.
    pub subject: String,
    pub divergence: &'a Divergence,
    /// What the board columns are, such as "one column per Seat".
    pub boards_caption: &'a str,
    pub boards: Vec<BoardColumn>,
    /// `(tick, seat, text)` of every message sent, in any order: the report
    /// lists the last [`LAST_MESSAGES`] up to the Divergence's Tick.
    pub messages: Vec<(i32, usize, String)>,
    /// The one-line command that re-runs just this check.
    pub rerun: String,
}

impl DivergenceReport<'_> {
    pub fn render(&self) -> String {
        let d = self.divergence;
        let mut r = String::new();
        let _ = writeln!(r, "Divergence in {}", self.subject);
        let _ = writeln!(r, "  Tick:     {}", d.tick);
        let _ = writeln!(r, "  Seat:     {}", d.seat + 1);
        let _ = writeln!(r, "  Field:    {}", d.field);
        let _ = writeln!(r, "  Expected: {}", d.expected);
        let _ = writeln!(r, "  Actual:   {}", d.actual);

        let _ = writeln!(r, "\nBoards at Tick {} ({}):", d.tick, self.boards_caption);
        let widths: Vec<usize> = self
            .boards
            .iter()
            .map(|b| {
                b.rows
                    .iter()
                    .map(|l| l.chars().count())
                    .max()
                    .unwrap_or(0)
                    .max(b.header.chars().count())
            })
            .collect();
        let line = |cells: Vec<&str>| {
            let padded: Vec<String> = cells
                .iter()
                .zip(&widths)
                .map(|(c, w)| format!("{c:<w$}"))
                .collect();
            format!("  {}", padded.join(" | ").trim_end())
        };
        let _ = writeln!(
            r,
            "{}",
            line(self.boards.iter().map(|b| b.header.as_str()).collect())
        );
        let rows = self.boards.iter().map(|b| b.rows.len()).max().unwrap_or(0);
        for row in 0..rows {
            let cells = self
                .boards
                .iter()
                .map(|b| b.rows.get(row).map_or("", String::as_str))
                .collect();
            let _ = writeln!(r, "{}", line(cells));
        }

        let mut msgs: Vec<&(i32, usize, String)> = self
            .messages
            .iter()
            .filter(|(t, ..)| *t <= d.tick)
            .collect();
        msgs.sort_by_key(|(t, s, _)| (*t, *s));
        let _ = writeln!(r, "\nLast {LAST_MESSAGES} messages up to Tick {}:", d.tick);
        for (t, s, text) in msgs.iter().rev().take(LAST_MESSAGES).rev() {
            let _ = writeln!(r, "  t={t} seat {}: {text}", s + 1);
        }

        let _ = writeln!(r, "\nRe-run: {}", self.rerun);
        r
    }
}

/// Where a replay under test comes from, which decides the command that
/// re-runs it alone.
#[derive(Debug, Clone, Copy)]
pub enum ReplaySource<'a> {
    /// A committed fixture, by name (`tsu-2p-player-standard`), run by
    /// `tests/conformance.rs`.
    Fixture(&'a str),
    /// A replay file, run by `cargo xtask conformance`.
    File(&'a Path),
}

impl ReplaySource<'_> {
    /// The name a report gives the replay.
    pub fn name(&self) -> String {
        match self {
            Self::Fixture(name) => (*name).to_owned(),
            Self::File(path) => path.display().to_string(),
        }
    }

    /// The one-line command that re-runs this replay alone: the fixture's
    /// own test, or `cargo xtask conformance` on the file.
    pub fn rerun_command(&self) -> String {
        match self {
            Self::Fixture(name) => format!(
                "cargo test -p puyovs-core --test conformance -- {} --exact --nocapture",
                fixture_test_name(name)
            ),
            Self::File(path) => format!(
                "cargo xtask conformance {}",
                shell_quote(&path.display().to_string())
            ),
        }
    }
}

/// The test function that runs fixture `name` in `tests/conformance.rs`.
pub fn fixture_test_name(name: &str) -> String {
    name.replace('-', "_")
}

/// `text` as one POSIX shell word.
fn shell_quote(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./=:,+@%".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// Renders the Divergence report for a replay.
pub fn render_report(
    source: ReplaySource<'_>,
    replay: &Replay,
    sim: &dyn Simulation,
    d: &Divergence,
) -> String {
    DivergenceReport {
        subject: source.name(),
        divergence: d,
        boards_caption: "one column per Seat",
        boards: sim
            .boards_at(d.tick)
            .into_iter()
            .enumerate()
            .map(|(i, rows)| BoardColumn {
                header: format!("Seat {}", i + 1),
                rows,
            })
            .collect(),
        messages: replay
            .players
            .iter()
            .enumerate()
            .flat_map(|(seat, p)| {
                p.messages
                    .iter()
                    .map(move |m| (m.tick, seat, m.message.to_text()))
            })
            .collect(),
        rerun: source.rerun_command(),
    }
    .render()
}

/// Runs `logic` over `replay` and compares it with the recording.
pub fn run(source: ReplaySource<'_>, logic: &dyn GameLogic, replay: &Replay) -> Outcome {
    let sim = match logic.simulate(replay) {
        Ok(sim) => sim,
        Err(cause) => return Outcome::Unsupported(cause),
    };
    match first_divergence(&expected_observations(replay), &sim.observations()) {
        None => Outcome::Passed,
        Some(divergence) => {
            let mut report = render_report(source, replay, sim.as_ref(), &divergence);
            let margin = sim
                .round_trip_margin(divergence.seat, divergence.tick)
                .filter(inconclusive);
            match (inconclusive_reason(&divergence), margin) {
                (Some(reason), Some(m)) => {
                    let (margin, tolerance) = (m.ticks, tolerance(&m));
                    let _ = writeln!(
                        report,
                        "\nInconclusive ({reason}): the decision is {margin} Tick(s) from the \
                         measured round trip's boundary, within the tolerance of \
                         {tolerance}, so jitter could explain it."
                    );
                    Outcome::Inconclusive {
                        divergence,
                        reason,
                        margin,
                        tolerance,
                        report,
                    }
                }
                _ => Outcome::Diverged { divergence, report },
            }
        }
    }
}

/// Which garbage decision a Divergence is about, if it is one.
fn inconclusive_reason(d: &Divergence) -> Option<Inconclusive> {
    let drop = |s: &str| s == "n" || s.starts_with("g ");
    match d.field {
        Field::Kind if drop(&d.expected) && drop(&d.actual) => Some(Inconclusive::Forgiveness),
        Field::Value("g", "amount") => Some(Inconclusive::DropAmount),
        _ => None,
    }
}

/// Whether a fixture is currently expected to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expectation {
    /// The slice that covers it has not landed.
    ExpectedFail,
    Pass,
}

/// Judges an outcome against its mark. `Ok` carries a note to print, `Err` the
/// failure message. A fixture that unexpectedly passes is an error.
pub fn judge(name: &str, expectation: Expectation, outcome: &Outcome) -> Result<String, String> {
    match (expectation, outcome) {
        (Expectation::ExpectedFail, Outcome::Unsupported(cause)) => {
            Ok(format!("{name}: expected-fail ({cause})"))
        }
        (
            Expectation::ExpectedFail,
            Outcome::Diverged { report, .. } | Outcome::Inconclusive { report, .. },
        ) => Ok(format!("{name}: expected-fail\n{report}")),
        (Expectation::ExpectedFail, Outcome::Passed) => Err(format!(
            "{name} is marked expected-fail but UNEXPECTEDLY PASSES: switch it to Expectation::Pass"
        )),
        (Expectation::Pass, Outcome::Passed) => Ok(format!("{name}: pass")),
        // Not a pass, but not a regression either: jitter could explain it.
        (Expectation::Pass, Outcome::Inconclusive { report, .. }) => {
            Ok(format!("{name}: inconclusive\n{report}"))
        }
        (Expectation::Pass, Outcome::Unsupported(cause)) => {
            Err(format!("{name} must pass but cannot be played: {cause}"))
        }
        (Expectation::Pass, Outcome::Diverged { report, .. }) => Err(report.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Place;
    use crate::rvs::{PlayerRecord, RulesHeader, TimedMessage};

    fn place(score: i32) -> GameMessage {
        GameMessage::Place(Place {
            color1: 1,
            color2: 2,
            color_big: 0,
            positions: [(0, 0); 4],
            score_val: score,
            drop_bonus: 0,
            margin_timer: 0,
            divider: 2,
            bonus_eq: 0,
        })
    }

    fn player(msgs: Vec<(i32, GameMessage)>) -> PlayerRecord {
        PlayerRecord {
            name: String::new(),
            wins: 0,
            online_id: 1,
            player_num: 1,
            player_type: 2,
            character: 0,
            active: 1,
            colors: 4,
            edges: vec![],
            messages: msgs
                .into_iter()
                .map(|(tick, message)| TimedMessage { tick, message })
                .collect(),
        }
    }

    fn replay() -> Replay {
        let mut a: Vec<_> = (0..12).map(|i| (i * 10, GameMessage::Ack)).collect();
        a.push((125, place(13)));
        a.push((130, GameMessage::Garbage { amount: 6 }));
        Replay {
            date: String::new(),
            time: String::new(),
            duration: 200,
            active_at_start: 2,
            seed: 1,
            rules: RulesHeader {
                rule_set: 5,
                margin_time: 0,
                target_point: 70,
                required_chain: 0,
                initial_fever_count: 0,
                fever_power: 100,
                puyo_to_clear: 4,
                num_players: 2,
                quick_drop: 0,
            },
            players: vec![player(a), player(vec![(131, GameMessage::Lose)])],
        }
    }

    const X: ReplaySource<'static> = ReplaySource::Fixture("x");

    #[test]
    fn a_replay_file_re_runs_through_xtask_quoted_for_the_shell() {
        let file = ReplaySource::File(Path::new("corpus/rvs/a/TSU_(1)_P1_vs_P2's.rvs"));
        assert_eq!(
            file.rerun_command(),
            r"cargo xtask conformance 'corpus/rvs/a/TSU_(1)_P1_vs_P2'\''s.rvs'"
        );
        let plain = ReplaySource::File(Path::new("/tmp/b.rvs"));
        assert_eq!(plain.rerun_command(), "cargo xtask conformance /tmp/b.rvs");
    }

    struct Fake(Vec<Observation>);
    impl Simulation for Fake {
        fn observations(&self) -> Vec<Observation> {
            self.0.clone()
        }
        fn boards_at(&self, _: i32) -> Vec<Vec<String>> {
            vec![
                vec!["..R..".into(), "..G..".into()],
                vec!["B....".into(), "BB...".into()],
            ]
        }
    }
    struct FakeLogic(Vec<Observation>);
    impl GameLogic for FakeLogic {
        fn simulate(&self, _: &Replay) -> Result<Box<dyn Simulation>, Unsupported> {
            Ok(Box::new(Fake(self.0.clone())))
        }
    }

    #[test]
    fn expected_observations_come_from_the_recording() {
        let e = expected_observations(&replay());
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].kind, "p");
        assert_eq!(e[0].values[3], ("score_val", 13));
        assert_eq!((e[1].kind, e[1].tick, e[1].seat), ("g", 130, 0));
        assert_eq!((e[2].kind, e[2].tick, e[2].seat), ("l", 131, 1));
    }

    #[test]
    fn matching_logic_passes() {
        let r = replay();
        let outcome = run(X, &FakeLogic(expected_observations(&r)), &r);
        assert!(matches!(outcome, Outcome::Passed));
    }

    #[test]
    fn stops_at_the_first_divergence_and_reports_everything() {
        let r = replay();
        let mut actual = expected_observations(&r);
        actual[1].values[0].1 = 3; // garbage 6 -> 3 at tick 130
        actual[2].tick = 140; // a later divergence on seat 2 must not win
        let Outcome::Diverged { divergence, report } =
            run(ReplaySource::Fixture("tsu-2p-demo"), &FakeLogic(actual), &r)
        else {
            panic!("should diverge");
        };
        assert_eq!(
            divergence,
            Divergence {
                tick: 130,
                seat: 0,
                field: Field::Value("g", "amount"),
                expected: "6".into(),
                actual: "3".into()
            }
        );
        assert!(report.contains("Tick:     130"), "{report}");
        assert!(report.contains("Seat:     1"), "{report}");
        assert!(report.contains("Field:    g.amount"), "{report}");
        assert!(
            report.contains("Expected: 6") && report.contains("Actual:   3"),
            "{report}"
        );
        assert!(report.contains("Seat 1 | Seat 2"), "{report}");
        assert!(report.contains("..R..  | B...."), "{report}");
        // The last 10 messages up to the Tick, oldest first: 9 acks + p + g = 11 in range, so 10 shown.
        let listed = report.lines().filter(|l| l.starts_with("  t=")).count();
        assert_eq!(listed, 10, "{report}");
        assert!(report.contains("t=130 seat 1: g|6"), "{report}");
        assert!(!report.contains("t=131"), "{report}");
        assert!(
            report.contains(
                "Re-run: cargo test -p puyovs-core --test conformance -- tsu_2p_demo --exact --nocapture"
            ),
            "{report}"
        );
    }

    #[test]
    fn a_missing_observation_is_a_divergence() {
        let r = replay();
        let mut actual = expected_observations(&r);
        actual.remove(2);
        let d = first_divergence(&expected_observations(&r), &actual).unwrap();
        assert_eq!(
            (d.tick, d.seat, d.field, d.actual.as_str()),
            (131, 1, Field::Kind, "<nothing>")
        );
    }

    #[test]
    fn a_tick_difference_is_named_by_its_kind() {
        let r = replay();
        let mut actual = expected_observations(&r);
        actual[2].tick = 140;
        let d = first_divergence(&expected_observations(&r), &actual).unwrap();
        assert_eq!(
            (d.field, d.expected.as_str(), d.actual.as_str()),
            (Field::Tick("l"), "131", "140")
        );
        assert_eq!(d.field.to_string(), "l.tick");
    }

    /// Logic that cannot play anything.
    struct Refuses;
    impl GameLogic for Refuses {
        fn simulate(&self, _: &Replay) -> Result<Box<dyn Simulation>, Unsupported> {
            Err(Unsupported::Seat(1))
        }
    }

    #[test]
    fn a_replay_the_logic_cannot_play_keeps_its_cause() {
        let o = run(X, &Refuses, &replay());
        assert!(
            matches!(o, Outcome::Unsupported(Unsupported::Seat(1))),
            "{o:?}"
        );
        let err = judge("x", Expectation::Pass, &o).unwrap_err();
        assert!(
            err.contains("seat 2 is not a human or online seat"),
            "{err}"
        );
    }

    #[test]
    fn an_unplayable_replay_is_expected_fail_and_an_unexpected_pass_is_flagged() {
        let r = replay();
        let o = run(X, &Refuses, &r);
        assert!(judge("x", Expectation::ExpectedFail, &o).is_ok());
        assert!(judge("x", Expectation::Pass, &o).is_err());
        let passed = run(X, &FakeLogic(expected_observations(&r)), &r);
        let err = judge("x", Expectation::ExpectedFail, &passed).unwrap_err();
        assert!(err.contains("UNEXPECTEDLY PASSES"));
        assert!(judge("x", Expectation::Pass, &passed).is_ok());
    }

    /// Logic whose garbage decisions at some Ticks sit `margin` Ticks from
    /// the measured round trip's boundary.
    struct TimedLogic {
        observations: Vec<Observation>,
        margins: Vec<(usize, i32, RoundTripMargin)>,
    }
    struct Timed(Vec<Observation>, Vec<(usize, i32, RoundTripMargin)>);
    impl Simulation for Timed {
        fn observations(&self) -> Vec<Observation> {
            self.0.clone()
        }
        fn boards_at(&self, _: i32) -> Vec<Vec<String>> {
            vec![]
        }
        fn round_trip_margin(&self, seat: usize, tick: i32) -> Option<RoundTripMargin> {
            self.1
                .iter()
                .find(|&&(s, t, _)| (s, t) == (seat, tick))
                .map(|&(.., m)| m)
        }
    }
    impl GameLogic for TimedLogic {
        fn simulate(&self, _: &Replay) -> Result<Box<dyn Simulation>, Unsupported> {
            Ok(Box::new(Timed(
                self.observations.clone(),
                self.margins.clone(),
            )))
        }
    }

    /// Runs the replay with the `g|6` at Tick 130 recomputed as `actual`,
    /// a decision `margin` Ticks from the boundary of a round trip measured
    /// from this client's own drops.
    fn with_g_recomputed(actual: GameMessage, margin: u32) -> Outcome {
        with_g_recomputed_at(
            actual,
            RoundTripMargin {
                ticks: margin,
                spectator_spread: None,
            },
        )
    }

    fn with_g_recomputed_at(actual: GameMessage, margin: RoundTripMargin) -> Outcome {
        let r = replay();
        let mut observations = expected_observations(&r);
        observations[1] = observe(0, 130, &actual).unwrap();
        run(
            X,
            &TimedLogic {
                observations,
                margins: vec![(0, 130, margin)],
            },
            &r,
        )
    }

    #[test]
    fn a_forgiveness_decision_within_a_tick_of_the_boundary_is_inconclusive() {
        let o = with_g_recomputed(GameMessage::NoGarbage, ROUND_TRIP_TOLERANCE);
        let Outcome::Inconclusive {
            divergence,
            reason,
            margin,
            report,
            ..
        } = o
        else {
            panic!("{o:?}");
        };
        assert_eq!((divergence.tick, divergence.field), (130, Field::Kind));
        assert_eq!((reason, margin), (Inconclusive::Forgiveness, 1));
        assert!(report.contains("Inconclusive"), "{report}");
        assert!(
            judge(
                "x",
                Expectation::Pass,
                &with_g_recomputed(GameMessage::NoGarbage, 1)
            )
            .is_ok()
        );
    }

    #[test]
    fn a_drop_amount_within_a_tick_of_the_boundary_is_inconclusive() {
        let o = with_g_recomputed(GameMessage::Garbage { amount: 4 }, 1);
        assert!(
            matches!(
                o,
                Outcome::Inconclusive {
                    reason: Inconclusive::DropAmount,
                    margin: 1,
                    ..
                }
            ),
            "{o:?}"
        );
    }

    #[test]
    fn a_decision_further_from_the_boundary_is_a_divergence() {
        let o = with_g_recomputed(GameMessage::NoGarbage, ROUND_TRIP_TOLERANCE + 1);
        assert!(matches!(o, Outcome::Diverged { .. }), "{o:?}");
    }

    #[test]
    fn only_a_garbage_decision_can_be_inconclusive() {
        // A `p` where the `g` was: not a forgiveness decision.
        let o = with_g_recomputed(place(13), 1);
        assert!(matches!(o, Outcome::Diverged { .. }), "{o:?}");
    }

    #[test]
    fn a_spectators_tolerance_widens_to_the_spread_of_its_round_trips() {
        let spectated = |ticks, spread| {
            with_g_recomputed_at(
                GameMessage::NoGarbage,
                RoundTripMargin {
                    ticks,
                    spectator_spread: Some(spread),
                },
            )
        };
        let o = spectated(4, 4);
        assert!(
            matches!(
                o,
                Outcome::Inconclusive {
                    margin: 4,
                    tolerance: 4,
                    ..
                }
            ),
            "{o:?}"
        );
        assert!(matches!(spectated(5, 4), Outcome::Diverged { .. }));
        // A steady spectator keeps the fixed tolerance.
        assert!(matches!(spectated(1, 0), Outcome::Inconclusive { .. }));
        assert!(matches!(spectated(2, 0), Outcome::Diverged { .. }));
        // So does a round trip measured from this client's own drops.
        assert!(matches!(
            with_g_recomputed(GameMessage::NoGarbage, 2),
            Outcome::Diverged { .. }
        ));
    }
}
