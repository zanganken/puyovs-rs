//! Legacy's `spectate|` snapshot of one Seat, in both directions: written
//! exactly as Legacy writes it, and read back into a best-effort Seat.

use super::field::Field;
use super::{BOARD_HEIGHT, BOARD_WIDTH, Match, Phase, PuyoKind};
use crate::message::SpectateState;

/// Tsu's `m_currentFeverChainAmount`, which Legacy starts at 5 whatever the
/// Rule Set.
const FEVER_CHAIN_START: i32 = 5;

impl Match {
    /// Legacy Rule `spectate-snapshot-format`: the `spectate|` snapshot of
    /// Seat `seat`, which a player sends a peer that joins the Room
    /// (`Game::sendUpdate`). Its text, through
    /// [`GameMessage::Spectate`](crate::message::GameMessage::Spectate), is
    /// Legacy's byte for byte: 15 fields, the normal garbage queue but no
    /// fever one, although Legacy's reader expects 16 (`Player::getUpdate`
    /// reads the predicted chain as the fever garbage queue, the all clear
    /// flag as the predicted chain, and leaves the all clear unset). A board
    /// is one digit per cell from the bottom row up (0 empty, colour + 1,
    /// 6 nuisance) with trailing empty cells trimmed, except that an empty
    /// board keeps all 90. `None` when there is no such Seat.
    pub fn snapshot(&self, seat: usize) -> Option<SpectateState> {
        let s = self.seats.get(seat)?;
        Some(SpectateState {
            phase: legacy_phase(s.phase),
            field: field_string(&s.field),
            fever_mode: 0,
            fever_field: field_string(&Field::new()),
            fever_count: 0,
            seed: self.setup.seed as i32,
            fever_rng_called: 0,
            turns: s.turns as i32,
            colors: i32::from(s.colors),
            margin_timer: s.margin_timer,
            chain: s.chain as i32,
            current_fever_chain: FEVER_CHAIN_START,
            normal_garbage_queue: s.garbage.gq,
            predicted_chain: s.predicted_chain as i32,
            all_clear: i32::from(s.all_clear),
        })
    }
}

/// `Field::getFieldString`. Its trim looks for the last non-zero digit and
/// keeps everything when it finds none.
fn field_string(field: &Field) -> String {
    let mut out = String::with_capacity(BOARD_WIDTH * BOARD_HEIGHT);
    for y in 0..BOARD_HEIGHT as i32 {
        for x in 0..BOARD_WIDTH as i32 {
            out.push(match field.get(x, y).map(|p| p.kind) {
                None => '0',
                Some(PuyoKind::Color(c)) => char::from(b'1' + c as u8),
                Some(PuyoKind::Nuisance) => '6',
            });
        }
    }
    let kept = out.trim_end_matches('0').len();
    if kept > 0 {
        out.truncate(kept);
    }
    out
}

/// Legacy's number for a Phase (`RuleSet.h`).
fn legacy_phase(p: Phase) -> i32 {
    match p {
        Phase::PickColors => -2,
        Phase::Idle => -1,
        Phase::GetReady => 0,
        Phase::Prepare => 1,
        Phase::Move => 10,
        Phase::CreatePuyo => 20,
        Phase::DropPuyo => 21,
        Phase::FallPuyo => 22,
        Phase::SearchChain => 30,
        Phase::DestroyPuyo => 32,
        Phase::Garbage => 33,
        Phase::CheckAllClear => 40,
        Phase::DropGarbage => 41,
        Phase::FallGarbage => 42,
        Phase::CheckLoser => 43,
        Phase::WaitGarbage => 45,
        Phase::WaitConfirmGarbage => 46,
        Phase::LoseDrop => 60,
        Phase::WinIdle => 61,
        Phase::WaitLose => 62,
    }
}
