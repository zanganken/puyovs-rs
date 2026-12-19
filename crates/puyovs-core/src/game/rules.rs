//! Rule Sets: a `RuleSetKind` plus typed `RoomOptions` resolve into one
//! plain [`Rules`] (`Puyolib/RuleSet/RuleSet.cpp`, `Game::setRules`).

use super::Phase;
use super::tables::{CHAIN_BONUS_TSU, COLOR_BONUS_TSU, LINK_BONUS_TSU};

/// The Rule Set a Match is played under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSetKind {
    /// Legacy's online Tsu (`TsuOnlineRuleSet`).
    Tsu,
}

/// Room options that adjust a Rule Set, as typed values. The defaults are
/// Legacy's (`GameSettings`, `RuleSetInfo::setRules` for Tsu). The Room
/// description string they travel in is read and written outside the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomOptions {
    /// Score per garbage puyo sent.
    pub target_point: i32,
    /// Seconds before the target point starts to fall (margin time).
    pub margin_time: i32,
    /// The shortest chain that sends garbage.
    pub required_chain: i32,
    /// Group size that pops.
    pub puyo_to_clear: i32,
    /// Pressing Up drops the piece straight down and locks it.
    pub quick_drop: bool,
    /// How many colours each Seat plays with.
    pub colour_count: ColourCount,
    /// Fever attack power, in percent. Only the Fever Rule Sets read it.
    pub fever_power: i32,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            target_point: 70,
            margin_time: 192,
            required_chain: 0,
            puyo_to_clear: 4,
            quick_drop: false,
            colour_count: ColourCount::PlayersChoose,
            fever_power: 100,
        }
    }
}

/// The Room's colours option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourCount {
    /// Each player picks before the Match, possibly with a handicap; the
    /// choice arrives in [`SeatSetup`](super::SeatSetup).
    PlayersChoose,
    /// Every Seat plays with this many colours, whatever its
    /// [`SeatSetup`](super::SeatSetup) says, and nobody gets a handicap.
    /// Outside 3-5 it means [`PlayersChoose`](Self::PlayersChoose), as in
    /// Legacy.
    Fixed(u8),
}

/// Everything a Seat needs to know about the rules, resolved once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rules {
    pub(crate) kind: RuleSetKind,
    pub(crate) target_point: i32,
    /// Margin time in Ticks.
    pub(crate) margin_time: i32,
    pub(crate) required_chain: i32,
    pub(crate) puyo_to_clear: i32,
    pub(crate) quick_drop: bool,
    /// Every Seat's colours, when the Room fixes them.
    pub(crate) fixed_colors: Option<u8>,
    /// Fever attack power in percent (`m_feverPower`, 1.0 unless the Room
    /// sets a positive value).
    pub(crate) fever_power: i32,
    /// Puyos above a gap fall one after another (`m_delayedFall`).
    pub(crate) delayed_fall: bool,
    /// Soft drop points join the next chain's attack (`m_addDropBonus`).
    pub(crate) add_drop_bonus: bool,
    /// Ticks from a group's pop to its attack (`m_chainPopSpeed`).
    pub(crate) chain_pop_speed: i32,
    /// Bounce timer end and step (`m_puyoBounceEnd`, `m_puyoBounceSpeed`).
    pub(crate) bounce_end: i32,
    pub(crate) bounce_speed: i32,
    /// Garbage animation step and end, in tenths (`m_garbageSpeed` 4.8,
    /// `m_garbageEndTime` 100).
    pub(crate) garbage_speed: i32,
    pub(crate) garbage_end: i32,
}

impl Rules {
    pub(crate) fn resolve(kind: RuleSetKind, options: &RoomOptions) -> Self {
        match kind {
            RuleSetKind::Tsu => Self {
                kind,
                target_point: if options.target_point > 0 {
                    options.target_point
                } else {
                    70
                },
                margin_time: options.margin_time * 60,
                required_chain: options.required_chain.max(0),
                puyo_to_clear: if options.puyo_to_clear > 0 {
                    options.puyo_to_clear
                } else {
                    4
                },
                quick_drop: options.quick_drop,
                fixed_colors: match options.colour_count {
                    ColourCount::Fixed(n @ 3..=5) => Some(n),
                    _ => None,
                },
                fever_power: if options.fever_power > 0 {
                    options.fever_power
                } else {
                    100
                },
                delayed_fall: false,
                add_drop_bonus: true,
                chain_pop_speed: 25,
                bounce_end: 50,
                bounce_speed: 2,
                garbage_speed: 48,
                garbage_end: 1000,
            },
        }
    }

    /// `TsuOnlineRuleSet::endPhase`: where each Phase goes when its handler
    /// ends it. A Remote Seat waits for its `g`/`n` where a Local Seat drops
    /// garbage, and confirms nothing.
    pub(crate) fn next_phase(&self, phase: Phase, found_chain: bool, remote: bool) -> Phase {
        match self.kind {
            RuleSetKind::Tsu => match phase {
                Phase::GetReady | Phase::CheckAllClear if remote => Phase::WaitGarbage,
                Phase::GetReady | Phase::CheckAllClear => Phase::DropGarbage,
                Phase::Prepare => Phase::Move,
                Phase::Move => Phase::CreatePuyo,
                Phase::CreatePuyo => Phase::DropPuyo,
                Phase::DropPuyo => Phase::FallPuyo,
                Phase::FallPuyo => Phase::SearchChain,
                Phase::SearchChain if found_chain => Phase::DestroyPuyo,
                Phase::SearchChain => Phase::CheckAllClear,
                Phase::DestroyPuyo => Phase::Garbage,
                Phase::Garbage => Phase::DropPuyo,
                Phase::WaitGarbage | Phase::DropGarbage => Phase::FallGarbage,
                Phase::FallGarbage if remote => Phase::CheckLoser,
                Phase::FallGarbage => Phase::WaitConfirmGarbage,
                Phase::WaitConfirmGarbage => Phase::CheckLoser,
                Phase::CheckLoser => Phase::Prepare,
                _ => Phase::Idle,
            },
        }
    }

    /// `getLinkBonus`: by group size, clamped to the table.
    pub(crate) fn link_bonus(&self, size: usize) -> i32 {
        match size {
            0 => 0,
            n => LINK_BONUS_TSU[(n - 1).min(LINK_BONUS_TSU.len() - 1)],
        }
    }

    /// `getColorBonus`: by number of distinct colours popped.
    pub(crate) fn color_bonus(&self, colors: usize) -> i32 {
        match colors {
            0 => 0,
            n => COLOR_BONUS_TSU[(n - 1).min(COLOR_BONUS_TSU.len() - 1)],
        }
    }

    /// `TsuOnlineRuleSet::getChainBonus`: the table up to 16, then +32 per
    /// chain, capped at 999.
    pub(crate) fn chain_bonus(&self, chain: u32) -> i32 {
        match chain {
            0 => 0,
            n if n > 16 => (CHAIN_BONUS_TSU[15] + 32 * (n as i32 - 16)).min(999),
            n => CHAIN_BONUS_TSU[n as usize - 1],
        }
    }

    /// `getTargetFromMargin`: the target point for the next piece. Constant
    /// until the margin time elapses, then 3/4 and halved in turn every
    /// 16 seconds, 13 steps at most, never below 1. Legacy divides by
    /// `pow(2., step)`; the integer shift is exact.
    pub(crate) fn target_at(&self, margin_timer: i32) -> i32 {
        if margin_timer < self.margin_time {
            return self.target_point;
        }
        let step = ((margin_timer - self.margin_time) / (16 * 60)).min(13);
        let (out, shift) = if step % 2 == 0 {
            (self.target_point * 3 / 4, step / 2)
        } else {
            (self.target_point, (step + 1) / 2)
        };
        (out / (1 << shift)).max(1)
    }
}
