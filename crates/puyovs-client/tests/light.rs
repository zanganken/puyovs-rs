//! The attack and defence light (Legacy `LightEffect`,
//! `OtherObjects.cpp:243-305`), Tick by Tick: made in `Player::startGarbage`
//! (`Player.cpp:1458-1468` attack, `1500-1511` defence), stepped by
//! `Player::playLightEffect` (`Player.cpp:1278-1290`).

use bevy::math::vec2;
use puyovs_client::cpu::Cpu;
use puyovs_client::play::ArenaMatch;
use puyovs_client::show::{Light, LightPath, light_path};
use puyovs_core::game::{
    Event, Match, MatchSetup, Phase, RoomOptions, RuleSetKind, SeatSetup, TickInput,
};

struct Game {
    arena: ArenaMatch,
    cpus: Vec<Cpu>,
}

impl Game {
    fn new(rule_set: RuleSetKind, seed: u32) -> Self {
        let options = RoomOptions::default();
        Self {
            arena: ArenaMatch::new(Match::new(MatchSetup {
                rule_set,
                options,
                seed,
                seats: vec![SeatSetup::local(), SeatSetup::local()],
            })),
            cpus: vec![Cpu::new(1, &options), Cpu::new(2, &options)],
        }
    }

    fn tick(&mut self) -> Vec<Event> {
        let mut input = TickInput::new();
        for (seat, cpu) in self.cpus.iter_mut().enumerate() {
            input = input.hold(seat, cpu.buttons(self.arena.current().view().seat(seat)));
        }
        self.arena.tick(input).events
    }

    /// Plays until `found` picks something from a Tick's events and the
    /// arena after it, at most `limit` Ticks.
    fn until<T>(
        &mut self,
        limit: u32,
        mut found: impl FnMut(&[Event], &ArenaMatch) -> Option<T>,
    ) -> Option<T> {
        for _ in 0..limit {
            let events = self.tick();
            if let Some(t) = found(&events, &self.arena) {
                return Some(t);
            }
        }
        None
    }

    fn lights(&self) -> &[Light] {
        self.arena.lights()
    }

    /// Normal-tray garbage on its way to `seat`, landed or not.
    fn incoming(&self, seat: usize) -> i32 {
        let g = self.arena.current().view().seat(seat).garbage();
        g.incoming + g.ready
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Plays a CPU Tsu match to its first attack; returns the attacker, its
/// amount, and the cells that link popped.
fn first_attack(g: &mut Game) -> (usize, i32, Vec<(i32, i32)>) {
    let mut popped = [Vec::new(), Vec::new()];
    g.until(20_000, |events, _| {
        for e in events {
            match e {
                Event::Popped { seat, groups, .. } => {
                    popped[*seat] = groups.iter().flat_map(|g| g.cells.clone()).collect();
                }
                Event::AttackSent { seat, amount, .. } => {
                    return Some((*seat, *amount, popped[*seat].clone()));
                }
                _ => {}
            }
        }
        None
    })
    .expect("an attack")
}

#[test]
fn an_attack_light_flies_from_the_highest_popped_puyo_to_the_opponents_tray_in_21_ticks() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let (from, amount, popped) = first_attack(&mut g);
    let to = 1 - from;
    // Made on the Tick `startGarbage` runs, at timer 0.
    assert_eq!(g.lights().len(), 1);
    let light = g.lights()[0];
    assert_eq!((light.from, light.to, light.timer), (from, to, 0.0));
    // It starts at the highest puyo the link popped (`Field::searchChain`,
    // `Field.cpp:1193-1196`), or (0, 0) if all were on the bottom row.
    let top = popped.iter().map(|c| c.1).max().unwrap();
    if top > 0 {
        assert!(popped.contains(&light.cell), "{light:?} {popped:?}");
        assert_eq!(light.cell.1, top);
    } else {
        assert_eq!(light.cell, (0, 0));
    }
    let before = g.incoming(to);
    // 4.8 a Tick (`m_garbageSpeed`): still flying after 20 Ticks (96)...
    for _ in 0..19 {
        g.tick();
    }
    assert_eq!(g.incoming(to), before);
    g.tick();
    let light = g.lights()[0];
    assert!(close(light.timer, 96.0), "{}", light.timer);
    let path = LightPath {
        start: vec2(0.0, 0.0),
        middle: vec2(0.0, -96.0),
        end: vec2(100.0, 0.0),
    };
    assert!(light.head(&path).is_some());
    assert!(light.hit().is_none());
    // The attacker's `endGarbage` fills the tray on this Tick, a Tick before
    // the light lands: its `m_garbageTimer` takes its first 4.8 step on the
    // Tick `startGarbage` runs (`Player.cpp:1545-1550`), the light's only on
    // the next (`playLightEffect` runs before the Phase handlers,
    // `Player.cpp:636`).
    assert_eq!(g.incoming(to), before + amount);
    // On the 21st (100.8) it lands: the head is gone and the hit star shows.
    g.tick();
    let light = g.lights()[0];
    assert!(close(light.timer, 100.8), "{}", light.timer);
    assert!(light.head(&path).is_none());
    let hit = light.hit().expect("hit star");
    assert!(close(hit.scale, 1.004) && close(hit.alpha, 1.0) && close(hit.angle, 0.4));
}

/// The hit star (`LightEffect::draw`): shown for timer 100-220, fading from
/// 150 to 200 and keeping the last transparency set after that; the light
/// goes once its timer passes 300.
#[test]
fn the_hit_star_shows_for_25_ticks_and_the_light_goes_at_300() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    first_attack(&mut g);
    let at = |g: &mut Game, ticks: u32| {
        for _ in 0..ticks {
            g.tick();
        }
        g.lights().first().copied()
    };
    // Timer 153.6, 32 Ticks in: the fade has begun.
    let light = at(&mut g, 32).unwrap();
    assert!(close(light.hit().unwrap().alpha, (200.0 - 153.6) / 50.0));
    // 196.8 is the last timer under 200: alpha 0.064, kept through 216.
    let light = at(&mut g, 9).unwrap();
    assert!(close(light.hit().unwrap().alpha, 0.064));
    let light = at(&mut g, 4).unwrap();
    assert!(close(light.timer, 216.0));
    let hit = light.hit().expect("still shown at 216");
    assert!(close(hit.alpha, 0.064) && close(hit.scale, 1.58) && close(hit.angle, 58.0));
    // 220.8: hidden.
    let light = at(&mut g, 1).unwrap();
    assert!(light.hit().is_none());
    // 297.6 after 62 Ticks is kept; 302.4 after 63 is gone.
    let light = at(&mut g, 16).unwrap();
    assert!(close(light.timer, 297.6));
    g.tick();
    assert!(
        g.lights().iter().all(|l| l.timer <= 300.0),
        "{:?}",
        g.lights()
    );
}

#[test]
fn a_link_that_offsets_sends_its_light_to_its_own_tray() {
    // A link that starts its GARBAGE Phase with garbage on its trays
    // defends (`Player.cpp:1476-1511`).
    let mut found = None;
    for seed in 1..40 {
        let mut g = Game::new(RuleSetKind::Tsu, seed);
        let mut garbage = [0, 0];
        found = g.until(20_000, |events, a| {
            let hit = (0..2).find(|&s| {
                let v = a.current().view().seat(s);
                v.phase() == Phase::Garbage
                    && !events
                        .iter()
                        .any(|e| matches!(e, Event::AttackSent { seat, .. } if *seat == s))
                    && garbage[s] > 0
                    && a.lights().iter().any(|l| l.from == s && l.timer == 0.0)
            });
            for (s, slot) in garbage.iter_mut().enumerate() {
                let v = a.current().view().seat(s);
                let (n, f) = (v.garbage(), v.fever_garbage());
                *slot = n.incoming + n.ready + f.incoming + f.ready;
            }
            hit.map(|s| (s, a.lights().to_vec()))
        });
        if found.is_some() {
            break;
        }
    }
    let (seat, lights) = found.expect("an offset");
    let new: Vec<_> = lights.iter().filter(|l| l.timer == 0.0).collect();
    assert_eq!(new.len(), 1, "{lights:?}");
    assert_eq!((new[0].from, new[0].to), (seat, seat));
}

/// In fever the attacker's `m_garbageSpeed` is 8 (`Player::startFever`,
/// `Player.cpp:2552`): the light lands after 13 Ticks (timer 104), and
/// then steps 4.8 as always.
#[test]
fn a_fever_attack_light_lands_in_13_ticks() {
    let mut g = Game::new(RuleSetKind::EndlessFeverVs, 5);
    first_attack(&mut g);
    for _ in 0..12 {
        g.tick();
    }
    assert!(close(g.lights()[0].timer, 96.0), "{}", g.lights()[0].timer);
    g.tick();
    assert!(close(g.lights()[0].timer, 104.0));
    g.tick();
    assert!(close(g.lights()[0].timer, 108.8));
}

/// The path (`Player::startGarbage`): from the remembered cell's corner
/// (`Field::getGlobalCoordinates`, `Field.cpp:143-149`) to 32 px above the
/// middle of the receiving field's top (`getTopCoordinates(-1)`,
/// `Field.cpp:120-126`), pulled through a middle point 96 px up and 96 px
/// to the side away from the sender's holder (`dir` +1 for player 1,
/// `NextPuyo::getOrientation`).
#[test]
fn the_light_path_matches_legacys_points() {
    let p1 = (vec2(48.0, 84.0), 1.0, true);
    let p2 = (vec2(400.0, 84.0), 1.0, false);
    // Player 1's link at column 3, row 5 attacks player 2.
    let path = light_path(p1, (3, 5), (p2.0, p2.1));
    assert_eq!(path.start, vec2(144.0, 280.0));
    assert_eq!(path.middle, vec2(48.0, 184.0));
    assert_eq!(path.end, vec2(496.0, 52.0));
    // Player 2's defence at column 0, row 11 flies to its own tray.
    let path = light_path(p2, (0, 11), (p2.0, p2.1));
    assert_eq!(path.start, vec2(400.0, 112.0));
    assert_eq!(path.middle, vec2(496.0, 16.0));
    assert_eq!(path.end, vec2(496.0, 52.0));
    // A quarter-size opponent (5 players): scaled cell and top, unscaled pull.
    let small = (vec2(400.0, 84.0), 0.5, false);
    let path = light_path(small, (2, 0), (p1.0, p1.1));
    assert_eq!(path.start, vec2(432.0, 252.0));
    assert_eq!(path.middle, vec2(528.0, 156.0));
    assert_eq!(path.end, vec2(144.0, 52.0));
}

/// `LightEffect::draw`: the head at timer/100 along the Bézier; 60 tail
/// pieces each a third of a step behind, opacity `(60 - i) / 60`, drawn
/// while their own timer is below 100.
#[test]
fn the_light_and_its_tail_follow_the_bezier() {
    let path = light_path(
        (vec2(48.0, 84.0), 1.0, true),
        (3, 5),
        (vec2(400.0, 84.0), 1.0),
    );
    // Worked by hand at u = 0.48: (1-u)² S + 2u(1-u) M + u² E.
    let p = path.at(0.48);
    assert!(close(p.x, 177.1776) && close(p.y, 179.5456), "{p}");
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    first_attack(&mut g);
    let light = g.lights()[0];
    let path = LightPath {
        start: vec2(0.0, 0.0),
        middle: vec2(100.0, 0.0),
        end: vec2(300.0, 0.0),
    };
    // Timer 0: all 60 pieces, the oldest behind the start, the newest on it.
    let tail = light.tail(&path);
    assert_eq!(tail.len(), 60);
    assert!(close(tail[0].1, 1.0 / 60.0) && close(tail[59].1, 1.0));
    assert_eq!(tail[59].0, path.start);
    assert!(tail[0].0.x < 0.0);
    assert_eq!(light.head(&path), Some(path.start));
    // After 21 Ticks (100.8) only the pieces still under 100 are drawn:
    // i > 2.4, so 57 of them.
    for _ in 0..21 {
        g.tick();
    }
    assert_eq!(g.lights()[0].tail(&path).len(), 57);
}
