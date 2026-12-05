//! Measured output of an explicit injected speech test. No hardware access here.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const WORDS: usize = 10;
const MAGIC: u32 = 0x4356_4f31; // CVO1
const HEADER: u32 = ((WORDS as u32 * 4) << 16) | 1; // bytes:version

/// Three pin output latches, followed by DAC/timer/DMA enable observations.
pub const PB8: u32 = 1;
pub const PE4: u32 = 2;
pub const PC12: u32 = 4;
pub const DAC_ON: u32 = 8;
pub const BUFFER_ON: u32 = 16;
pub const DAC_DMA: u32 = 32;
pub const TIMER_ON: u32 = 64;
pub const DMA_ON: u32 = 128;

#[repr(C)]
pub struct Output { words: [AtomicU32; WORDS] }

#[unsafe(no_mangle)]
pub static RT950_C4FM_OUTPUT: Output = Output::new();

impl Output {
    const fn new() -> Self {
        let mut words = [const { AtomicU32::new(0) }; WORDS];
        words[0] = AtomicU32::new(MAGIC);
        words[1] = AtomicU32::new(HEADER);
        Self { words }
    }
    fn get(&self, at: usize) -> u32 { self.words[at].load(Relaxed) }
    fn set(&self, at: usize, value: u32) { self.words[at].store(value, Relaxed); }
    fn add(&self, at: usize, value: u32) { self.set(at, self.get(at).saturating_add(value)); }

    // DSP owns peak, starts and observations. Only the DAC ISR increments word5.
    // Firmware stops RX DMA, disables its IRQ and clears flags before test_start;
    // it therefore cannot race this reset with an old test's interrupt update.
    pub(super) fn reset(&self) {
        for word in &self.words[2..] { word.store(0, Relaxed); }
    }
    pub fn enabled(&self) -> bool { super::RT950_C4FM_PROBE.injected() }
    pub fn frozen_word(&self, at: usize) -> Option<u32> {
        if self.enabled() { None } else { self.words.get(at).map(|word| word.load(Relaxed)) }
    }
    /// Actual codec i16 PCM, before firmware attenuation, not a status inference.
    #[inline(never)]
    pub fn pcm(&self, samples: &[i16; 160]) {
        if self.enabled() { self.measure_pcm(samples); }
    }
    fn measure_pcm(&self, samples: &[i16; 160]) {
        let peak = samples.iter().map(|s| u32::from(s.unsigned_abs())).max().unwrap_or(0);
        self.set(2, self.get(2).max(peak));
    }
    /// One real new start or refusal. An already-running idempotent call is neither.
    pub fn start_result(&self, started: bool) {
        if self.enabled() { self.add(if started { 3 } else { 4 }, 1); }
    }
    /// Observed half/full flags, not reconstructed laps or service-call counts.
    /// Repeated wraps before an ISR can overwrite flags and cannot be recovered.
    pub fn dma_flags(&self, flags: u32) {
        if self.enabled() { self.add(5, flags); }
    }
    pub fn observe(&self, flags: u32) {
        if self.enabled() { self.measure_flags(flags); }
    }
    fn measure_flags(&self, flags: u32) {
        self.set(6, self.get(6) | flags);
        self.set(7, if self.get(9) == 0 { flags } else { self.get(7) & flags });
        self.set(8, flags);
        self.add(9, 1);
    }
}

const _: () = assert!(core::mem::size_of::<Output>() == 40);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_pcm_peak_handles_silence_negative_full_scale_and_reset() {
        let p = Output::new();
        p.measure_pcm(&[0; 160]); assert_eq!(p.get(2), 0);
        let mut pcm = [0; 160]; pcm[159] = -32768;
        p.measure_pcm(&pcm); assert_eq!(p.get(2), 32768);
        p.measure_pcm(&[100; 160]); assert_eq!(p.get(2), 32768);
        p.reset(); assert_eq!(p.get(2), 0);
        assert_eq!((p.get(0), p.get(1)), (MAGIC, 40 << 16 | 1));
    }
    #[test]
    fn pin_observations_keep_or_and_last_distinct() {
        let p = Output::new();
        p.measure_flags(DAC_ON | BUFFER_ON);
        p.measure_flags(DAC_ON | PB8 | PE4);
        assert_eq!((p.get(6), p.get(7), p.get(8), p.get(9)),
            (DAC_ON | BUFFER_ON | PB8 | PE4, DAC_ON, DAC_ON | PB8 | PE4, 2));
        p.reset(); p.measure_flags(0);
        assert_eq!((p.get(6), p.get(7), p.get(8), p.get(9)), (0, 0, 0, 1));
        p.set(3, u32::MAX); p.add(3, 1); assert_eq!(p.get(3), u32::MAX);
    }
}
