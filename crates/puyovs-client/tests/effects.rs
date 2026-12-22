//! Popping puyos, their particles and the chain word, Tick by Tick, against
//! Legacy's source: `Field::popPuyoAnim` (`Field.cpp:1273-1284`),
//! `Particle` and `ChainWord` (`OtherObjects.cpp:24-65, 120-183`) and
//! `Player::destroyPuyos` (`Player.cpp:1236-1249`).

use bevy::math::{Vec2, vec2};
use puyovs_client::cpu::Cpu;
use puyovs_client::effects::{FieldEffects, Particle};
use puyovs_client::play::ArenaMatch;
use puyovs_core::game::{
    Event, Match, MatchSetup, PoppedGroup, PuyoKind, RoomOptions, RuleSetKind, SeatSetup, TickInput,
};

/// Two CPUs playing each other.
struct Game {
    arena: ArenaMatch,
    cpus: Vec<Cpu>,
}

/// A link on the Tick it pops.
struct Link {
    seat: usize,
    chain: u32,
    groups: Vec<PoppedGroup>,
    before: Match,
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

    /// Plays to the first link that `wanted` takes.
    fn link(&mut self, wanted: impl Fn(&Link, &Match) -> bool) -> Link {
        for _ in 0..60_000 {
            let before = self.arena.current().clone();
            for event in self.tick() {
                if let Event::Popped {
                    seat,
                    chain,
                    groups,
                    ..
                } = event
                {
                    let link = Link {
                        seat,
                        chain,
                        groups,
                        before: before.clone(),
                    };
                    if wanted(&link, self.arena.current()) {
                        return link;
                    }
                }
            }
        }
        panic!("no such link");
    }

    fn field(&self, seat: usize) -> &FieldEffects {
        self.arena.effects(seat).field()
    }

    fn popping(&self, seat: usize) -> Vec<(i32, i32)> {
        self.field(seat).popping.iter().map(|p| p.cell).collect()
    }
}

fn puyos(link: &Link) -> usize {
    link.groups.iter().map(|g| g.cells.len()).sum()
}

/// The garbage beside the link's puyos.
fn garbage_beside(link: &Link) -> Vec<(i32, i32)> {
    let view = link.before.view();
    let mut out = Vec::new();
    for &(x, y) in link.groups.iter().flat_map(|g| &g.cells) {
        for at in [(x, y + 1), (x + 1, y), (x, y - 1), (x - 1, y)] {
            let garbage = view
                .seat(link.seat)
                .cell(at.0, at.1)
                .is_some_and(|p| p.kind == PuyoKind::Nuisance);
            if garbage && at.1 < 12 && !out.contains(&at) {
                out.push(at);
            }
        }
    }
    out
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Four puyos: Legacy's loop erases the first and third on the 25th Tick
/// after the link pops, the second on the 26th and the last on the 27th.
#[test]
fn a_link_of_four_leaves_in_three_waves() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let link = g.link(|l, _| puyos(l) == 4 && garbage_beside(l).is_empty());
    // `searchChain` takes a group from its last cell.
    let order: Vec<_> = link.groups[0].cells.iter().rev().copied().collect();
    // 1.3 times the size through timer 10, then down to 0.52 (`Puyo::pop`).
    for timer in 1..=25 {
        assert_eq!(g.popping(link.seat), order, "timer {timer}");
        let legacy = match timer {
            1..=10 => 1.3,
            11 => 1.248,
            18 => 0.884,
            25 => 0.52,
            _ => 1.3 - 0.052 * (timer - 10) as f32,
        };
        for p in &g.field(link.seat).popping {
            assert!(close(p.scale(), legacy), "timer {timer}: {}", p.scale());
        }
        assert!(g.field(link.seat).particles.is_empty());
        g.tick();
    }
    assert_eq!(g.popping(link.seat), [order[1], order[3]]);
    assert_eq!(g.field(link.seat).particles.len(), 6);
    // Those passed over keep their last size.
    assert!(close(g.field(link.seat).popping[0].scale(), 0.52));
    g.tick();
    assert_eq!(g.popping(link.seat), [order[3]]);
    assert_eq!(g.field(link.seat).particles.len(), 9);
    g.tick();
    assert!(g.popping(link.seat).is_empty());
    assert_eq!(g.field(link.seat).particles.len(), 12);
}

/// Each puyo throws three balls of its colour from its middle, give or
/// take 5 px, at -3..3 across and -6..-2.68 up; each Tick they gain 0.3
/// down and shrink by 0.05, from 1.15, and are last drawn at 0.1.
#[test]
fn a_popped_puyo_bursts_into_three_falling_balls() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let link = g.link(|l, _| puyos(l) == 4 && garbage_beside(l).is_empty());
    for _ in 0..25 {
        g.tick();
    }
    let group = &link.groups[0];
    let first = *group.cells.last().unwrap();
    let start: Vec<Particle> = g.field(link.seat).particles.clone();
    // The middle of the cell as it is drawn: columns 30 px apart, centred.
    let middle = vec2(
        21.0 + 30.0 * first.0 as f32,
        336.0 - 28.0 * first.1 as f32 - 14.0,
    );
    for p in &start[..3] {
        assert_eq!((p.color, p.scale), (group.color, 1.0));
        let off = p.at - middle;
        assert!(off.abs().max_element() <= 5.0, "{off}");
        assert!(p.speed.x.abs() <= 3.0 && (-6.0..=-2.68).contains(&p.speed.y));
    }
    assert_ne!(start[0].speed, start[1].speed);
    let (mut at, mut speed): (Vec2, Vec2) = (start[0].at, start[0].speed);
    for t in 1..=22 {
        g.tick();
        speed.y += 0.3;
        at += speed;
        let p = g.field(link.seat).particles[0];
        assert!(p.at.distance(at) < 1e-2, "Tick {t}: {} {at}", p.at);
        assert!(close(p.scale, 1.2 - 0.05 * t as f32), "Tick {t}");
    }
    // The first wave's six are gone on the 23rd Tick.
    g.tick();
    assert_eq!(g.field(link.seat).particles.len(), 6);
}

/// Garbage beside a link pops with it, ahead of the puyo it is beside, and
/// throws nothing.
#[test]
fn garbage_pops_with_the_link_and_throws_no_balls() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let link = g.link(|l, _| !garbage_beside(l).is_empty());
    let mut garbage: Vec<_> = g
        .field(link.seat)
        .popping
        .iter()
        .filter(|p| p.kind == PuyoKind::Nuisance)
        .map(|p| p.cell)
        .collect();
    let mut expected = garbage_beside(&link);
    garbage.sort();
    expected.sort();
    assert_eq!(garbage, expected);
    let all = puyos(&link) + expected.len();
    assert_eq!(g.field(link.seat).popping.len(), all);
    let mut thrown = 0;
    while !g.field(link.seat).popping.is_empty() {
        g.tick();
        thrown = thrown.max(g.field(link.seat).particles.len());
    }
    assert_eq!(thrown, 3 * puyos(&link));
}

/// `ChainWord`: it shows 23 Ticks after the link pops, two rows above its
/// highest puyo, rises for 14 Ticks and is drawn for 52.
#[test]
fn the_chain_word_shows_when_the_pop_ends_and_rises_for_14_ticks() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let link = g.link(|l, _| l.chain == 1 && l.groups[0].cells.iter().any(|c| c.1 > 0));
    for t in 0..23 {
        assert_eq!(g.arena.effects(link.seat).word(), None, "Tick {t}");
        g.tick();
    }
    let word = *g.arena.effects(link.seat).word().expect("the word");
    let cells: Vec<_> = link.groups.iter().flat_map(|g| g.cells.clone()).collect();
    let top = cells.iter().map(|c| c.1).max().unwrap();
    assert_eq!((word.chain, word.cell.1, word.rises()), (1, top, 0));
    assert!(cells.contains(&word.cell));
    // 16 px left of its column's centre, as Legacy's own grid has it.
    let (x, y) = word.cell;
    assert_eq!(
        word.origin(),
        vec2((5 + 30 * x) as f32, (28 * (9 - y)) as f32)
    );
    for t in 1..52 {
        g.tick();
        let word = g.arena.effects(link.seat).word().expect("still shown");
        assert_eq!(word.rises(), t.min(14), "Tick {t}");
    }
    g.tick();
    assert_eq!(g.arena.effects(link.seat).word(), None);
}

/// The next link's word takes the place of the last one.
#[test]
fn a_second_link_shows_its_own_number() {
    let mut g = Game::new(RuleSetKind::Tsu, 11);
    let link = g.link(|l, _| l.chain == 2);
    for _ in 0..23 {
        g.tick();
    }
    assert_eq!(g.arena.effects(link.seat).word().unwrap().chain, 2);
}

/// In fever `m_chainPopSpeed` is 11: the word after 9 Ticks, the first
/// puyos gone after 11.
#[test]
fn a_fever_link_pops_in_11_ticks() {
    let mut g = Game::new(RuleSetKind::EndlessFever, 11);
    let link = g.link(|l, m| m.view().seat(l.seat).fever().active);
    let all = g.popping(link.seat).len();
    for t in 0..11u32 {
        assert_eq!(g.popping(link.seat).len(), all, "Tick {t}");
        let shown = g.arena.effects(link.seat).word();
        assert_eq!(
            shown.is_some_and(|w| w.rises() == t.saturating_sub(9)),
            t >= 9,
            "Tick {t}: {shown:?}"
        );
        g.tick();
    }
    assert_eq!(g.popping(link.seat).len(), all / 2);
    assert!(!g.field(link.seat).particles.is_empty());
}

/// Same Match, same picture: the effects draw nothing from it and add
/// nothing to it.
#[test]
fn the_effects_leave_the_match_alone() {
    let mut g = Game::new(RuleSetKind::OfflineFever, 11);
    let mut plain = g.arena.current().clone();
    for _ in 0..5_000 {
        let mut input = TickInput::new();
        for (seat, cpu) in g.cpus.iter_mut().enumerate() {
            input = input.hold(seat, cpu.buttons(plain.view().seat(seat)));
        }
        plain.tick(input.clone());
        g.arena.tick(input);
    }
    assert!(plain == *g.arena.current());
}
