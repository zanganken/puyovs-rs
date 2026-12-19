//! The Fever Rule Sets' own parts: the fever gauge (`Puyolib/FeverCounter.cpp`)
//! and the fever chains a Seat drops (`Puyolib/DropPattern.cpp`).

use super::tables::FEVER_CHAINS;

/// Fever time at the start and after each fever, in Ticks (15 seconds).
pub(crate) const FEVER_SECONDS: i32 = 15 * 60;
/// Fever time never goes past this, in seconds (`m_maxSeconds`).
const MAX_SECONDS: i32 = 30;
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
}

impl FeverGauge {
    pub(crate) fn new(count: i32) -> Self {
        Self {
            count,
            shown: count,
            update_timer: 0,
            seconds: FEVER_SECONDS,
            endless: false,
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

    /// `addTime`, capped at 30 seconds.
    pub(crate) fn add_time(&mut self, ticks: i32) {
        self.seconds = (self.seconds + ticks).min(MAX_SECONDS * 60);
    }

    /// Below the 30-second cap.
    pub(crate) fn below_max(&self) -> bool {
        self.seconds < MAX_SECONDS * 60
    }
}

/// `getFeverChain`: fever chain `kind` for `colors` colours and `chain`
/// links, with every colour turned by `offset`, as a `dropField` string.
/// Out-of-range values fall back as Legacy's do: 4 colours, 15 links,
/// type 11.
///
/// Legacy Rule `fever-chains`: the 468 chains are Legacy's own, as
/// generated `const`s ([`FEVER_CHAINS`]).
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
