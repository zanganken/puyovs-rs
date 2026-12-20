//! The Fever Rule Sets' own parts: the fever gauge (`Puyolib/FeverCounter.cpp`)
//! and the fever chains a Seat drops (`Puyolib/DropPattern.cpp`).

use super::tables::FEVER_CHAINS;

/// Fever time at the start and after each fever, in Ticks (15 seconds).
pub(crate) const FEVER_SECONDS: i32 = 15 * 60;
/// Fever time never goes past this, in seconds (`m_maxSeconds`), but in
/// offline Endless Fever.
pub(crate) const MAX_SECONDS: i32 = 30;
/// Offline Endless Fever's fever time at the start, in Ticks.
pub(crate) const TIMED_SECONDS: i32 = 60 * 60;
/// Endless Fever VS's fever time, which never runs down, in Ticks.
pub(crate) const ENDLESS_SECONDS: i32 = 99 * 60;
/// A full gauge.
pub(crate) const FULL: i32 = 7;

/// `FeverCounter`: how many offsets the Seat has made towards its next
/// fever, and its fever time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FeverGauge {
    /// `m_realCount`: what offsets have earned.
    pub(crate) count: i32,
    /// `m_count`: what the gauge shows, which is what starts a fever.
    shown: i32,
    /// Ticks since `shown` fell behind `count`.
    update_timer: i32,
    /// `m_seconds`: fever time left, in Ticks.
    pub(crate) seconds: i32,
    /// `m_endless`: fever time never runs down (Endless Fever VS).
    pub(crate) endless: bool,
    /// `m_maxSeconds`: the most fever time it holds, in seconds.
    pub(crate) max_seconds: i32,
}

impl FeverGauge {
    pub(crate) fn new(count: i32) -> Self {
        Self {
            count,
            shown: count,
            update_timer: 0,
            seconds: FEVER_SECONDS,
            endless: false,
            max_seconds: MAX_SECONDS,
        }
    }

    /// `setCount`: both counts at once.
    pub(crate) fn set_count(&mut self, count: i32) {
        self.count = count;
        self.shown = count;
    }

    /// `addFeverCount`: one more offset, up to a full gauge.
    pub(crate) fn add_count(&mut self) {
        if self.count != FULL {
            self.count += 1;
        }
    }

    /// Legacy Rule `fever-gauge-delay`: the gauge shows a new count 45
    /// Ticks after it was earned, and only a shown full gauge starts the
    /// fever (`FeverCounter::update`).
    pub(crate) fn update(&mut self) {
        if self.shown != self.count {
            self.update_timer += 1;
            if self.update_timer > 44 {
                self.shown = self.count;
                self.update_timer = 0;
            }
        }
    }

    /// `fullGauge`.
    pub(crate) fn full(&self) -> bool {
        self.shown == FULL
    }

    /// `addTime`, capped at `m_maxSeconds`.
    pub(crate) fn add_time(&mut self, ticks: i32) {
        self.seconds = (self.seconds + ticks).min(self.max_seconds * 60);
    }

    /// Below the `m_maxSeconds` cap.
    pub(crate) fn below_max(&self) -> bool {
        self.seconds < self.max_seconds * 60
    }

    /// Below 30 seconds: some of Legacy's time bonuses check this fixed
    /// figure rather than `m_maxSeconds`.
    pub(crate) fn below_thirty(&self) -> bool {
        self.seconds < MAX_SECONDS * 60
    }

    /// `m_count`: what the gauge shows.
    pub(crate) fn shown(&self) -> i32 {
        self.shown
    }
}

/// `getFeverChain`: fever chain `kind` for `colors` colours and `chain`
/// links, with every colour turned by `offset`, as a `dropField` string.
///
/// Legacy Rule `fever-chains`: the 468 chains are Legacy's own, as
/// generated `const`s ([`FEVER_CHAINS`]). A length outside 3-15 gives the
/// 15-link chain: an all clear's 2 extra links can take the first chain
/// of a fever to 16 or 17 when the last fever ended at 14 or 15 (the
/// length carries over from fever to fever). Colours outside 3-5 give 4,
/// and a type past 11 type 11, which no Seat reaches.
pub(crate) fn fever_chain(kind: u32, colors: u8, chain: i32, offset: u32) -> String {
    let colors = if (3..=5).contains(&colors) { colors } else { 4 };
    let chain = if (3..=15).contains(&chain) { chain } else { 15 };
    let kind = kind.min(11) as usize;
    FEVER_CHAINS[kind][usize::from(colors - 3)][(chain - 3) as usize]
        .bytes()
        .map(|d| match d {
            b'0' => '0',
            d => {
                let n = (u32::from(d - b'0') + offset) % u32::from(colors) + 1;
                char::from(b'0' + n as u8)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fever_chain_past_15_links_is_the_15_link_one() {
        for links in [16, 17, 2] {
            assert_eq!(fever_chain(3, 4, links, 1), fever_chain(3, 4, 15, 1));
        }
        assert_ne!(fever_chain(3, 4, 14, 1), fever_chain(3, 4, 15, 1));
    }
}
