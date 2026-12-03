//! Passive raw PA2 measurements, before any decimation, DC removal or software gain.
//! A rail hit describes an ADC code, not RF strength, wanted-signal clipping or BER.

use crate::audio::{ADC_HZ, BLOCK_IN};
use crate::freq::Freq10;

const HALF_MS: u32 = BLOCK_IN as u32 * 1000 / ADC_HZ;
const WINDOW_SAMPLES: u32 = ADC_HZ; // one second of actually consumed samples
const MAX_HALF_GAP_MS: u32 = 3 * HALF_MS;

/// Last complete window. Counts belong to this window, not boot totals.
/// `freq == 0` means global/unknown: not every half had the same valid pager route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawAdc {
    pub samples: u32,
    pub low: u32,
    pub high: u32,
    /// Uptime at consumption of the final DMA half, not a UTC acquisition timestamp.
    pub at_ms: u32,
    /// Wall span including the first 8 ms half; may exceed the sampled duration.
    pub span_ms: u32,
    pub freq: Freq10,
    pub min: u16,
    pub max: u16,
    pub mean: u16,
    pub available: bool,
    /// Present capture state, refreshed at readback; the window itself is historical.
    pub capture_on: bool,
}

impl RawAdc {
    pub const EMPTY: Self = Self { samples: 0, low: 0, high: 0, at_ms: 0, span_ms: 0, freq: 0,
        min: 0, max: 0, mean: 0, available: false, capture_on: false };

    pub fn fresh(self, now: u32) -> bool {
        self.available && self.capture_on && self.samples != 0 && now.wrapping_sub(self.at_ms) <= 2000
    }
}

/// Stack-local summary of one consumed DMA half; no samples or payloads are retained.
pub struct Block {
    samples: u16,
    low: u16,
    high: u16,
    min: u16,
    max: u16,
    sum: u32,
}

impl Block {
    pub const fn new() -> Self { Self { samples: 0, low: 0, high: 0, min: u16::MAX, max: 0, sum: 0 } }

    /// Exactly one call per raw sample loaded for the decoder (at most BLOCK_IN).
    #[inline]
    pub fn push(&mut self, sample: u16) {
        debug_assert!((self.samples as usize) < BLOCK_IN);
        self.samples += 1;
        self.low += (sample <= crate::rxlevel::RAIL) as u16;
        self.high += (sample >= 4095 - crate::rxlevel::RAIL) as u16;
        self.min = self.min.min(sample);
        self.max = self.max.max(sample);
        self.sum += sample as u32;
    }

    pub fn rails(&self) -> u32 { self.low as u32 + self.high as u32 }
}

/// Partial window. A route generation, missed-half count or long scheduling gap change
/// discards the partial window. Its first new half has unknown route attribution.
pub struct Window {
    raw: RawAdc,
    sum: u32,
    first_at: u32,
    last_at: u32,
    generation: u32,
    lost: u32,
}

impl Window {
    pub const fn new() -> Self {
        Self { raw: RawAdc::EMPTY, sum: 0, first_at: 0, last_at: 0, generation: 0, lost: 0 }
    }

    /// `freq` is Some only when the existing pager admission guard accepted this half.
    /// Generation and lost-half totals are snapshots from that same admission decision.
    #[inline(never)]
    pub fn observe(&mut self, block: Block, now: u32, freq: Option<Freq10>, generation: u32, lost: u32) -> Option<RawAdc> {
        debug_assert_eq!(block.samples as usize, BLOCK_IN);
        let interrupted = now.wrapping_sub(self.last_at) > MAX_HALF_GAP_MS
            || generation != self.generation || lost != self.lost;
        if interrupted { self.raw.samples = 0; }
        if self.raw.samples == 0 {
            self.raw = RawAdc::EMPTY;
            self.raw.available = true;
            self.raw.capture_on = true;
            self.raw.min = u16::MAX;
            self.raw.freq = if interrupted { 0 } else { freq.unwrap_or(0) };
            self.first_at = now;
            self.sum = 0;
        }
        self.last_at = now;
        self.generation = generation;
        self.lost = lost;
        if freq != Some(self.raw.freq) { self.raw.freq = 0; }
        self.raw.samples += block.samples as u32;
        self.raw.low += block.low as u32;
        self.raw.high += block.high as u32;
        self.raw.min = self.raw.min.min(block.min);
        self.raw.max = self.raw.max.max(block.max);
        self.sum += block.sum; // <= 48,000 * u16::MAX, fits u32 even for invalid ADC codes
        if self.raw.samples < WINDOW_SAMPLES { return None; }
        self.raw.mean = (self.sum / self.raw.samples) as u16;
        self.raw.at_ms = now;
        self.raw.span_ms = now.wrapping_sub(self.first_at) + HALF_MS;
        let complete = self.raw;
        self.raw.samples = 0;
        Some(complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(sample: u16) -> Block {
        let mut b = Block::new();
        for _ in 0..BLOCK_IN { b.push(sample); }
        b
    }

    fn fill(w: &mut Window, now: &mut u32, freq: Option<Freq10>, generation: u32, lost: u32, sample: u16) -> RawAdc {
        loop {
            *now = now.wrapping_add(HALF_MS);
            if let Some(r) = w.observe(block(sample), *now, freq, generation, lost) { return r; }
        }
    }

    #[test]
    fn exact_denominator_and_both_rail_boundaries_precede_any_gain() {
        let mut w = Window::new();
        let mut now = 0;
        let mut result = None;
        for _ in 0..125 {
            let mut b = Block::new();
            for _ in 0..BLOCK_IN / 6 { for s in [0, 4, 5, 4090, 4091, 4095] { b.push(s); } }
            assert_eq!(b.rails(), 256);
            now += HALF_MS;
            result = w.observe(b, now, Some(15_302_500), 0, 0);
        }
        let r = result.unwrap();
        assert_eq!((r.samples, r.low, r.high), (48000, 16000, 16000));
        assert_eq!((r.min, r.max, r.mean), (0, 4095, 2047));
        assert_eq!((r.at_ms, r.span_ms, r.freq), (1000, 1000, 15_302_500));
        assert!(r.fresh(2999));
        assert!(!r.fresh(3001));
    }

    #[test]
    fn missed_halves_route_changes_and_long_gaps_discard_partial_windows() {
        for change in 0..3 {
            let mut w = Window::new();
            let mut now = 8;
            assert!(w.observe(block(0), now, Some(1), 0, 0).is_none());
            let (generation, lost) = match change { 0 => (1, 0), 1 => (0, 1), _ => { now += 100; (0, 0) } };
            let r = fill(&mut w, &mut now, Some(2), generation, lost, 2048);
            assert_eq!((r.samples, r.low, r.high, r.mean, r.freq), (48000, 0, 0, 2048, 0));
            assert_eq!(r.span_ms, 1000, "unobserved gaps never enter the new denominator");
            let next = fill(&mut w, &mut now, Some(2), generation, lost, 2048);
            assert_eq!(next.freq, 2, "a later complete admitted window regains attribution");
        }
    }

    #[test]
    fn unknown_or_mixed_route_never_inherits_a_pager_frequency() {
        for route in [None, Some(2)] {
            let mut w = Window::new();
            let mut now = 8;
            w.observe(block(2048), now, Some(1), 0, 0);
            let r = fill(&mut w, &mut now, route, 0, 0, 2048);
            assert_eq!(r.freq, 0);
        }
    }

    #[test]
    fn uptime_wrap_inactive_and_out_of_range_codes_are_truthful() {
        let mut w = Window::new();
        let mut now = u32::MAX - 503;
        let mut r = fill(&mut w, &mut now, None, u32::MAX, u32::MAX, u16::MAX);
        assert_eq!((r.samples, r.high, r.min, r.max, r.mean, r.span_ms), (48000, 48000, 65535, 65535, 65535, 1000));
        assert!(r.fresh(now.wrapping_add(1)));
        r.capture_on = false;
        assert!(!r.fresh(now));
        assert!(!RawAdc::EMPTY.fresh(0));
        assert!(core::mem::size_of::<RawAdc>() <= 32);
        assert!(core::mem::size_of::<Window>() <= 52);
        assert!(core::mem::size_of::<Block>() <= 16);
    }
}
