//! Golden traces from headless Legacy Puyolib, and the check that replays
//! them through `puyovs-core`.
//!
//! A trace (`traces/*.jsonl`) is written by the C++ oracle in `oracle/`: a
//! CPU-against-CPU match played by Puyolib built unmodified from the pinned
//! Legacy Source commit, with a fixed seed. Its first line is the setup; each
//! later line is one Tick (Legacy's `matchTimer`) on which something changed,
//! with the `p`, `g`, `n`, `l`, `fe`, `fc` and `fo` messages each Legacy Seat
//! sent during it and both Seats' state after it (`null` for a Seat whose
//! state has not changed).
//!
//! [`check`] feeds each Legacy Seat's messages to a Rust Remote Seat at the
//! Tick they were sent, and compares what [`SeatView`] shows: the Phase, the
//! board, the next queue, the score, the garbage queue and whether the Seat
//! won or lost, and in a Fever trace the fever mode, gauge and chain length
//! and the fever garbage tray. A Seat is compared on every Tick from its `p`
//! to its `g` or `n`, while the Remote Seat re-simulates the turn in step
//! with Legacy, and on every Tick it sends something. Between turns the
//! Legacy Seat steers its piece while the Remote Seat waits for the `p`, so
//! they are not compared there; nor, in fever, from its `fe` or `fc` to its
//! next `p`, since a Remote Seat runs that part a Tick behind (Legacy Rule
//! `fever-end-messages`). Nor is the other Seat compared while a Legacy
//! Seat's loss waits for its peers' confirmation, nor in the Tick it becomes
//! final: a Remote Seat's loss needs none, so the winner here can win a Tick
//! sooner (Legacy Rule `win-check`). A Fever trace also carries each Seat's `m`, whose
//! rotation lays out a quadruplet's colours. Who won and who lost is compared at the end. A Remote Seat's own idea of what the
//! peer should have sent (a desync [`Diagnostic`]) is a divergence too: that
//! is how rules that only the sender applies, such as forgiven garbage, are
//! checked.
//!
//! The same oracle, with `--spectate`, writes the `spectate|` snapshot
//! fixtures in `tests/fixtures/spectate/` (`oracle/spectate.sh`), which
//! `puyovs-core`'s snapshot tests compare with byte for byte.
//!
//! # Which oracle wins
//!
//! The oracle is the Legacy Source (v32), but players run Build 31 (ADR
//! 0008). Where a recorded Build 31 replay and this oracle disagree, the
//! replay wins, and the case is investigated as a possible unknown Build 31
//! difference.
//!
//! An offline trace (`*-offline`) is a match of the Rule Sets Legacy plays
//! without a server. No message is sent, so the trace carries the buttons
//! held on each Seat instead: [`check`] plays them on Rust Local Seats and
//! compares both Seats' state on every Tick of the match, which pins the
//! Tick garbage lands, comes due and falls.
//!
//! Two Legacy Rules are known to differ on purpose, because Build 31 is an
//! x87 build that keeps float intermediates in extended precision:
//!
//! - the attack of a link, `int(float(units) * power * 3.f / float(div + 1))`,
//!   which the Rust port evaluates in `f64`;
//! - the Mersenne Twister draw `int(n * genrand_real1())`, which gives one
//!   less on x87 when `y * n` is an exact multiple of 2³² − 1.
//!
//! The oracle notes every Tick where either could tell v32 and x87 apart
//! (`"x87"` in the record). From that Tick on, the Seat is no longer compared,
//! and [`check`] says so in its summary. The committed traces are chosen to
//! have no such note, so they are compared to the end.
//!
//! [`SeatView`]: puyovs_core::game::SeatView
//! [`Diagnostic`]: puyovs_core::game::Diagnostic

use std::collections::BTreeMap;
use std::fmt::Write as _;

use puyovs_core::conformance::{BoardColumn, Divergence, DivergenceReport, Field, board_rows};
use puyovs_core::game::{
    Buttons, ColorCount, Diagnostic, Driver, Event, Match, MatchSetup, MatchView, Problem,
    RoomOptions, RuleSetKind, SeatSetup, TickInput,
};
use serde::Deserialize;

/// A parsed golden trace.
#[derive(Debug, Clone)]
pub struct Trace {
    pub header: Header,
    /// The Ticks on which something changed, in order.
    pub ticks: Vec<Record>,
}

/// The first line of a trace: everything that decides the match.
#[derive(Debug, Clone, Deserialize)]
pub struct Header {
    pub legacy_commit: String,
    pub rule_set: String,
    pub seed: u32,
    /// Seeds Legacy's CPU AI; the Rust side never sees it.
    pub cpu_seed: u32,
    pub options: Options,
    pub seats: Vec<SeatSetupRecord>,
}

/// The room options, as the oracle set them.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Options {
    pub target_point: i32,
    pub margin_time: i32,
    pub required_chain: i32,
    pub puyo_to_clear: i32,
    /// Fever traces only: the fever power in percent.
    #[serde(default = "hundred")]
    pub fever_power: i32,
    /// Fever traces only: the fever gauge at the start.
    #[serde(default)]
    pub initial_fever_count: i32,
}

fn hundred() -> i32 {
    100
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct SeatSetupRecord {
    pub character: u8,
    pub colors: u8,
    pub peer_id: u32,
}

/// One Tick of the Legacy match.
#[derive(Debug, Clone)]
pub struct Record {
    /// Legacy's `matchTimer` during the Tick.
    pub t: u32,
    /// `(seat, text)` for each `p`, `g`, `n`, `l`, `fe`, `fc` or `fo` sent, in
    /// order.
    pub out: Vec<(usize, String)>,
    /// Seats that sent `n` with garbage due: forgiven garbage.
    pub forgiven: Vec<usize>,
    /// `(seat, what)` where v32 and x87 floats could disagree.
    pub x87: Vec<(usize, String)>,
    /// Offline traces only: the buttons held on each Seat during the Tick
    /// and until the next record, one bit mask per Seat.
    pub held: Vec<u8>,
    /// Offline traces only: when in the Tick each Seat's `[normal, fever]`
    /// garbage trays were updated, which starts their bounce over: 0 not
    /// updated, 1 before the tray's own step of this Tick, 2 after it.
    pub tray_updates: Vec<[u8; 2]>,
    /// Each Seat's state after the Tick.
    pub seats: Vec<SeatState>,
}

/// A record as written: a Seat whose state has not changed since the last
/// record is `null`.
#[derive(Deserialize)]
struct RawRecord {
    t: u32,
    #[serde(default)]
    out: Vec<(usize, String)>,
    #[serde(default)]
    forgiven: Vec<usize>,
    #[serde(default)]
    x87: Vec<(usize, String)>,
    #[serde(default)]
    held: Option<Vec<u8>>,
    #[serde(default)]
    tray_updates: Vec<[u8; 2]>,
    seats: Vec<Option<SeatState>>,
}

impl Record {
    /// The buttons held, as a Tick's input for Local Seats.
    pub fn input(&self) -> TickInput {
        const BITS: [Buttons; 6] = [
            Buttons::UP,
            Buttons::DOWN,
            Buttons::LEFT,
            Buttons::RIGHT,
            Buttons::A,
            Buttons::B,
        ];
        let mut input = TickInput::new();
        for (seat, mask) in self.held.iter().enumerate() {
            let held = BITS
                .into_iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .fold(Buttons::NONE, |held, (_, b)| held | b);
            input = input.hold(seat, held);
        }
        input
    }
}

/// One Seat's state, as Puyolib holds it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SeatState {
    /// Legacy's `Phase` number.
    pub phase: i32,
    /// Rows bottom first, 6 cells each: `.` empty, `RGBYP`, `o` nuisance,
    /// trailing empty cells trimmed.
    pub board: String,
    /// `m_nextList`, the next piece first.
    pub next: String,
    pub score: i32,
    /// The normal garbage tray (`m_normalGarbage`): `cq` is garbage still
    /// arriving from a chain in progress, `gq` garbage due on the next
    /// turn.
    pub cq: i32,
    pub gq: i32,
    /// `LoseWinState`: 0 playing, 1 won, 2 lost, 3 lost and waiting for
    /// every peer's confirmation.
    pub lose_win: i32,
    /// Fever traces only: in fever mode (0 or 1).
    #[serde(default)]
    pub fever: Option<i32>,
    /// Fever traces only: the fever gauge, as offsets have filled it.
    #[serde(default)]
    pub fever_count: Option<i32>,
    /// Fever traces only: the length of the next fever chain.
    #[serde(default)]
    pub fever_chain: Option<i32>,
    /// Fever traces only: the fever garbage tray (`m_feverGarbage`), its
    /// `cq` (arriving).
    #[serde(default)]
    pub fever_cq: Option<i32>,
    /// Fever traces only: the fever garbage tray's `gq` (due).
    #[serde(default)]
    pub fever_gq: Option<i32>,
    /// Offline traces only: what the garbage trays show.
    #[serde(default)]
    pub trays: Option<TrayState>,
}

/// What a Seat's garbage trays show (`NuisanceTray`): the presentation
/// layer's, so [`check`] does not compare it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TrayState {
    /// The pictures on the normal tray, left to right: `1` to `6` for 1, 6,
    /// 30, 180, 360 and 720 garbage.
    pub normal: String,
    /// The same on the fever tray.
    pub fever: String,
    /// The normal tray is darkened (and moved aside).
    pub dark: bool,
}

impl Trace {
    /// Reads a trace from its JSONL text.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let header: Header = serde_json::from_str(lines.next().ok_or("empty trace")?)
            .map_err(|e| format!("header: {e}"))?;
        let mut ticks: Vec<Record> = Vec::new();
        for (i, line) in lines.enumerate() {
            let raw: RawRecord =
                serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 2))?;
            let seats = raw
                .seats
                .into_iter()
                .enumerate()
                .map(|(s, state)| {
                    state
                        .or_else(|| ticks.last().map(|r| r.seats[s].clone()))
                        .ok_or(format!("line {}: seat {} has no state yet", i + 2, s + 1))
                })
                .collect::<Result<_, _>>()?;
            let held = raw
                .held
                .or_else(|| ticks.last().map(|r| r.held.clone()))
                .unwrap_or_default();
            ticks.push(Record {
                t: raw.t,
                out: raw.out,
                forgiven: raw.forgiven,
                x87: raw.x87,
                held,
                tray_updates: raw.tray_updates,
                seats,
            });
        }
        rule_set(&header.rule_set)?;
        Ok(Self { header, ticks })
    }

    fn fever(&self) -> bool {
        !self.header.rule_set.starts_with("tsu")
    }

    /// Played without a server, from the buttons held.
    pub fn offline(&self) -> bool {
        self.header.rule_set.ends_with("-offline")
    }

    /// Every Tick from the first record to the last, each with the latest
    /// record by then.
    pub fn every_tick(&self) -> impl Iterator<Item = (u32, &Record)> {
        let next = self.ticks.iter().skip(1).map(|r| r.t);
        let last = self.ticks.last().map(|r| r.t + 1);
        self.ticks
            .iter()
            .zip(next.chain(last))
            .flat_map(|(r, end)| (r.t..end).map(move |t| (t, r)))
    }

    /// The Match the trace is of.
    pub fn setup(&self) -> MatchSetup {
        let o = self.header.options;
        MatchSetup {
            rule_set: rule_set(&self.header.rule_set).expect("checked by parse"),
            options: RoomOptions {
                target_point: o.target_point,
                margin_time: o.margin_time,
                required_chain: o.required_chain,
                puyo_to_clear: o.puyo_to_clear,
                fever_power: o.fever_power,
                initial_fever_count: o.initial_fever_count,
                // The oracle fixes the Room's colours (`RuleSetInfo::colors`),
                // the same for every Seat.
                color_count: ColorCount::Fixed(self.header.seats[0].colors),
                ..RoomOptions::default()
            },
            seed: self.header.seed,
            seats: self
                .header
                .seats
                .iter()
                .map(|s| SeatSetup {
                    character: s.character,
                    colors: s.colors,
                    driver: if self.offline() {
                        Driver::Local
                    } else {
                        Driver::Remote
                    },
                    ..SeatSetup::remote(s.peer_id)
                })
                .collect(),
        }
    }
}

/// The Rule Set a trace names.
fn rule_set(name: &str) -> Result<RuleSetKind, String> {
    match name {
        "tsu" => Ok(RuleSetKind::Tsu),
        "fever" => Ok(RuleSetKind::Fever),
        "fever15" => Ok(RuleSetKind::Fever15),
        "efvs" => Ok(RuleSetKind::EndlessFeverVs),
        "tsu-offline" => Ok(RuleSetKind::OfflineTsu),
        "fever-offline" => Ok(RuleSetKind::OfflineFever),
        "efvs-offline" => Ok(RuleSetKind::NonStopFever),
        other => Err(format!("rule set {other} is not supported")),
    }
}

/// Ticks played after the last record, so that the last messages are used.
/// Nothing is compared during them but who won and who lost.
const SLACK: u32 = 300;

/// Replays `trace` through Rust Remote Seats, or Local Seats for an offline
/// trace. `Ok` carries a one-line summary; `Err` the Divergence report for
/// the first divergence.
pub fn check(name: &str, trace: &Trace) -> Result<String, String> {
    if trace.offline() {
        return check_offline(name, trace);
    }
    let seats = trace.header.seats.len();
    let by_tick: BTreeMap<u32, &Record> = trace.ticks.iter().map(|r| (r.t, r)).collect();
    let last = trace.ticks.last().map_or(0, |r| r.t);
    let mut m = Match::new(trace.setup());
    let mut legacy: Option<&Record> = None;
    // The Tick from which each Seat is no longer compared.
    let mut x87: Vec<Option<u32>> = vec![None; seats];
    // Seats re-simulating a turn: from their `p` to their `g` or `n`.
    let mut in_turn = vec![false; seats];
    // Seats past their `fe` or `fc` and not yet at their next `p`. Legacy's
    // own Remote Seat runs `CHECKENDFEVER` a Tick after the `fe` or `fc`
    // (its handler comes before `CHECKENDFEVERONLINE`'s), and so takes its
    // `g` or `n` a Tick late: the two are not compared until the next turn.
    // The `g` or `n` is still checked by the desync diagnostic.
    let mut fever_checked = vec![false; seats];
    let mut compared = 0u32;

    for t in 0..=last + SLACK {
        let mut input = TickInput::new();
        // Seats to compare after this Tick, and whose turn ends with it.
        let mut compare_now = in_turn.clone();
        let mut ends = vec![false; seats];
        // Legacy's state before this Tick.
        let before = legacy;
        if let Some(r) = by_tick.get(&t) {
            for (seat, text) in &r.out {
                input = input.receive_text(*seat, text);
                // An `m` comes while the Seat steers its piece, which the
                // Remote Seat does not re-simulate.
                if text.starts_with("m|") {
                    continue;
                }
                compare_now[*seat] = true;
                match text.as_bytes().first() {
                    Some(b'p') => {
                        in_turn[*seat] = true;
                        fever_checked[*seat] = false;
                    }
                    Some(b'g' | b'n') => ends[*seat] = true,
                    _ if text == "fe" || text == "fc" => fever_checked[*seat] = true,
                    _ => {}
                }
                compare_now[*seat] |= in_turn[*seat];
            }
            for (seat, _) in &r.x87 {
                x87[*seat].get_or_insert(t);
            }
            legacy = Some(r);
        }
        for (seat, compare) in compare_now.iter_mut().enumerate() {
            *compare &= !fever_checked[seat];
            *compare &= !awaiting_confirmation(before, seat)
                && !awaiting_confirmation(legacy.filter(|_| t <= last), seat);
        }
        let out = m.tick(input);
        // Past the last record Legacy's state is unknown: the Seats only
        // play on to use the last messages.
        let Some(expected) = legacy.filter(|_| t <= last) else {
            continue;
        };
        let view = m.view();
        let mut found = None;
        for e in &out.events {
            if let Event::Diagnostic(Diagnostic {
                seat,
                problem:
                    Problem::Desync {
                        received, computed, ..
                    },
                ..
            }) = e
                && x87[*seat].is_none()
            {
                found = Some(Divergence {
                    tick: t as i32,
                    seat: *seat,
                    field: Field::Named("message"),
                    expected: received.to_text(),
                    actual: computed.to_text(),
                });
                break;
            }
        }
        if found.is_none() {
            found = (0..seats)
                .filter(|s| x87[*s].is_none() && compare_now[*s])
                .find_map(|s| compare(t, s, &expected.seats[s], &state(view, s, trace.fever())));
        }
        if let Some(d) = found {
            return Err(report(name, trace, view, &d));
        }
        compared += compare_now.iter().filter(|c| **c).count() as u32;
        for (s, end) in ends.iter().enumerate() {
            if *end {
                in_turn[s] = false;
            }
        }
    }

    // How the match ended.
    if let Some(end) = trace.ticks.last() {
        let view = m.view();
        for s in (0..seats).filter(|s| x87[*s].is_none()) {
            let legacy = if end.seats[s].lose_win == 3 {
                2
            } else {
                end.seats[s].lose_win
            };
            let rust = state(view, s, trace.fever()).lose_win;
            if legacy != rust {
                let d = Divergence {
                    tick: view.tick() as i32,
                    seat: s,
                    field: Field::Named("lose_win (end)"),
                    expected: legacy.to_string(),
                    actual: rust.to_string(),
                };
                return Err(report(name, trace, view, &d));
            }
        }
    }

    let mut summary = format!(
        "{compared} Seat-Ticks compared, {} messages, {} forgiven",
        trace.ticks.iter().map(|r| r.out.len()).sum::<usize>(),
        trace.ticks.iter().map(|r| r.forgiven.len()).sum::<usize>(),
    );
    for (seat, t) in x87.iter().enumerate() {
        if let Some(t) = t {
            let _ = write!(
                summary,
                "; seat {} not compared from Tick {t} (x87 difference expected)",
                seat + 1
            );
        }
    }
    Ok(summary)
}

/// Plays an offline trace's buttons on Rust Local Seats, comparing every
/// Seat on every Tick.
fn check_offline(name: &str, trace: &Trace) -> Result<String, String> {
    let mut m = Match::new(trace.setup());
    for (t, legacy) in trace.every_tick() {
        if let Some((seat, what)) = legacy.x87.first() {
            return Err(format!(
                "golden trace {name}: x87 note at Tick {t}, seat {} ({what}): \
                 pick a seed without one",
                seat + 1
            ));
        }
        m.tick(legacy.input());
        let view = m.view();
        let found = legacy
            .seats
            .iter()
            .enumerate()
            .find_map(|(s, expected)| compare(t, s, expected, &state(view, s, trace.fever())));
        if let Some(d) = found {
            return Err(report(name, trace, view, &d));
        }
    }
    Ok(format!(
        "{} Ticks compared on every Seat",
        trace.every_tick().count()
    ))
}

/// Whether, in Legacy's `record`, a Seat other than `seat` has lost and
/// waits for its peers to confirm it (`LOSEWAIT`).
///
/// The oracle's Seats are both Local, so a loss is final only a Tick after
/// its `l`, once the other Seat's `o` is in; a Remote Seat takes `l` as
/// final at once (Legacy Rule `win-check`). Until then, and in the Tick it
/// becomes final, the other Seat may win a Tick sooner here than in Legacy,
/// and skip the rest of its turn: it is not compared. Who won is still
/// compared at the end.
fn awaiting_confirmation(record: Option<&Record>, seat: usize) -> bool {
    record.is_some_and(|r| {
        r.seats
            .iter()
            .enumerate()
            .any(|(other, s)| other != seat && s.lose_win == 3)
    })
}

/// What Rust shows for a Seat, in the trace's terms; the fever fields only
/// for a Fever trace.
fn state(view: MatchView<'_>, seat: usize, fever: bool) -> SeatState {
    let s = view.seat(seat);
    let garbage = s.garbage();
    let f = s.fever();
    let fever_garbage = s.fever_garbage();
    let some = |v: i32| fever.then_some(v);
    SeatState {
        phase: s.phase().legacy_number(),
        board: s.board_string(),
        next: s.next_string(),
        score: s.score(),
        cq: garbage.incoming,
        gq: garbage.ready,
        lose_win: if s.won() {
            1
        } else if s.lost() {
            2
        } else {
            0
        },
        fever: some(i32::from(f.active)),
        fever_count: some(f.count),
        fever_chain: some(f.chain_length),
        fever_cq: some(fever_garbage.incoming),
        fever_gq: some(fever_garbage.ready),
        trays: None,
    }
}

fn compare(t: u32, seat: usize, legacy: &SeatState, rust: &SeatState) -> Option<Divergence> {
    // Lost and still waiting for confirmations is lost, as far as a peer
    // can see.
    let lose_win = |v: i32| if v == 3 { 2 } else { v };
    let opt = |v: Option<i32>| v.map_or_else(|| "-".to_owned(), |v| v.to_string());
    let fields: [(&'static str, String, String); 12] = [
        ("phase", legacy.phase.to_string(), rust.phase.to_string()),
        ("board", legacy.board.clone(), rust.board.clone()),
        ("next", legacy.next.clone(), rust.next.clone()),
        ("score", legacy.score.to_string(), rust.score.to_string()),
        (
            "garbage.incoming",
            legacy.cq.to_string(),
            rust.cq.to_string(),
        ),
        ("garbage.ready", legacy.gq.to_string(), rust.gq.to_string()),
        (
            "lose_win",
            lose_win(legacy.lose_win).to_string(),
            lose_win(rust.lose_win).to_string(),
        ),
        ("fever", opt(legacy.fever), opt(rust.fever)),
        (
            "fever.count",
            opt(legacy.fever_count),
            opt(rust.fever_count),
        ),
        (
            "fever.chain",
            opt(legacy.fever_chain),
            opt(rust.fever_chain),
        ),
        (
            "fever_garbage.incoming",
            opt(legacy.fever_cq),
            opt(rust.fever_cq),
        ),
        (
            "fever_garbage.ready",
            opt(legacy.fever_gq),
            opt(rust.fever_gq),
        ),
    ];
    fields
        .into_iter()
        .find(|(_, e, a)| e != a)
        .map(|(field, expected, actual)| Divergence {
            tick: t as i32,
            seat,
            field: Field::Named(field),
            expected,
            actual,
        })
}

/// The Divergence report, laid out as the replay harness's, with each
/// Seat's board from Legacy beside Rust's.
fn report(name: &str, trace: &Trace, view: MatchView<'_>, d: &Divergence) -> String {
    let legacy = trace
        .ticks
        .iter()
        .take_while(|rec| rec.t as i32 <= d.tick)
        .last()
        .expect("a record up to the Tick");
    let boards = legacy
        .seats
        .iter()
        .enumerate()
        .flat_map(|(seat, legacy)| {
            [
                BoardColumn {
                    header: format!("Seat {} Legacy", seat + 1),
                    rows: board_rows(&legacy.board),
                },
                BoardColumn {
                    header: format!("Seat {} Rust", seat + 1),
                    rows: board_rows(&view.seat(seat).board_string()),
                },
            ]
        })
        .collect();
    DivergenceReport {
        subject: format!("golden trace {name}"),
        divergence: d,
        boards_caption: "Legacy, then Rust",
        boards,
        messages: trace
            .ticks
            .iter()
            .flat_map(|rec| rec.out.iter().map(|(s, m)| (rec.t as i32, *s, m.clone())))
            .collect(),
        rerun: format!(
            "cargo test -p puyolib-oracle --test golden_traces -- {} --exact --nocapture",
            name.replace('-', "_")
        ),
    }
    .render()
}
