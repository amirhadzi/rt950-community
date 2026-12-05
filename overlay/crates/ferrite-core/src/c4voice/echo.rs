//! The radio's own speech, taken back out of the decoder's input.
//!
//! On this board the speech DAC (PA4) and the receiver audio the decoder samples (PA2) meet at
//! one node ahead of the volume control. Decoded speech therefore arrives at the ADC on top of
//! the C4FM signal, and at a low AF level it is several times larger: the receiver loses
//! frames while the radio talks and recovers when it falls silent.
//!
//! The DAC codes are known exactly, and DAC and ADC run from one clock (one DAC period is six
//! ADC samples, three decoder samples), so the leak is a fixed linear function of the codes.
//! Each of the three decoder samples in a DAC period has its own short filter over the latest
//! codes. Codes that have left that window still matter through the coupling network's and the
//! decimator's slow high-pass tails; four running averages of them stand in for the tail.
//! The filters adapt (normalised LMS), quickly at first and then slowly: the path is hardware
//! and does not move, and the C4FM signal is noise to the adaptation.

/// DAC periods each decoder sample's filter looks back over (1.5 ms at 8 kHz).
const FIR: usize = 12;
/// The tail terms: running averages of the codes that left the window, over 0.5, 2, 8 and 32 ms.
const TAILS: usize = 4;
const DIM: usize = FIR + TAILS;
/// Decoder samples in one DAC period.
pub const PHASES: usize = 3;
/// DAC periods in one capture half.
pub const PERIODS: usize = crate::audio::BLOCK_OUT / PHASES;
const _: () = assert!(crate::audio::BLOCK_OUT.is_multiple_of(PHASES) && crate::audio::BLOCK_IN == 6 * PERIODS);

const STEP_FIRST: f32 = 0.25;
const STEP_LAST: f32 = 0.002;
/// How fast the step falls from first to last, per correction with speech in the window: most of the way in
/// about 1.2 s of speech.
const STEP_DECAY: f32 = 1.0 / 2048.0;
/// Keeps quiet speech from steering the filters on C4FM alone: the window power of codes near 200.
const FLOOR: f32 = DIM as f32 * 200.0 * 200.0;
/// Window power above which the step falls (codes near 24: speech is present).
const ACTIVE: f32 = DIM as f32 * 24.0 * 24.0;
/// Below this step the filters have settled, and are corrected in one DAC period of [`THIN`] only. Correcting
/// is most of the work, and while the codec runs the DSP task has almost none to spare: the first build
/// corrected at every sample, took 1 ms of each 8 ms wake, and the codec fell behind on the radio (three wakes
/// for one unit in five, underflows; runs of 2026-12-05). The step is here after about 1.8 s of speech, the
/// first the radio plays after power-on, and within a tenth of its last value: thinned any sooner, the filters
/// take seconds to lose what the large early steps left in them.
const STEP_SETTLED: f32 = 0.0022;
const THIN: usize = 4;
const _: () = assert!(DIM.is_multiple_of(4));

/// The filters: 272 bytes.
pub struct Echo {
    weights: [[f32; DIM]; PHASES],
    /// What the filters see in this DAC period: the latest codes, newest first, then the tails, each scaled
    /// to sit near a code's level so one step size suits every term.
    window: [f32; DIM],
    step: f32,
    /// Decoder-sample power before and after, over the playback: the readback.
    before: f32,
    after: f32,
}

impl Default for Echo {
    fn default() -> Self {
        Self::new()
    }
}

impl Echo {
    pub const fn new() -> Self {
        Echo { weights: [[0.0; DIM]; PHASES], window: [0.0; DIM], step: STEP_FIRST, before: 0.0, after: 0.0 }
    }

    /// A playback begins: the readback counts from here. The filters stay, and so does the window: a playback
    /// ends on the scheduler's zeros, which leave only the tails in it, and those the pin still carries too.
    pub fn begin(&mut self) {
        (self.before, self.after) = (0.0, 0.0);
    }

    /// One capture half in place, each sample less the leak: `codes` are the codes its DAC periods played
    /// (centred: the 12-bit code less 2048).
    #[inline(never)]
    pub fn block(&mut self, samples: &mut [i16; crate::audio::BLOCK_OUT], codes: &[i16; PERIODS]) {
        let (mut before, mut after) = (self.before, self.after);
        for (at, (period, &code)) in samples.as_chunks_mut::<PHASES>().0.iter_mut().zip(codes).enumerate() {
            // The code leaving the window goes into the tails, each scaled to sit near a code's level.
            let leaving = self.window[FIR - 1];
            let (mut scale, mut rate) = (2.0, 0.25);
            for tail in &mut self.window[FIR..] {
                *tail += (leaving * scale - *tail) * rate;
                scale *= 2.0;
                rate *= 0.25;
            }
            for i in (1..FIR).rev() {
                self.window[i] = self.window[i - 1];
            }
            self.window[0] = code as f32;
            // One normalised LMS step for the three filters in this period, or none.
            let mut gain = 0.0;
            if self.step > STEP_SETTLED || at % THIN == 0 {
                let mut power = FLOOR;
                for &x in &self.window {
                    power += x * x;
                }
                if power > FLOOR + ACTIVE {
                    self.step += (STEP_LAST - self.step) * STEP_DECAY;
                }
                gain = self.step / power;
            }
            for (weights, sample) in self.weights.iter_mut().zip(period) {
                // Four terms a pass: the build optimises for size and would take them one at a time, at half
                // again the cost, and this sum is most of what the canceller costs.
                let mut leak = 0.0;
                for (w, x) in weights.chunks_exact(4).zip(self.window.chunks_exact(4)) {
                    leak += w[0] * x[0];
                    leak += w[1] * x[1];
                    leak += w[2] * x[2];
                    leak += w[3] * x[3];
                }
                let heard = *sample as f32;
                let rest = heard - leak;
                before += heard * heard;
                after += rest * rest;
                // An estimate under one step leaves the sample as it is.
                *sample = (*sample as i32 - leak as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                if gain != 0.0 {
                    let move_by = gain * rest;
                    for (w, &x) in weights.iter_mut().zip(&self.window) {
                        *w += move_by * x;
                    }
                }
            }
        }
        (self.before, self.after) = (before, after);
    }

    /// The readback: of the decoder-sample power in this playback (or the last), what was left after the leak
    /// was taken out, in parts per 10 000 (65 535 at most). With no signal on the air 100 is a leak 20 dB down
    /// and 10 is 30 dB; zero until a playback has been followed.
    pub fn left(&self) -> u32 {
        ((self.after / self.before * 10_000.0) as i32).clamp(0, 0xFFFF) as u32
    }
}

/// The DAC's buffer: a ring of this many codes.
const RING: usize = 2 * crate::audio::BLOCK_DAC;
const _: () = assert!(RING == 256);

/// Which DAC codes each capture half's periods played, and so whether [`Echo`] can run: 136 bytes.
///
/// The DAC's buffer is a ring the speech scheduler refills a half at a time once that half has played, at some
/// point in a wake that depends on the codec's work. A capture half is processed after its last sample, by when
/// codes it needs may be the next refill's. So each half's codes are copied a wake early, in the wake that
/// processes the half before it and ahead of that wake's DAC service: everything the next 8 ms will play is in
/// the ring by then, and nothing written later can change it.
///
/// Where the DAC is comes from the DAC alone: the buffer index it was playing as each capture half ended, read
/// from its own registers in the capture's interrupt (the `mark`). An earlier build counted DAC periods from the
/// moment the firmware started the playback. On the radio a playback restarted after an underflow ran up to four
/// periods ahead of that count (bench runs of 2026-12-05, cause not found), and a period off the filters cancel
/// nothing. The price of asking the DAC is a playback's first capture half, 8 ms at most, which passes as it is.
pub struct Track {
    /// `codes` holds what the half now due played.
    on: bool,
    /// The buffer index the DAC should be found playing as that half ends.
    next: u8,
    /// The readback: how often the DAC was found somewhere else, and how often its timer was put back in step.
    slips: u8,
    locks: u8,
    late: u32,
    codes: [i16; PERIODS],
}

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

impl Track {
    pub const fn new() -> Self {
        Track { on: false, next: 0, slips: 0, locks: 0, late: 0, codes: [0; PERIODS] }
    }

    /// One capture half, in the wake that processes it and before the DAC is serviced there; every capture half.
    ///
    /// `late` is the capture's overrun count. `mark` is the buffer index of the code the receive playback's DAC
    /// was playing as this half ended (`None`: no playback, or it could not be read), and `locked` says its
    /// timer was put back in step with the capture there. `ring(p)` is the DAC buffer's code at index p, centred.
    pub fn half(&mut self, echo: &mut Echo, samples: &mut [i16; crate::audio::BLOCK_OUT], late: u32, mark: Option<usize>, locked: bool, mut ring: impl FnMut(usize) -> i16) {
        // After a lost half the codes in hand are the lost half's.
        let on = self.on && core::mem::replace(&mut self.late, late) == late;
        self.on = mark.is_some();
        self.locks = self.locks.wrapping_add(locked as u8);
        // A playback that stopped in this half played what was in hand up to there, and the pin is at rest after.
        if on && mark.is_none_or(|mark| mark == self.next as usize) {
            echo.block(samples, &self.codes);
        }
        let Some(mark) = mark else {
            return;
        };
        if !on {
            echo.begin();
        } else if mark != self.next as usize {
            self.slips = self.slips.wrapping_add(1);
        }
        self.next = ((mark + PERIODS) % RING) as u8;
        for (i, code) in self.codes.iter_mut().enumerate() {
            *code = ring((mark + i) % RING);
        }
    }

    /// The readback: how often the DAC was found off the count (low byte) and how often its timer was put back
    /// in step (next byte); both wrap at 256.
    pub fn counts(&self) -> u32 {
        self.slips as u32 | (self.locks as u32) << 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Decim;

    /// A voice-like DAC stream: a pitch pulse train through two resonances, with pauses, amplified into clipping
    /// as the firmware's playback gain does.
    fn speech(n: usize) -> std::vec::Vec<i16> {
        let (mut a, mut b, mut out) = ([0.0f32; 2], [0.0f32; 2], std::vec::Vec::new());
        let mut seed = 7u32;
        for i in 0..n {
            let talking = (i / 2400) % 5 != 4; // 0.3 s bursts, one in five silent
            let pitch = 60 + (i / 800) % 30;
            let excite = if talking && i % pitch == 0 { 900.0 } else { 0.0 };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = if talking { ((seed >> 16) as i16 as f32) * 0.004 } else { 0.0 };
            let x = excite + noise;
            let y1 = x + 1.72 * a[0] - 0.81 * a[1];
            a = [y1, a[0]];
            let y2 = x + 0.9 * b[0] - 0.7 * b[1];
            b = [y2, b[0]];
            out.push((((y1 + 0.5 * y2) * 4.0) as i32).clamp(-2048, 2047) as i16);
        }
        out
    }

    /// The leak as the ADC sees it: zero-order hold, a coupling high-pass and low-pass, in ADC counts at 48 kHz.
    fn leak(codes: &[i16], gain: f32, high: f32, low: f32) -> std::vec::Vec<f32> {
        let (mut hp, mut last, mut lp) = (0.0f32, 0.0f32, 0.0f32);
        let (kh, kl) = (1.0 - high / 48_000.0 * 6.2832, low / 48_000.0 * 6.2832);
        let mut out = std::vec::Vec::new();
        for &c in codes {
            for _ in 0..6 {
                let x = c as f32;
                hp = kh * (hp + x - last);
                last = x;
                lp += kl.min(1.0) * (hp - lp);
                out.push(gain * lp);
            }
        }
        out
    }

    /// A four-level data signal at 4800 symbols/s as the ADC sees it, `swing` counts peak to peak.
    fn data(n48: usize, swing: f32) -> std::vec::Vec<f32> {
        let mut seed = 99u32;
        let (mut level, mut smooth, mut out) = (0.0f32, 0.0f32, std::vec::Vec::new());
        for i in 0..n48 {
            if i % 10 == 0 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                level = [-1.0, -1.0 / 3.0, 1.0 / 3.0, 1.0][(seed >> 20) as usize % 4] * swing / 2.0;
            }
            smooth += 0.3 * (level - smooth);
            out.push(smooth);
        }
        out
    }

    fn decimate(adc: impl Iterator<Item = f32>) -> std::vec::Vec<i16> {
        let (mut d, mut out) = (Decim::new(), std::vec::Vec::new());
        for x in adc {
            d.push((1242.0 + x).round().clamp(0.0, 4095.0) as u16, |y| out.push(y));
        }
        out
    }

    fn power(x: impl Iterator<Item = f32>) -> f32 {
        let (mut sum, mut n) = (0.0, 0);
        for v in x {
            sum += v * v;
            n += 1;
        }
        sum / n as f32
    }

    /// Runs the canceller over `seconds` of data plus leak; returns the leak's suppression in dB over the last
    /// two seconds, and the worst departure from the clean data there.
    fn suppression(gain: f32, high: f32, low: f32, swing: f32, seconds: usize) -> f32 {
        let codes = speech(8_000 * seconds);
        let wanted = data(48_000 * seconds, swing);
        let leaked = leak(&codes, gain, high, low);
        let clean = decimate(wanted.iter().copied());
        let mut mixed = decimate(wanted.iter().zip(&leaked).map(|(a, b)| a + b));
        let raw = mixed.clone();
        let mut echo = Echo::new();
        for (half, block) in mixed.chunks_exact_mut(crate::audio::BLOCK_OUT).enumerate() {
            echo.block(block.try_into().unwrap(), codes[half * PERIODS..][..PERIODS].try_into().unwrap());
        }
        let from = clean.len() - 48_000;
        let before = power(raw[from..].iter().zip(&clean[from..]).map(|(a, b)| (a - b) as f32));
        let after = power(mixed[from..].iter().zip(&clean[from..]).map(|(a, b)| (a - b) as f32));
        10.0 * (before / after).log10()
    }

    #[test]
    fn the_leak_is_suppressed_whatever_the_coupling() {
        // the data ten times smaller than full-scale speech, as at a low AF level
        for (gain, high, low) in [(0.28, 160.0, 1500.0), (0.28, 30.0, 8000.0), (0.35, 400.0, 900.0), (0.2, 1.0, 20_000.0)] {
            let db = suppression(gain, high, low, 160.0, 8);
            assert!(db > 27.0, "coupling {gain} {high} {low}: {db} dB");
        }
    }

    #[test]
    fn no_leak_costs_the_signal_almost_nothing() {
        // speech plays but does not reach the ADC: the filters must stay near zero
        let codes = speech(8_000 * 4);
        let clean = decimate(data(48_000 * 4, 160.0).into_iter());
        let mut out = clean.clone();
        let mut echo = Echo::new();
        for (half, block) in out.chunks_exact_mut(crate::audio::BLOCK_OUT).enumerate() {
            echo.block(block.try_into().unwrap(), codes[half * PERIODS..][..PERIODS].try_into().unwrap());
        }
        let from = clean.len() - 24_000;
        let signal = power(clean[from..].iter().map(|&a| a as f32));
        let harm = power(out[from..].iter().zip(&clean[from..]).map(|(a, b)| (a - b) as f32));
        assert!(10.0 * (signal / harm).log10() > 24.0, "{}", 10.0 * (signal / harm).log10());
    }

    #[test]
    fn idle_passes_samples_untouched_and_keeps_what_it_learned() {
        let mut echo = Echo::new();
        let mut block = [1234i16; crate::audio::BLOCK_OUT];
        assert_eq!(echo.left(), 0);
        echo.block(&mut block, &[0; PERIODS]);
        assert!(block.iter().all(|&s| s == 1234));
        assert_eq!(echo.left(), 10_000);
        let loud: [i16; PERIODS] = core::array::from_fn(|m| if m % 2 == 0 { 800 } else { -800 });
        echo.block(&mut block, &loud);
        assert!(block.iter().any(|&s| s != 1234));
        assert!(echo.left() > 0 && echo.left() != 10_000);
        let learned = echo.weights;
        echo.begin();
        assert_eq!(echo.left(), 0);
        echo.window = [0.0; DIM]; // the pin long at rest
        let mut quiet = [77i16; crate::audio::BLOCK_OUT];
        echo.block(&mut quiet, &[0; PERIODS]);
        assert!(quiet.iter().all(|&s| s == 77));
        assert!(echo.weights == learned);
        // a sample the leak's estimate would carry past the i16 range saturates
        echo.weights[0][0] = 100.0;
        let mut edge = [i16::MIN; crate::audio::BLOCK_OUT];
        echo.block(&mut edge, &[2047; PERIODS]);
        assert_eq!(edge[0], i16::MIN);
        assert!(core::mem::size_of::<Echo>() <= 272);
    }

    /// A DAC ring whose code names the index it was read from.
    fn ring(p: usize) -> i16 {
        p as i16 + 1
    }

    /// Filters that pass each period's own code to its first sample and all but stand still: a half of zeros
    /// through them shows which codes the tracker gave the canceller.
    fn showing() -> Echo {
        let mut echo = Echo::new();
        echo.weights[0][0] = 1.0;
        echo.step = 0.0;
        echo
    }

    fn shown(samples: &[i16], codes: &[i16]) -> bool {
        samples.chunks(PHASES).zip(codes).all(|(s, &code)| (s[0] + code).abs() <= 1)
    }

    const UNTOUCHED: [i16; crate::audio::BLOCK_OUT] = [5; crate::audio::BLOCK_OUT];

    #[test]
    fn track_follows_the_dac_from_a_playbacks_second_half() {
        let (mut t, mut echo) = (Track::new(), showing());
        let mut half = UNTOUCHED;
        t.half(&mut echo, &mut half, 0, None, false, ring);
        assert!(!t.on && half == UNTOUCHED);
        // A playback began during the half now processed; as the half ended the DAC played its buffer's index 9.
        // That half passes as it is, and the codes of the next are kept: indices 9 on.
        t.half(&mut echo, &mut half, 0, Some(9), true, ring);
        assert!(t.on && half == UNTOUCHED && t.next == 73 && t.counts() == 0x100);
        assert!(t.codes.iter().enumerate().all(|(i, &c)| c == ring(9 + i)));
        // a refill later in that wake, or in the next before the half is processed, changes nothing kept
        let refilled = |p: usize| ring(p) + 1000;
        let kept = t.codes;
        let mut seen = [0i16; crate::audio::BLOCK_OUT];
        t.half(&mut echo, &mut seen, 0, Some(73), false, refilled);
        assert!(shown(&seen, &kept), "{seen:?}");
        assert!(t.next == 137 && t.codes.iter().enumerate().all(|(i, &c)| c == refilled(73 + i)));
        // the ring wraps after 256 codes, and that is no slip
        for mark in [137, 201] {
            t.half(&mut echo, &mut half, 0, Some(mark), false, ring);
        }
        assert_eq!((t.codes[0], t.codes[54], t.codes[55], t.codes[63]), (ring(201), ring(255), ring(0), ring(8)));
        for mark in [9, 73] {
            t.half(&mut echo, &mut half, 0, Some(mark), false, ring);
        }
        assert!(t.next == 137 && t.counts() == 0x100);
        // The playback stops during a half: what was in hand is what it played up to there (zeros, from the
        // scheduler's drain, on the radio), so that half is still cancelled; then nothing.
        let (mut echo, mut seen) = (showing(), [0i16; crate::audio::BLOCK_OUT]);
        t.half(&mut echo, &mut seen, 0, None, false, ring);
        assert!(shown(&seen, &[ring(73), ring(74)]) && !t.on, "{seen:?}");
        let mut half = UNTOUCHED;
        t.half(&mut echo, &mut half, 0, None, false, ring);
        assert!(half == UNTOUCHED);
    }

    #[test]
    fn track_goes_by_where_the_dac_says_it_is() {
        let (mut t, mut echo) = (Track::new(), showing());
        let mut half = UNTOUCHED;
        t.half(&mut echo, &mut half, 0, Some(255), false, ring);
        let mut seen = [0i16; crate::audio::BLOCK_OUT];
        t.half(&mut echo, &mut seen, 0, Some(63), false, ring);
        assert!(shown(&seen, &[ring(255), ring(0), ring(1)]) && t.counts() == 0 && t.next == 127);
        // The DAC found a period behind the count: the codes in hand are not what this half played, so it
        // passes as it is, and the next is read from where the DAC is.
        t.half(&mut echo, &mut half, 0, Some(126), false, ring);
        assert!(half == UNTOUCHED && t.counts() == 1 && t.next == 190 && t.codes[0] == ring(126) && t.codes[63] == ring(189));
        let mut seen = [0i16; crate::audio::BLOCK_OUT];
        t.half(&mut echo, &mut seen, 0, Some(190), false, ring);
        assert!(shown(&seen, &[ring(126), ring(127)]) && t.counts() == 1);
        // A capture half was lost: the codes in hand were its codes, so this half passes as it is, and the place
        // is taken again from the DAC at once.
        t.half(&mut echo, &mut half, 1, Some(62), false, ring);
        assert!(half == UNTOUCHED && t.on && t.next == 126 && t.counts() == 1);
        let mut seen = [0i16; crate::audio::BLOCK_OUT];
        t.half(&mut echo, &mut seen, 1, Some(126), true, ring);
        assert!(shown(&seen, &[ring(62), ring(63)]) && t.counts() == 0x101);
        assert!(core::mem::size_of::<Track>() <= 136);
    }
}
