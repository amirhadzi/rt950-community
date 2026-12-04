//! Private RF/playback diagnostics. All updates are bounded RAM operations.
//! See docs/c4fm-speech-probe.md for the stable memory-read layout.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[path = "output.rs"]
pub mod output;

pub const WORDS: usize = 34;
const ACTIVE: u32 = 1;
const WORKING: u32 = 2;
const RF: u32 = 4;

#[repr(C)]
pub struct Block { words: [AtomicU32; WORDS] }

#[unsafe(no_mangle)]
pub static RT950_C4FM_PROBE: Block = Block::new();

impl Block {
    const fn new() -> Self {
        let mut words = [const { AtomicU32::new(0) }; WORDS];
        words[0] = AtomicU32::new(0x4356_5031);
        words[1] = AtomicU32::new(3);
        words[2] = AtomicU32::new((WORDS * 4) as u32);
        words[28] = AtomicU32::new(u32::MAX);
        Self { words }
    }
    fn get(&self, at: usize) -> u32 { self.words[at].load(Relaxed) }
    fn set(&self, at: usize, value: u32) { self.words[at].store(value, Relaxed); }
    // Only DSP writes this block. Atomics permit independent terminal reads;
    // multiword reads become coherent after the test stops, not during playback.
    fn add(&self, at: usize, value: u32) { self.set(at, self.get(at).saturating_add(value)); }
    fn max(&self, at: usize, value: u32) { self.set(at, self.get(at).max(value)); }
    fn active(&self) -> bool { self.get(3) & ACTIVE != 0 }
    pub(super) fn injected(&self) -> bool { self.get(3) & (ACTIVE | RF) == ACTIVE }
    pub(super) fn rf_active(&self) -> bool { self.get(3) & (ACTIVE | RF) == (ACTIVE | RF) }

    pub fn frozen_word(&self, at: usize) -> Option<u32> {
        if self.active() { None } else { self.words.get(at).map(|word| word.load(Relaxed)) }
    }

    pub fn start(&self) { self.begin(3, ACTIVE); }
    /// One RF route claim, not one burst. Internal gaps never restart this block.
    pub(super) fn rf_start(&self) { self.begin(4, ACTIVE | RF); }
    fn begin(&self, version: u32, flags: u32) {
        self.set(3, 0);
        for word in &self.words[3..] { word.store(0, Relaxed); }
        self.set(1, version);
        self.set(28, u32::MAX); // no pre-codec observation yet
        if version == 3 { output::RT950_C4FM_OUTPUT.reset(); }
        self.set(3, flags);
    }
    pub fn wake(&self) { if self.active() { self.add(23, 1); } }

    /// Independent maxima, not one matched wake. Called outside interrupt masks.
    pub fn receive_parts(&self, wake_us: u32, before_modem_us: u32, modem_us: u32) {
        if !self.active() { return; }
        self.max(30, wake_us);
        self.max(31, before_modem_us);
        self.max(32, modem_us);
    }
    /// Elapsed time just before synthesis. Does not change any time limit.
    pub fn pre_codec(&self, elapsed_us: u32) {
        if !self.active() { return; }
        self.set(28, self.get(28).min(elapsed_us));
        self.max(29, elapsed_us);
        self.add(33, 1);
    }

    /// Timer ticks must come from the sleeping-core-safe 2000 Hz time driver.
    /// Groups are every five accepted test units, matching `voice-test batch`.
    pub fn input(&self, ticks: u32) {
        if !self.injected() { return; }
        let count = self.get(4);
        if count == u32::MAX { return; }
        if count.is_multiple_of(5) {
            if count != 0 { self.max(5, ticks.wrapping_sub(self.get(26))); }
            self.set(26, ticks);
        } else { self.max(6, ticks.wrapping_sub(self.get(25))); }
        self.set(25, ticks);
        self.add(4, 1);
    }
    /// RF clock counts observed 24 kHz input; callbacks have block resolution.
    pub(super) fn rf_samples(&self, count: u32) {
        if self.rf_active() { self.set(26, self.get(26).wrapping_add(count)); }
    }
    pub(super) fn rf_arrival(&self) {
        if !self.rf_active() { return; }
        let now = self.get(26);
        if self.get(4) != 0 {
            let gap = now.wrapping_sub(self.get(25));
            self.max(5, gap);
            if gap > 3_600 { self.add(6, 1); }
        }
        self.set(25, now);
    }
    /// Called only after admission, so padding failures share word4's denominator.
    pub(super) fn rf_input(&self, bad_padding: bool) {
        if self.rf_active() { self.add(4, 1); if bad_padding { self.add(13, 1); } }
    }
    pub(super) fn rf_publish(&self, decoded: bool) {
        if self.rf_active() { self.add(if decoded { 11 } else { 12 }, 1); }
    }
    pub fn defer(&self, pending: bool) {
        if self.active() { self.add(if pending { 10 } else { 9 }, 1); }
    }
    pub fn stage(&self, pending_before: bool, elapsed_us: u32, complete: bool) {
        if !self.active() { return; }
        self.max(if pending_before { 8 } else { 7 }, elapsed_us);
        if !pending_before {
            self.set(24, self.get(23));
            self.set(3, self.get(3) | WORKING);
        }
        if complete {
            let wakes = self.get(23).saturating_sub(self.get(24)).saturating_add(1);
            if self.get(3) & RF == 0 {
                self.add(10 + wakes.clamp(1, 4) as usize, 1);
                self.max(27, wakes);
            }
            self.set(3, self.get(3) & !WORKING);
        }
    }
    /// Snapshot: queued[3:0], pending[4], held[5], ended[6], test[7],
    /// remaining PCM samples[17:8]. Stored bits[31:18] add accepted input count
    /// at discard, saturated at16383. Reasons:1 underflow,2 route/claim stop,
    /// RF-only3 arrival gap,4 nonvoice,5 congestion,6 internal Voice reset.
    pub fn discard(&self, snapshot: u32, reason: u32) {
        if !self.active() { return; }
        let rf = self.get(3) & RF;
        let pending = snapshot & 16 != 0;
        self.add(19, snapshot & 15);
        if snapshot & 32 != 0 { self.add(20, 1); }
        if pending {
            self.add(15, 1);
            if rf == 0 && self.get(3) & WORKING != 0 {
                self.add(16, self.get(23).saturating_sub(self.get(24)).saturating_add(1));
            }
        }
        if rf != 0 {
            self.add(16, (snapshot >> 8) & 1023);
            if reason != 1 { self.add(27, 1); }
            if reason == 4 { self.add(14, 1); }
        }
        if reason == 1 {
            if snapshot & 63 == 0 { self.add(17, 1); }
            if pending { self.add(18, 1); }
        }
        // A later empty tail/stop must not erase the last loss snapshot.
        if snapshot & 0x0003_ff3f != 0 {
            self.set(21, reason);
            self.set(22, snapshot | (self.get(4).min(0x3fff) << 18));
        }
        self.set(3, rf | if reason == 2 { 0 } else { ACTIVE });
    }
}

const _: () = assert!(core::mem::size_of::<Block>() == 136);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rf_first_arrival_wrap_and_threshold_have_sample_clock_semantics() {
        let p = Block::new(); p.rf_start();
        p.rf_samples(u32::MAX - 99); p.rf_arrival();
        assert_eq!((p.get(5), p.get(6)), (0, 0));
        for _ in 0..5 { p.rf_input(false); }
        p.rf_samples(3_600); p.rf_arrival();
        assert_eq!((p.get(5), p.get(6), p.get(25)), (3_600, 0, 3_500));
        for _ in 0..5 { p.rf_input(true); }
        p.rf_samples(3_601); p.rf_arrival();
        assert_eq!((p.get(4), p.get(5), p.get(6), p.get(13)), (10, 3_601, 1, 5));
        assert_eq!(p.get(25), p.get(26));
        p.input(42); // the injected-unit hook cannot alter RF counters
        assert_eq!(p.get(4), 10);
        assert!(!p.injected());
    }

    #[test]
    fn rf_discards_account_pending_queued_held_and_published_pcm_separately() {
        let p = Block::new(); p.rf_start();
        for _ in 0..5 { p.rf_input(false); }
        p.rf_publish(true); p.rf_publish(false);
        p.wake(); p.stage(false, 100, false); p.defer(false); p.defer(true);
        p.discard(2 | 16 | (320 << 8), 3);
        assert_eq!((p.get(3), p.get(15), p.get(19), p.get(16), p.get(27)), (5, 1, 2, 320, 1));
        assert_eq!(p.get(4), p.get(11) + p.get(12) + p.get(15) + p.get(19) + p.get(20));
        p.rf_input(false); p.wake(); p.stage(false, 90, true);
        // Completion histogram is test-only; RF counts publication, not readiness.
        assert_eq!((p.get(11), p.get(12), p.get(13), p.get(14)), (1, 1, 0, 0));
        p.discard(32, 4);
        assert_eq!((p.get(20), p.get(14), p.get(27)), (1, 1, 2));
        p.discard(0, 6); p.discard(0, 1);
        assert_eq!((p.get(17), p.get(18), p.get(21)), (1, 0, 4));
        assert_eq!((p.get(9), p.get(10)), (1, 1));
        p.discard(0, 2);
        assert_eq!(p.get(3), RF);
        assert_eq!(p.get(4), p.get(11) + p.get(12) + p.get(15) + p.get(19) + p.get(20));
        let frozen: [u32; WORDS] = core::array::from_fn(|i| p.get(i));
        p.rf_samples(42); p.rf_arrival(); p.rf_input(true); p.rf_publish(true);
        p.wake(); p.defer(true); p.stage(false, 1, true); p.discard(16, 6);
        assert_eq!(frozen, core::array::from_fn(|i| p.get(i)));
    }

    #[test]
    fn rf_shortages_and_route_handoffs_do_not_mix_injected_schema() {
        let p = Block::new(); p.rf_start(); p.rf_input(false);
        p.stage(false, 123, false); p.discard(16, 1);
        assert_eq!((p.get(15), p.get(16), p.get(17), p.get(18)), (1, 0, 0, 1));
        assert!(p.frozen_word(0).is_none());
        p.start();
        assert_eq!((p.get(1), p.get(3)), (3, ACTIVE));
        p.rf_samples(100); p.rf_arrival(); p.rf_input(true); p.rf_publish(false);
        assert_eq!((p.get(4), p.get(11), p.get(12), p.get(26)), (0, 0, 0, 0));
        p.input(100); p.wake(); p.stage(false, 12, true);
        assert_eq!((p.get(4), p.get(11)), (1, 1));
        p.discard(128, 2); assert_eq!(p.get(3), 0);
        p.rf_start();
        assert_eq!((p.get(1), p.get(2), p.get(3), p.get(4), p.get(11)), (4, 136, 5, 0, 0));
        p.set(13, u32::MAX); p.rf_input(true); assert_eq!(p.get(13), u32::MAX);
        p.discard(0, 2); assert_eq!(p.frozen_word(3), Some(4));
    }
    #[test]
    fn arrival_groups_use_wall_ticks_and_wrap_without_counting_intraburst_as_gap() {
        let p = Block::new(); p.start();
        for tick in [u32::MAX-99, u32::MAX-98, u32::MAX-98, u32::MAX-97, u32::MAX-97] { p.input(tick); }
        for tick in [100, 100, 101, 103, 104] { p.input(tick); }
        assert_eq!((p.get(4), p.get(5), p.get(6)), (10, 200, 2));
    }
    #[test]
    fn histogram_and_deferrals_include_every_adc_wake() {
        let p = Block::new(); p.start();
        for wakes in [1, 2, 3, 6] {
            p.wake(); p.stage(false, 900, wakes == 1);
            for at in 1..wakes {
                p.wake(); p.defer(true); p.stage(true, 170, at == wakes-1);
            }
        }
        p.defer(false);
        assert_eq!([p.get(11),p.get(12),p.get(13),p.get(14)], [1;4]);
        assert_eq!((p.get(7),p.get(8),p.get(9),p.get(10),p.get(27)), (900,170,1,8,6));
        assert_eq!(p.get(3), ACTIVE);
    }
    #[test]
    fn discard_is_captured_before_clear_and_aborted_work_is_not_a_completion() {
        let p = Block::new(); p.start(); p.wake(); p.stage(false, 100, false);
        p.wake(); p.wake();
        let snapshot = 4 | 16 | 128 | (63 << 8);
        p.discard(snapshot, 1);
        assert_eq!((p.get(15),p.get(16),p.get(18),p.get(19)), (1,3,1,4));
        assert_eq!(p.get(22), snapshot);
        assert_eq!(p.get(11)+p.get(12)+p.get(13)+p.get(14), 0);
        assert_eq!(p.get(3), ACTIVE);
        p.discard(128, 1); assert_eq!(p.get(17), 1); // empty finite-test tail
        assert_eq!(p.get(22), snapshot); // an empty tail preserves useful loss evidence
        p.discard(32 | 128, 2); assert_eq!(p.get(20), 1); assert_eq!(p.get(3), 0);
        let count = p.get(23); p.wake(); p.input(42); assert_eq!(p.get(23), count);
    }
    #[test]
    fn start_clears_only_measurements_and_counters_saturate() {
        let p = Block::new(); p.start(); p.set(9, u32::MAX); p.defer(false);
        assert_eq!(p.get(9), u32::MAX);
        p.set(19, u32::MAX-1); p.discard(7 | 128, 1); assert_eq!(p.get(19), u32::MAX);
        assert!(p.frozen_word(0).is_none());
        p.discard(128, 2); assert_eq!(p.frozen_word(0), Some(0x43565031));
        assert!(p.frozen_word(WORDS).is_none());
        p.start(); assert_eq!((p.get(0),p.get(1),p.get(2),p.get(3)), (0x43565031,3,136,1));
        for at in 4..WORDS { assert_eq!(p.get(at), if at == 28 { u32::MAX } else { 0 }); }
    }

    #[test]
    fn receive_costs_are_frozen_reset_and_keep_independent_maxima() {
        let p = Block::new(); p.start();
        p.receive_parts(17, 900, 1800);
        assert_eq!((p.get(28), p.get(29), p.get(33)), (u32::MAX, 0, 0));
        p.pre_codec(2720);
        p.receive_parts(9, 1000, 1600); p.pre_codec(2610);
        assert_eq!((p.get(28), p.get(29), p.get(33)), (2610, 2720, 2));
        assert_eq!((p.get(30), p.get(31), p.get(32)), (17, 1000, 1800));
        p.set(33, u32::MAX); p.pre_codec(2700); assert_eq!(p.get(33), u32::MAX);
        p.discard(128, 2);
        p.receive_parts(99, 9900, 9900); p.pre_codec(0);
        assert_eq!((p.get(28), p.get(29), p.get(33)), (2610, 2720, u32::MAX));
        assert_eq!((p.get(30), p.get(31), p.get(32)), (17, 1000, 1800));
        p.start();
        assert_eq!((p.get(28), p.get(29), p.get(33)), (u32::MAX, 0, 0));
        assert_eq!((p.get(30), p.get(31), p.get(32)), (0, 0, 0));
        p.pre_codec(0); assert_eq!((p.get(28), p.get(29), p.get(33)), (0, 0, 1));
    }

    #[test]
    fn discard_position_survives_later_input_and_empty_tail_without_changing_accounting() {
        let p = Block::new(); p.start();
        for tick in 0..20 { p.input(tick); }
        p.wake(); p.stage(false, 100, false); p.wake();
        let snapshot = 6 | 16 | 128 | (31 << 8);
        p.discard(snapshot, 1);
        let saved = snapshot | (20 << 18);
        assert_eq!(p.get(22), saved);
        assert_eq!((p.get(4), p.get(15), p.get(16), p.get(18), p.get(19)), (20,1,2,1,6));
        assert_eq!((p.get(22) >> 18) - (p.get(22) & 15), 14); // one-based pending input
        for tick in 20..30 { p.input(tick); }
        p.discard(128, 1); p.discard(128, 2);
        assert_eq!(p.get(22), saved);
        assert_eq!((p.get(4), p.get(15), p.get(17), p.get(19)), (30,1,1,6));
        assert_eq!(p.frozen_word(22), Some(saved));
        p.start(); assert_eq!(p.get(22), 0);
    }

    #[test]
    fn discard_position_saturates_without_wrapping_into_another_input() {
        let p = Block::new(); p.start();
        for count in [0x3ffe, 0x3fff, 0x4000, u32::MAX] {
            p.set(4, count); p.discard(16 | 128, 1);
            assert_eq!(p.get(22) >> 18, count.min(0x3fff));
            assert_eq!(p.get(22) & 0x3ffff, 16 | 128);
        }
    }
}
