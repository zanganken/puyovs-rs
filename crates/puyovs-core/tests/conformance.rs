//! Replay conformance over the 16 committed `.rvs` v3 fixtures, plus codec
//! checks against real recordings. Each fixture is marked expected-fail until
//! its slice lands (spec #33 order: spectator Tsu, player Tsu, custom room
//! options, 10-player rooms, Fever, Fever 15th). A fixture that unexpectedly
//! passes fails the test: flip its mark to `Expectation::Pass`.

use std::path::PathBuf;

use puyovs_core::conformance::{self, Expectation, GameLogic, MatchLogic, ReplaySource};
use puyovs_core::rvs::Replay;

const FIXTURES: [&str; 16] = [
    "fever-2p-1",
    "fever-2p-2",
    "fever15-2p-1",
    "fever15-2p-2",
    "tsu-10p-room-1",
    "tsu-10p-room-2",
    "tsu-2p-2022",
    "tsu-2p-5-colours",
    "tsu-2p-player-heavy-garbage-big-chain",
    "tsu-2p-player-standard",
    "tsu-2p-quick-drop",
    "tsu-2p-spectator-big-chain",
    "tsu-2p-spectator-standard",
    "tsu-2p-target1-chain2",
    "tsu-2p-target200-chain10",
    "tsu-2p-unread-at-match-end",
];

/// The game logic under test: `Match`, driven by the `ReplayPlayer`.
fn logic() -> impl GameLogic {
    MatchLogic
}

fn bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/rvs")
        .join(format!("{name}.rvs"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn load(name: &str) -> Replay {
    Replay::read(&bytes(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn expectation(name: &str) -> Expectation {
    match name {
        // Spectator-recorded 2-player Tsu (#40). The two custom-room ones
        // are spectator-recorded too, so they pass with the same slice.
        "tsu-2p-spectator-standard"
        | "tsu-2p-spectator-big-chain"
        | "tsu-2p-target1-chain2"
        | "tsu-2p-target200-chain10" => Expectation::Pass,
        // Player-recorded 2-player Tsu: the recording Seat is Replayed
        // (#41). Its `p` places the piece whether or not it was quick
        // dropped, so that custom-room one passed with the same slice.
        "tsu-2p-player-standard"
        | "tsu-2p-player-heavy-garbage-big-chain"
        | "tsu-2p-2022"
        | "tsu-2p-quick-drop" => Expectation::Pass,
        // A colour-pick handicap (`c|4`: 5 colours and 12 garbage), from
        // the custom-room-options slice (#42).
        "tsu-2p-5-colours" => Expectation::Pass,
        // 10-player rooms, with inactive slots (#42).
        "tsu-10p-room-1" | "tsu-10p-room-2" => Expectation::Pass,
        // Regressions from the local corpus (#42 follow-up).
        "tsu-2p-unread-at-match-end" => Expectation::Pass,
        // Fever and Fever 15th (#45).
        "fever-2p-1" | "fever-2p-2" | "fever15-2p-1" | "fever15-2p-2" => Expectation::Pass,
        _ => Expectation::ExpectedFail,
    }
}

#[test]
fn fixture_list_is_the_committed_set() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/rvs");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let n = e.unwrap().file_name().into_string().unwrap();
            n.strip_suffix(".rvs").map(str::to_owned)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = FIXTURES.iter().map(|s| (*s).to_owned()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
}

#[test]
fn all_fixtures_parse_and_round_trip_through_write() {
    for name in FIXTURES {
        let replay = load(name);
        assert_eq!(
            replay.rules.num_players as usize,
            replay.players.len(),
            "{name}"
        );
        assert!(
            replay.players.iter().any(|p| !p.messages.is_empty()),
            "{name}"
        );
        let written = replay.write().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Replay::read(&written).unwrap(), replay, "{name}");
    }
}

#[test]
fn fixtures_keep_every_message_text_byte_for_byte() {
    // The fixtures are anonymised with padding zeroed, so re-writing must
    // reproduce the decompressed blobs exactly: compare via a second read of a
    // re-write plus the message texts of the first.
    for name in FIXTURES {
        let a = load(name);
        let b = Replay::read(&a.write().unwrap()).unwrap();
        for (pa, pb) in a.players.iter().zip(&b.players) {
            for (ma, mb) in pa.messages.iter().zip(&pb.messages) {
                assert_eq!(ma.message.to_text(), mb.message.to_text(), "{name}");
            }
        }
    }
}

#[test]
fn v1_v2_and_corrupt_fixtures_error_without_panicking() {
    let good = bytes("tsu-2p-player-standard");
    for v in [1u8, 2] {
        let mut b = good.clone();
        b[4] = v;
        assert!(Replay::read(&b).is_err());
    }
    for cut in [0, 3, 39, 100, good.len() / 2, good.len() - 1] {
        assert!(Replay::read(&good[..cut]).is_err(), "cut {cut}");
    }
    let mut b = good.clone();
    let mid = b.len() / 2;
    b[mid..mid + 40].fill(0xAB);
    let _ = Replay::read(&b);
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() {
                let replay = load($name);
                let outcome = conformance::run(ReplaySource::Fixture($name), &logic(), &replay);
                match conformance::judge($name, expectation($name), &outcome) {
                    Ok(note) => println!("{note}"),
                    Err(failure) => panic!("{failure}"),
                }
            }
        )*

        /// Each fixture's test, by its function name (the full libtest name
        /// of a test at the root of this file), and its fixture.
        const FIXTURE_TESTS: &[(&str, &str)] = &[$((stringify!($test), $name)),*];
    };
}

/// A report's `Re-run:` command runs exactly the failing fixture's test:
/// with `--exact`, libtest's filter must equal the test's own name, which
/// is its function's name here.
#[test]
fn a_fixtures_rerun_command_selects_its_own_test() {
    assert_eq!(FIXTURE_TESTS.len(), FIXTURES.len());
    for (test, name) in FIXTURE_TESTS {
        let command = ReplaySource::Fixture(name).rerun_command();
        let filter = command
            .strip_prefix("cargo test -p puyovs-core --test conformance -- ")
            .and_then(|rest| rest.strip_suffix(" --exact --nocapture"))
            .unwrap_or_else(|| panic!("{command}"));
        assert_eq!(filter, *test, "{command}");
    }
}

fixture_tests! {
    fever_2p_1 => "fever-2p-1",
    fever_2p_2 => "fever-2p-2",
    fever15_2p_1 => "fever15-2p-1",
    fever15_2p_2 => "fever15-2p-2",
    tsu_10p_room_1 => "tsu-10p-room-1",
    tsu_10p_room_2 => "tsu-10p-room-2",
    tsu_2p_2022 => "tsu-2p-2022",
    tsu_2p_5_colours => "tsu-2p-5-colours",
    tsu_2p_player_heavy_garbage_big_chain => "tsu-2p-player-heavy-garbage-big-chain",
    tsu_2p_player_standard => "tsu-2p-player-standard",
    tsu_2p_quick_drop => "tsu-2p-quick-drop",
    tsu_2p_spectator_big_chain => "tsu-2p-spectator-big-chain",
    tsu_2p_spectator_standard => "tsu-2p-spectator-standard",
    tsu_2p_target1_chain2 => "tsu-2p-target1-chain2",
    tsu_2p_target200_chain10 => "tsu-2p-target200-chain10",
    tsu_2p_unread_at_match_end => "tsu-2p-unread-at-match-end",
}
