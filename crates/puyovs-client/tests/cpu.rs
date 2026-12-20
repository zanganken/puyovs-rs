//! The CPU: an AI outside the core that reads a Seat's `view()` and holds
//! Buttons on that Local Seat, as Legacy's `AI` and `Player::cpuMove` do.

use puyovs_client::cpu::Cpu;
use puyovs_core::game::{Event, Match, MatchSetup, RoomOptions, RuleSetKind, SeatSetup, TickInput};

fn cpu_match(seats: usize, seed: u32) -> Match {
    Match::new(MatchSetup {
        rule_set: RuleSetKind::Tsu,
        options: RoomOptions::default(),
        seed,
        seats: (0..seats).map(|_| SeatSetup::local()).collect(),
    })
}

/// Plays `ticks` Ticks with a CPU on every Seat; returns the events.
fn play(m: &mut Match, cpus: &mut [Cpu], ticks: u32) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..ticks {
        let mut input = TickInput::new();
        for (seat, cpu) in cpus.iter_mut().enumerate() {
            input = input.hold(seat, cpu.buttons(m.view().seat(seat)));
        }
        events.extend(m.tick(input).events);
    }
    events
}

#[test]
fn a_cpu_alone_spreads_its_pieces_and_chains_before_topping_out() {
    // A Seat left alone tops out in column 2 after a dozen pieces; the CPU
    // spreads them over the field, and sets off chains when it sees them.
    let mut m = cpu_match(1, 7);
    let mut cpus = [Cpu::new(1, &RoomOptions::default())];
    let mut events = Vec::new();
    while !m.view().seat(0).lost() && m.view().tick() < 30_000 {
        events.extend(play(&mut m, &mut cpus, 100));
    }
    let seat = m.view().seat(0);
    assert!(
        seat.turns() >= 25,
        "topped out after {} turns",
        seat.turns()
    );
    let longest = events
        .iter()
        .filter_map(|e| match e {
            Event::Popped { chain, .. } => Some(*chain),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(longest >= 2, "it never chained (longest {longest})");
}

#[test]
fn cpus_play_a_two_seat_tsu_match_to_a_result() {
    let mut m = cpu_match(2, 11);
    let mut cpus = [
        Cpu::new(1, &RoomOptions::default()),
        Cpu::new(2, &RoomOptions::default()),
    ];
    let won = |m: &Match| m.view().seat(0).won() || m.view().seat(1).won();
    while !won(&m) && m.view().tick() < 40_000 {
        play(&mut m, &mut cpus, 100);
    }
    assert!(won(&m), "no winner after ten minutes");
    let loser = usize::from(m.view().seat(0).won());
    assert!(m.view().seat(loser).lost());
}
