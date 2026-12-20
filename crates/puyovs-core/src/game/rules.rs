//! Rule Sets: a `RuleSetKind` plus typed `RoomOptions` resolve into one
//! plain [`Rules`] (`Puyolib/RuleSet/RuleSet.cpp`, `Game::setRules`).

use super::Phase;
use super::tables::{
    CHAIN_BONUS_FEVER, CHAIN_BONUS_NORMAL, CHAIN_BONUS_TSU, COLOR_BONUS_FEVER, COLOR_BONUS_TSU,
    LINK_BONUS_FEVER, LINK_BONUS_TSU,
};

/// The Rule Set a Match is played under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSetKind {
    /// Legacy's online Tsu (`TsuOnlineRuleSet`).
    Tsu,
    /// Legacy's offline Tsu (`TsuRuleSet`): online Tsu, but a Seat checks
    /// for a loss on the Tick its garbage has fallen, with no confirmations
    /// to wait for, so the next piece comes a Tick sooner; and an offset
    /// leaves the turn's forgiveness alone.
    OfflineTsu,
    /// Legacy's online Fever (`FeverOnlineRuleSet`).
    Fever,
    /// Legacy's online Fever 15th (`Fever15OnlineRuleSet`).
    Fever15,
    /// Legacy's online Endless Fever VS (`EndlessFeverVsOnlineRuleSet`):
    /// Fever 15th with every Seat in fever from the start, for good.
    EndlessFeverVs,
    /// Legacy's offline Endless (`EndlessRuleSet`), with no parity promise:
    /// Tsu's turn order without fevers, but each Character's drop pattern
    /// and chain power, the Fever link and colour bonuses, puyos falling
    /// one after another, and a second death cell right of the spawn cell.
    Endless,
    /// Legacy's offline Fever (`FeverRuleSet`), with no parity promise: the
    /// online Fever's turn order, but every attack out of fever adds a
    /// second of fever time, an offset never rewards the attacker, the
    /// Character's chain bonus is not scaled down, a fever can end in a
    /// loss, there is no extra garbage for placing with garbage on its way,
    /// and the opening may be four of one colour.
    OfflineFever,
    /// Legacy's offline Endless Fever (`EndlessFeverRuleSet`), with no parity
    /// promise: offline Fever with every Seat in fever from the start, with
    /// 60 seconds of fever time (99 at most) that run down, and a Seat
    /// whose time runs out loses.
    EndlessFever,
    /// Legacy's offline Endless Fever VS (`EndlessFeverVsRuleSet`), shown as
    /// "Non-stop Fever", with no parity promise: the online Endless Fever VS
    /// drawing from 4 fever chain types instead of 12, and the opening may
    /// be four of one colour.
    NonStopFever,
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
    pub color_count: ColorCount,
    /// Fever attack power, in percent. Only the Fever Rule Sets read it.
    pub fever_power: i32,
    /// The fever gauge at the start, 0-7 (anything else is 0). Only the
    /// Fever Rule Sets read it.
    pub initial_fever_count: i32,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            target_point: 70,
            margin_time: 192,
            required_chain: 0,
            puyo_to_clear: 4,
            quick_drop: false,
            color_count: ColorCount::PlayersChoose,
            fever_power: 100,
            initial_fever_count: 0,
        }
    }
}

/// The Room's colours option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorCount {
    /// Each player picks before the Match, possibly with a handicap; the
    /// choice arrives in [`SeatSetup`](super::SeatSetup).
    PlayersChoose,
    /// Every Seat plays with this many colours, whatever its
    /// [`SeatSetup`](super::SeatSetup) says, and nobody gets a handicap.
    /// Outside 3-5 it means [`PlayersChoose`](Self::PlayersChoose), as in
    /// Legacy.
    Fixed(u8),
}

/// What decides a Seat's next Phase, besides the Phase it ends.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PhaseContext {
    pub(crate) found_chain: bool,
    pub(crate) remote: bool,
    pub(crate) fever_mode: bool,
    pub(crate) fever_end: bool,
    pub(crate) popped_chain: bool,
    pub(crate) all_clear: bool,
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
    /// A Local Seat waits for its peers' confirmations before its loss
    /// check (`WAITCONFIRMGARBAGE`): only the online Rule Sets have peers;
    /// the offline ones go from the fallen garbage straight to the check
    /// (`RuleSet.cpp:259,391,535,728,919`).
    pub(crate) confirms_garbage: bool,
    /// Every Seat's colours, when the Room fixes them.
    pub(crate) fixed_colors: Option<u8>,
    /// Fever attack power in percent (`m_feverPower`, 1.0 unless the Room
    /// sets a positive value).
    pub(crate) fever_power: i32,
    /// The fever gauge at the start and after each fever
    /// (`m_initialFeverCount`).
    pub(crate) initial_fever_count: i32,
    /// Pieces follow the Character's drop pattern (`m_useDropPattern`);
    /// otherwise every piece is a doublet.
    pub(crate) drop_pattern: bool,
    /// Pieces and fever chains come from the Mersenne Twister with TGMR,
    /// and garbage falls in the fixed cycle (`m_legacyRng`,
    /// `m_legacyNuisanceDrop`).
    pub(crate) legacy_rng: bool,
    /// A Seat also loses with a puyo right of the spawn cell
    /// (`m_doubleSpawn`).
    pub(crate) double_spawn: bool,
    /// The opening pieces may be four of one colour (`m_allClearStart`).
    pub(crate) all_clear_start: bool,
    /// A Seat can lose as its fever ends (`m_feverDeath`).
    ///
    /// Legacy Rule `fever-death`: in Fever 15th and Endless Fever VS, a
    /// Seat whose fever field covers the spawn cell (or the cell right of
    /// it) as its fever ends loses then, before it goes back to its normal
    /// field. Fever clears the base Rule Set's default, so there the lose
    /// check after the turn's garbage looks at the normal field.
    pub(crate) fever_death: bool,
    /// A Local Seat placing a piece with garbage on its way earns one more
    /// garbage on its next link (`m_bonusEq`).
    pub(crate) bonus_eq: bool,
    /// The Rule Set has fevers: a gauge, fever time, a fever field and tray.
    pub(crate) fever: bool,
    /// Every Seat starts in a fever that never ends (Endless Fever VS).
    pub(crate) endless_fever: bool,
    /// Every Seat starts in a minute of fever, and loses when its fever
    /// time runs out (offline Endless Fever).
    pub(crate) timed_fever: bool,
    /// The most fever time a Seat can bank, in seconds (`m_maxSeconds`).
    pub(crate) max_fever_seconds: i32,
    /// An all clear pays its bonus with the next chain's first link (Tsu's
    /// `onAllClearPop`); the Fever Rule Sets pay it from `CHECKFEVER` or
    /// `CHECKENDFEVER` instead.
    pub(crate) all_clear_pays_with_chain: bool,
    /// An offset forgives the Seat its garbage this turn and fills its fever
    /// gauge (the Fever Rule Sets' and offline Endless's `onOffset`).
    pub(crate) offset_fills_gauge: bool,
    /// Otherwise, an offset takes back the turn's forgiveness (online Tsu's
    /// `onOffset`), or does nothing (offline Tsu keeps the base `RuleSet`'s).
    pub(crate) offset_revokes_forgiveness: bool,
    /// An offset gives the Seat's last attacker, out of fever, a second of
    /// fever time (Fever's `onOffset`).
    pub(crate) offset_rewards_attacker: bool,
    /// Every attack out of fever gives the attacker a second of fever time
    /// (Fever 15th's `onAttack`).
    pub(crate) attack_adds_fever_time: bool,
    /// How many fever chain types the draw picks from (`m_nFeverChains`).
    pub(crate) fever_chain_types: u32,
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
        use RuleSetKind::*;
        let tsu = matches!(kind, Tsu | OfflineTsu);
        let endless = kind == Endless;
        // Tsu's turn order: no fever (Tsu and offline Endless).
        let no_fever = tsu || endless;
        // Legacy's offline Fever Rule Sets keep the base `RuleSet`'s
        // defaults that the online ones change.
        let offline_fever = matches!(kind, OfflineFever | EndlessFever | NonStopFever);
        let positive = |v: i32, default: i32| if v > 0 { v } else { default };
        Self {
            kind,
            target_point: positive(options.target_point, if no_fever { 70 } else { 120 }),
            margin_time: options.margin_time * 60,
            required_chain: options.required_chain.max(0),
            // Legacy Rule `fever-puyo-to-clear`: the Fever Rule Sets always
            // pop groups of 4 (`onInit`), whatever the Room says.
            puyo_to_clear: if no_fever {
                positive(options.puyo_to_clear, 4)
            } else {
                4
            },
            quick_drop: options.quick_drop,
            confirms_garbage: matches!(kind, Tsu | Fever | Fever15 | EndlessFeverVs),
            fixed_colors: match options.color_count {
                ColorCount::Fixed(n @ 3..=5) => Some(n),
                _ => None,
            },
            fever_power: positive(options.fever_power, 100),
            initial_fever_count: if (0..=7).contains(&options.initial_fever_count) {
                options.initial_fever_count
            } else {
                0
            },
            drop_pattern: !tsu,
            legacy_rng: !no_fever,
            double_spawn: !tsu,
            all_clear_start: no_fever || matches!(kind, OfflineFever | NonStopFever),
            // Legacy's base `RuleSet` default; only Fever clears it.
            fever_death: kind != Fever && !no_fever,
            bonus_eq: kind == Fever,
            fever: !no_fever,
            endless_fever: matches!(kind, EndlessFeverVs | NonStopFever),
            timed_fever: kind == EndlessFever,
            max_fever_seconds: if kind == EndlessFever { 99 } else { 30 },
            all_clear_pays_with_chain: no_fever,
            offset_fills_gauge: !tsu,
            offset_revokes_forgiveness: kind == Tsu,
            offset_rewards_attacker: kind == Fever,
            attack_adds_fever_time: matches!(kind, Fever15 | EndlessFeverVs) || offline_fever,
            fever_chain_types: if kind == Fever || offline_fever {
                4
            } else {
                12
            },
            delayed_fall: !tsu,
            add_drop_bonus: tsu,
            // (`EndlessRuleSet` keeps the base `RuleSet`'s defaults for the
            // rest: delayed fall, double spawn, no drop bonus.)
            chain_pop_speed: 25,
            bounce_end: 50,
            bounce_speed: 2,
            garbage_speed: 48,
            garbage_end: 1000,
        }
    }

    /// `endPhase` of each Rule Set: where each Phase goes when its handler
    /// ends it. A Remote Seat waits for its `g`/`n` where a Local Seat drops
    /// garbage, waits for `fe`/`fc` where a Local Seat checks its fever
    /// time, and confirms nothing; offline, no Seat confirms.
    pub(crate) fn next_phase(&self, phase: Phase, at: PhaseContext) -> Phase {
        let PhaseContext {
            found_chain,
            remote,
            ..
        } = at;
        match self.kind {
            RuleSetKind::Tsu | RuleSetKind::OfflineTsu | RuleSetKind::Endless => match phase {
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
                Phase::FallGarbage if remote || !self.confirms_garbage => Phase::CheckLoser,
                Phase::FallGarbage => Phase::WaitConfirmGarbage,
                Phase::WaitConfirmGarbage => Phase::CheckLoser,
                Phase::CheckLoser => Phase::Prepare,
                _ => Phase::Idle,
            },
            RuleSetKind::Fever
            | RuleSetKind::Fever15
            | RuleSetKind::EndlessFeverVs
            | RuleSetKind::OfflineFever
            | RuleSetKind::EndlessFever
            | RuleSetKind::NonStopFever => {
                let garbage = if remote {
                    Phase::WaitGarbage
                } else {
                    Phase::DropGarbage
                };
                match phase {
                    // Legacy Rule `endless-fever-vs`: straight to the fever.
                    Phase::GetReady if self.endless_fever || self.timed_fever => Phase::CheckFever,
                    Phase::GetReady => garbage,
                    Phase::Prepare => Phase::Move,
                    Phase::Move => Phase::CreatePuyo,
                    Phase::CreatePuyo => Phase::DropPuyo,
                    Phase::DropPuyo => Phase::FallPuyo,
                    Phase::FallPuyo => Phase::SearchChain,
                    Phase::SearchChain if found_chain => Phase::DestroyPuyo,
                    Phase::SearchChain => Phase::CheckAllClear,
                    Phase::DestroyPuyo => Phase::Garbage,
                    Phase::Garbage => Phase::DropPuyo,
                    Phase::CheckAllClear if at.fever_mode && remote => Phase::CheckEndFeverOnline,
                    Phase::CheckAllClear if at.fever_mode => Phase::CheckEndFever,
                    Phase::CheckAllClear => garbage,
                    Phase::WaitGarbage | Phase::DropGarbage => Phase::FallGarbage,
                    Phase::CheckEndFeverOnline => Phase::CheckEndFever,
                    Phase::CheckEndFever if at.fever_end => Phase::EndFever,
                    Phase::CheckEndFever if !at.popped_chain => garbage,
                    Phase::CheckEndFever => Phase::DropFever,
                    Phase::EndFever => garbage,
                    Phase::FallGarbage if remote || !self.confirms_garbage => Phase::CheckLoser,
                    Phase::FallGarbage => Phase::WaitConfirmGarbage,
                    Phase::WaitConfirmGarbage => Phase::CheckLoser,
                    Phase::CheckLoser if at.fever_mode => Phase::Prepare,
                    Phase::CheckLoser => Phase::CheckFever,
                    Phase::CheckFever if at.fever_mode => Phase::PrepareFever,
                    Phase::CheckFever if !at.all_clear => Phase::Prepare,
                    Phase::CheckFever => Phase::DropPuyo,
                    Phase::PrepareFever => Phase::DropFever,
                    Phase::DropFever => Phase::DropPuyo,
                    // A Seat can lose in the middle of a fever check.
                    Phase::LoseDrop => Phase::LoseDrop,
                    Phase::WaitLose => Phase::WaitLose,
                    _ => Phase::Idle,
                }
            }
        }
    }

    /// `getLinkBonus`: by group size, clamped to the table.
    pub(crate) fn link_bonus(&self, size: usize) -> i32 {
        let table = match self.kind {
            RuleSetKind::Tsu | RuleSetKind::OfflineTsu => &LINK_BONUS_TSU,
            _ => &LINK_BONUS_FEVER,
        };
        match size {
            0 => 0,
            n => table[(n - 1).min(table.len() - 1)],
        }
    }

    /// `getColorBonus`: by number of distinct colours popped.
    pub(crate) fn color_bonus(&self, colors: usize) -> i32 {
        let table = match self.kind {
            RuleSetKind::Tsu | RuleSetKind::OfflineTsu => &COLOR_BONUS_TSU,
            _ => &COLOR_BONUS_FEVER,
        };
        match colors {
            0 => 0,
            n => table[(n - 1).min(table.len() - 1)],
        }
    }

    /// `getChainBonus`. Tsu: the table up to 16, then +32 per chain, capped
    /// at 999.
    ///
    /// Legacy Rule `character-chain-power`: in the Fever Rule Sets the
    /// bonus is the Character's own, from one table outside fever and
    /// another in fever, 999 past 24 links. Fever scales it by 699/999 and
    /// gives the first link none; Fever 15th and Endless Fever VS use the
    /// tables as they are.
    pub(crate) fn chain_bonus(&self, chain: u32, character: u8, fever_mode: bool) -> i32 {
        if chain == 0 {
            return 0;
        }
        let n = chain as usize - 1;
        let character = usize::from(character).min(CHAIN_BONUS_NORMAL.len() - 1);
        let table = if fever_mode {
            &CHAIN_BONUS_FEVER
        } else {
            &CHAIN_BONUS_NORMAL
        };
        match self.kind {
            RuleSetKind::Tsu | RuleSetKind::OfflineTsu if n >= 16 => {
                (CHAIN_BONUS_TSU[15] + 32 * (n as i32 - 15)).min(999)
            }
            RuleSetKind::Tsu | RuleSetKind::OfflineTsu => CHAIN_BONUS_TSU[n],
            RuleSetKind::Fever if n == 0 => 0,
            _ if n > 23 => 999,
            RuleSetKind::Fever => table[character][n] * 699 / 999,
            _ => table[character][n],
        }
    }

    /// Legacy Rule `margin-time` (`getTargetFromMargin`): the target point
    /// for the next piece. Constant until the margin time elapses, then 3/4
    /// and halved in turn every 16 seconds, 13 steps at most, and never
    /// below one. Legacy divides by `pow(2., step)`; the integer shift is
    /// exact. A Remote Seat takes its peer's margin timer from each `p`,
    /// unless it is more than 20 seconds ahead of its own.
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
