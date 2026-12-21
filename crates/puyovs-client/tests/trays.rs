//! What the garbage trays show, against headless Legacy Puyolib: the offline
//! golden traces (`crates/puyolib-oracle/traces/*-offline.jsonl`) played from
//! their buttons.

use puyolib_oracle::Trace;
use puyovs_client::play::ArenaMatch;
use puyovs_client::show::{self, TrayBounce};
use puyovs_client::ui::arena::tray_tiles;
use puyovs_core::game::Match;

/// The pictures a tray of `amount` shows, as a trace writes them.
fn pictures(amount: i32) -> String {
    tray_tiles(amount.max(0))
        .into_iter()
        .map(|(value, _)| match value {
            1 => '1',
            6 => '2',
            30 => '3',
            180 => '4',
            360 => '5',
            720 => '6',
            other => panic!("no picture for {other}"),
        })
        .collect()
}

/// Plays the offline trace `name` and compares both trays of both Seats on
/// every Tick: their pictures, the normal one's darkening, and how far their
/// bounce is, from the Ticks on which Legacy updated them.
fn trays_match_legacy(name: &str) -> Trace {
    let path = format!(
        "{}/../puyolib-oracle/traces/{name}.jsonl",
        env!("CARGO_MANIFEST_DIR")
    );
    let trace = Trace::parse(&std::fs::read_to_string(path).expect("trace")).expect("valid");
    let mut arena = ArenaMatch::new(Match::new(trace.setup()));
    let mut legacy_bounces = [[TrayBounce::default(); 2]; 2];
    for (t, r) in trace.every_tick() {
        arena.tick(r.input());
        for seat in 0..2 {
            let legacy = r.seats[seat].trays.as_ref().expect("an offline trace");
            let shown = show::trays(&arena.current().view().seat(seat));
            assert_eq!(
                (
                    pictures(shown.normal),
                    pictures(shown.fever),
                    shown.normal_aside
                ),
                (legacy.normal.clone(), legacy.fever.clone(), legacy.dark),
                "{name}, Tick {t}, seat {}: ours (left), Legacy's (right)",
                seat + 1
            );
            let bounces = arena.trays(seat);
            for (k, ours) in [bounces.normal, bounces.fever].into_iter().enumerate() {
                let legacy = &mut legacy_bounces[seat][k];
                let update = match r.tray_updates.get(seat) {
                    Some(u) if t == r.t => u[k],
                    _ => 0,
                };
                if update == 1 {
                    legacy.update();
                }
                legacy.play();
                if update == 2 {
                    legacy.update();
                }
                assert_eq!(
                    ours,
                    *legacy,
                    "{name}, Tick {t}, seat {}, {} tray: bounce ours (left), Legacy's (right)",
                    seat + 1,
                    ["normal", "fever"][k]
                );
            }
        }
    }
    trace
}

/// Whether some Seat's trays are ever as `f` says.
fn ever(trace: &Trace, f: impl Fn(&puyolib_oracle::TrayState) -> bool) -> bool {
    trace
        .ticks
        .iter()
        .flat_map(|r| &r.seats)
        .any(|s| s.trays.as_ref().is_some_and(&f))
}

#[test]
fn tsu_trays_show_what_legacys_show_on_every_tick() {
    let trace = trays_match_legacy("tsu-offline");
    assert!(ever(&trace, |t| !t.normal.is_empty()));
}

#[test]
fn fever_trays_show_what_legacys_show_on_every_tick() {
    let trace = trays_match_legacy("fever-offline");
    assert!(ever(&trace, |t| t.dark && !t.fever.is_empty()));
    assert!(ever(&trace, |t| !t.dark && !t.normal.is_empty()));
}

/// An attack that offsets garbage come due on its own Seat meanwhile updates
/// that Seat's trays too, and in fever the darkened normal one once the
/// fever tray is empty (`Player.cpp:1571-1605`).
#[test]
fn an_attack_that_offsets_first_starts_its_own_seats_trays_over() {
    trays_match_legacy("fever-offline-late-offset");
}

#[test]
fn endless_fever_vs_trays_show_what_legacys_show_on_every_tick() {
    let trace = trays_match_legacy("efvs-offline");
    assert!(ever(&trace, |t| t.dark
        && !t.normal.is_empty()
        && !t.fever.is_empty()));
}
