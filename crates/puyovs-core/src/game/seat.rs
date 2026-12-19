//! One Seat's explicit Phase state machine (`Puyolib/Player.cpp`).

use std::collections::VecDeque;

use super::field::Field;
use super::piece::{Controls, Piece, SPAWN};
use super::rng::ClassicPuyoRng;
use super::rules::Rules;
use super::{Color, Event, Phase, Placement, PoppedGroup, PuyoKind, SeatMessage, TickOutput};
use crate::legacy_float;

/// Ticks of the ready-go countdown before the first piece.
const GET_READY_TICKS: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoseWin {
    Playing,
    /// Lost, waiting for the other Seats to confirm.
    LoseWait,
    Lost,
}

/// What a Seat sees of the rest of the Match during its Tick.
pub(crate) struct Ctx<'a> {
    pub(crate) rules: &'a Rules,
    pub(crate) seat: usize,
    /// Every Seat in the Match (Legacy `m_players.size()`).
    pub(crate) seats: usize,
    /// Seats still playing (Legacy `getActivePlayers()`).
    pub(crate) active: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seat {
    pub(crate) phase: Phase,
    pub(crate) field: Field,
    pub(crate) piece: Piece,
    pub(crate) controls: Controls,
    /// Legacy `m_nextList`: colours in pairs, the next piece first.
    pub(crate) next: VecDeque<Color>,
    rng: ClassicPuyoRng,
    colors: u8,
    pub(crate) turns: u32,
    ready_go_timer: i32,
    margin_timer: i32,
    target_point: i32,
    /// Legacy `m_scoreVal`, the score shown.
    pub(crate) score: i32,
    /// Legacy `m_currentScore`, the score not yet turned into attack.
    current_score: i32,
    drop_bonus: i32,
    pub(crate) chain: u32,
    found_chain: bool,
    all_clear: bool,
    create_puyo: bool,
    destroy_timer: i32,
    garbage_timer: i32,
    eq: i32,
    bonus_eq: bool,
    divider: i32,
    pub(crate) lose_win: LoseWin,
}

impl Seat {
    /// `Player::reset` for an active Seat: field cleared, values initialised,
    /// next list drawn, Phase GETREADY.
    pub(crate) fn new(rules: &Rules, seed: u32, colors: u8) -> Self {
        let mut seat = Self {
            phase: Phase::GetReady,
            field: Field::new(),
            piece: Piece::new(),
            controls: Controls::default(),
            next: VecDeque::new(),
            rng: ClassicPuyoRng::new(seed),
            colors,
            turns: 0,
            ready_go_timer: 0,
            margin_timer: 0,
            target_point: rules.target_point,
            score: 0,
            current_score: 0,
            drop_bonus: 0,
            chain: 0,
            found_chain: false,
            all_clear: false,
            create_puyo: false,
            destroy_timer: 0,
            garbage_timer: 0,
            eq: 0,
            bonus_eq: false,
            divider: 2,
            lose_win: LoseWin::Playing,
        };
        // `initNextList`: two 3-colour pairs, then one of the Seat's colours.
        seat.add_pair(3);
        seat.add_pair(3);
        seat.add_pair(colors);
        seat
    }

    fn add_pair(&mut self, colors: u8) {
        let c1 = self.rng.next(colors);
        let c2 = self.rng.next(colors);
        self.next.push_back(c1);
        self.next.push_back(c2);
    }

    fn end_phase(&mut self, rules: &Rules) {
        let next = rules.next_phase(self.phase, self.found_chain);
        match next {
            Phase::CreatePuyo => self.create_puyo = true,
            Phase::DestroyPuyo => self.destroy_timer = 1,
            _ => {}
        }
        self.phase = next;
    }

    /// Legacy Rule `phase-tick-order`: `Player::play`. Every handler whose
    /// Phase is current runs, in Legacy's code order, so a Phase ended by an
    /// earlier handler can run its own handler in the same Tick, while one
    /// whose handler comes earlier in the order waits for the next Tick.
    pub(crate) fn play(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        let rules = ctx.rules;
        if !matches!(self.phase, Phase::PickColors | Phase::Idle) {
            self.margin_timer += 1;
        }
        if self.phase == Phase::GetReady {
            self.get_ready(rules);
        }
        if self.phase == Phase::Prepare {
            self.prepare(rules);
        }
        let moved = self
            .piece
            .tick(&self.field, &mut self.controls, self.phase == Phase::Move);
        self.score += moved.drop_points;
        self.drop_bonus += moved.drop_points;
        if moved.locked {
            // Legacy Rule `own-piece-turns`: one turn per piece locked.
            self.turns += 1;
            self.end_phase(rules);
        }
        if self.phase == Phase::CreatePuyo {
            self.place_piece(ctx, out);
            self.chain = 0;
            if rules.margin_time >= 0 {
                self.target_point = rules.target_at(self.margin_timer);
            }
        }
        if self.phase == Phase::DropPuyo {
            self.field.drop_puyos();
            self.end_phase(rules);
        }
        self.field.fall(rules.delayed_fall);
        self.field.bounce(rules.bounce_end, rules.bounce_speed);
        if matches!(self.phase, Phase::FallPuyo | Phase::FallGarbage) && self.field.is_settled() {
            self.end_phase(rules);
        }
        if self.phase == Phase::SearchChain {
            self.search_chain(ctx, out);
        }
        if self.phase == Phase::DestroyPuyo {
            self.destroy_puyos(ctx);
        }
        if self.phase == Phase::Garbage {
            self.garbage(ctx, out);
        }
        if self.phase == Phase::CheckAllClear {
            if self.field.count() == 0 {
                self.all_clear = true;
                out.events.push(Event::AllClear { seat: ctx.seat });
            }
            self.end_phase(rules);
        }
        if self.phase == Phase::DropGarbage {
            self.drop_garbage(ctx, out);
        }
        if self.phase == Phase::CheckLoser {
            self.check_loser(ctx, out);
        }
        if self.phase == Phase::WaitConfirmGarbage {
            // No Seat lags more than three drops behind until Remote Seats
            // send confirmations.
            self.end_phase(rules);
        }
        if self.phase == Phase::LoseDrop {
            self.lose_game(ctx);
        }
    }

    fn get_ready(&mut self, rules: &Rules) {
        if self.ready_go_timer >= GET_READY_TICKS {
            self.controls.release();
            self.end_phase(rules);
            self.ready_go_timer = 0;
            return;
        }
        self.ready_go_timer += 1;
    }

    fn prepare(&mut self, rules: &Rules) {
        let c1 = self.next[0];
        let c2 = self.next[1];
        self.add_pair(self.colors);
        if self.next.len() > 6 {
            self.next.pop_front();
            self.next.pop_front();
        }
        self.piece.prepare(c1, c2);
        self.end_phase(rules);
        self.create_puyo = false;
    }

    /// `Field::createPuyo`: once the rotation animation has finished, send
    /// the placement and put the piece on the field.
    fn place_piece(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        if !self.create_puyo || self.piece.rotate_counter != 0 || self.piece.flip_counter != 0 {
            return;
        }
        self.divider = (ctx.active as i32).max(2);
        let p = &self.piece;
        out.messages.push((
            ctx.seat,
            SeatMessage::Place(Placement {
                color1: p.color1 as i32,
                color2: p.color2 as i32,
                color_big: p.color_big as i32,
                positions: p.pos,
                score_val: self.score,
                drop_bonus: self.drop_bonus,
                margin_timer: self.margin_timer,
                divider: self.divider,
                bonus_eq: i32::from(self.bonus_eq),
            }),
        ));
        for ((x, y), color) in self.piece.cells() {
            self.field.add(x, y, PuyoKind::Color(color));
        }
        self.end_phase(ctx.rules);
    }

    fn search_chain(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        let rules = ctx.rules;
        self.field.clear_hidden_rows();
        let groups = self.field.pop_groups(rules.puyo_to_clear);
        self.found_chain = !groups.is_empty();

        let mut point = 0;
        let mut link_bonus = 0;
        let mut colors = [false; 5];
        for (color, cells) in &groups {
            colors[*color as usize] = true;
            point += 10 * cells.len() as i32;
            link_bonus += rules.link_bonus(cells.len());
        }
        if self.found_chain {
            self.chain += 1;
        } else {
            self.bonus_eq = false;
        }
        let distinct = colors.iter().filter(|c| **c).count();
        let mut bonus = rules.chain_bonus(self.chain) + rules.color_bonus(distinct) + link_bonus;
        if self.chain == 1 && bonus == 0 {
            bonus = 1;
        }
        if self.chain > 0 {
            self.score += point * bonus;
            self.current_score += point * bonus;
            if rules.add_drop_bonus {
                self.current_score += self.drop_bonus_once();
            }
        }
        // Tsu: an all clear pays 30 garbage with the next chain.
        if self.chain > 0 && self.all_clear {
            self.current_score += 30 * self.target_point;
            self.all_clear = false;
        }
        if self.found_chain {
            out.events.push(Event::Popped {
                seat: ctx.seat,
                chain: self.chain,
                groups: groups
                    .into_iter()
                    .map(|(color, cells)| PoppedGroup { color, cells })
                    .collect(),
            });
        }
        self.end_phase(rules);
    }

    /// Legacy Rule `drop-bonus`: soft drop points join the attack of the
    /// next chain, capped at 300, and only its first search uses them.
    fn drop_bonus_once(&mut self) -> i32 {
        let bonus = self.drop_bonus.min(300);
        self.drop_bonus = 0;
        bonus
    }

    fn destroy_puyos(&mut self, ctx: &Ctx) {
        let rules = ctx.rules;
        self.destroy_timer += 1;
        if self.destroy_timer != rules.chain_pop_speed {
            return;
        }
        if self.chain as i32 >= rules.required_chain {
            let div = if ctx.seats > 1 {
                self.divider.max(2)
            } else {
                2
            };
            let units = self.current_score / self.target_point;
            self.eq = legacy_float::attack(units, div);
            self.current_score -= self.target_point * units;
            if self.bonus_eq {
                self.eq += 1;
                self.bonus_eq = false;
            }
        } else {
            self.current_score = 0;
        }
        self.end_phase(rules);
    }

    /// `Player::garbagePhase` with no garbage queued and no opponents: the
    /// whole attack is sent.
    fn garbage(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        let rules = ctx.rules;
        if self.garbage_timer == 0 && self.eq > 0 {
            out.events.push(Event::AttackSent {
                seat: ctx.seat,
                chain: self.chain,
                amount: self.eq,
            });
        }
        self.garbage_timer += rules.garbage_speed;
        if self.garbage_timer > rules.garbage_end {
            self.eq = 0;
            self.garbage_timer = 0;
            self.end_phase(rules);
        }
    }

    fn drop_garbage(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        // Nothing is ever queued for a lone Seat: Legacy sends `n`.
        out.messages.push((ctx.seat, SeatMessage::NoGarbage));
        self.end_phase(ctx.rules);
    }

    /// The Seat loses when its piece spawn cell is taken.
    fn check_loser(&mut self, ctx: &Ctx, out: &mut TickOutput) {
        if self.field.is_puyo(SPAWN.0, SPAWN.1) {
            self.lose_win = LoseWin::LoseWait;
            self.phase = Phase::LoseDrop;
            out.messages.push((ctx.seat, SeatMessage::Lose));
            out.events.push(Event::Lost { seat: ctx.seat });
        } else {
            self.end_phase(ctx.rules);
        }
    }

    /// `Player::loseGame`: the loss is final once every other active Seat
    /// has confirmed it.
    fn lose_game(&mut self, ctx: &Ctx) {
        let confirmed = 0;
        if self.lose_win == LoseWin::LoseWait && confirmed == ctx.seats - 1 {
            self.lose_win = LoseWin::Lost;
        }
    }
}
