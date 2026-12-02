//! Receive BPSK31 from 24 kHz signed SSB audio (ITU-R M.2034).
//!
//! Mix the chosen audio carrier to baseband, recover the 31.25 baud clock from the
//! shaped reversals in the idle preamble, then decode differential phase and Varicode.

use udsp::trig::{cos_sin, phase_step};

const SAMPLE_RATE: u64 = crate::decoders::RATE_HZ as u64;
pub const DEFAULT_TONE_HZ: u16 = 1_500;
// 24 kHz / 48 = 500 Hz, exactly 16 baseband ticks per 32 ms symbol.
const DECIMATE: u8 = (SAMPLE_RATE / 500) as u8;
const SYMBOL: usize = 16;
const WARMUP: u8 = (4 * SYMBOL) as u8;
const PREAMBLE: u8 = 8;
const IDLE_ONES: u8 = 12;
const MIN_POWER: u32 = 16 * 16;
const INVALID_WORD: u16 = 1 << 10;

// Mapping by ASCII value, from ITU-R M.2034 Annex 1 §2.
static VARICODE: [u16; 128] = [
    0x2ab, 0x2db, 0x2ed, 0x377, 0x2eb, 0x35f, 0x2ef, 0x2fd, 0x2ff, 0x0ef, 0x01d, 0x36f, 0x2dd, 0x01f, 0x375, 0x3ab, //   0– 15
    0x2f7, 0x2f5, 0x3ad, 0x3af, 0x35b, 0x36b, 0x36d, 0x357, 0x37b, 0x37d, 0x3b7, 0x355, 0x35d, 0x3bb, 0x2fb, 0x37f, //  16– 31
    0x001, 0x1ff, 0x15f, 0x1f5, 0x1db, 0x2d5, 0x2bb, 0x17f, 0x0fb, 0x0f7, 0x16f, 0x1df, 0x075, 0x035, 0x057, 0x1af, //  32– 47
    0x0b7, 0x0bd, 0x0ed, 0x0ff, 0x177, 0x15b, 0x16b, 0x1ad, 0x1ab, 0x1b7, 0x0f5, 0x1bd, 0x1ed, 0x055, 0x1d7, 0x2af, //  48– 63
    0x2bd, 0x07d, 0x0eb, 0x0ad, 0x0b5, 0x077, 0x0db, 0x0fd, 0x155, 0x07f, 0x1fd, 0x17d, 0x0d7, 0x0bb, 0x0dd, 0x0ab, //  64– 79
    0x0d5, 0x1dd, 0x0af, 0x06f, 0x06d, 0x157, 0x1b5, 0x15d, 0x175, 0x17b, 0x2ad, 0x1f7, 0x1ef, 0x1fb, 0x2bf, 0x16d, //  80– 95
    0x2df, 0x00b, 0x05f, 0x02f, 0x02d, 0x003, 0x03d, 0x05b, 0x02b, 0x00d, 0x1eb, 0x0bf, 0x01b, 0x03b, 0x00f, 0x007, //  96–111
    0x03f, 0x1bf, 0x015, 0x017, 0x005, 0x037, 0x07b, 0x06b, 0x0df, 0x05d, 0x1d5, 0x2b7, 0x1bb, 0x2b5, 0x2d7, 0x3b5, // 112–127
];

struct Word {
    bits: u16,
    zero: bool,
}

impl Word {
    const fn new() -> Self {
        Self { bits: 0, zero: false }
    }

    fn discard(&mut self) {
        self.bits = INVALID_WORD;
        self.zero = false;
    }

    fn push(&mut self, one: bool) -> Option<u8> {
        if one {
            let shift = if self.zero && self.bits != 0 { 2 } else { 1 };
            self.bits = ((self.bits << shift) | 1).min(INVALID_WORD);
            self.zero = false;
            return None;
        }
        // The second zero ends the word. Leading and additional zeros carry no data.
        let end = self.zero;
        self.zero = true;
        if !end {
            return None;
        }
        let bits = core::mem::take(&mut self.bits);
        if bits == 0 || bits == INVALID_WORD {
            return None;
        }
        VARICODE.iter().position(|&code| code == bits).map(|ascii| ascii as u8)
    }
}

/// Allocation-free BPSK31 decoder. Sample rate: 24 kHz. Start reception before the
/// preamble, with the carrier within approximately 5 Hz of the selected audio tone.
pub struct Rx {
    step: u32,
    phase: u32,
    mix: [i32; 2],
    mix_count: u8,
    history: [[i16; 2]; SYMBOL],
    average: [i32; 2],
    at: usize,
    power: [u32; SYMBOL],
    warmup: u8,
    ticks_left: u8,
    previous: [i32; 2],
    preamble: u8,
    bad_symbols: u8,
    idle: u8,
    locked: bool,
    word: Word,
}

impl Rx {
    pub const fn new() -> Self {
        Self {
            step: phase_step(DEFAULT_TONE_HZ as u64, SAMPLE_RATE),
            phase: 0,
            mix: [0; 2],
            mix_count: 0,
            history: [[0; 2]; SYMBOL],
            average: [0; 2],
            at: 0,
            power: [0; SYMBOL],
            warmup: WARMUP,
            ticks_left: 0,
            previous: [0; 2],
            preamble: 0,
            bad_symbols: 0,
            idle: 0,
            locked: false,
            word: Word::new(),
        }
    }

    /// Set the expected audio tone (400–3000 Hz). Keep reception state if it is unchanged.
    pub fn set_tone(&mut self, hz: u16) {
        let step = phase_step(hz.clamp(400, 3_000) as u64, SAMPLE_RATE);
        if self.step != step {
            *self = Self { step, ..Self::new() };
        }
    }

    pub fn reset(&mut self) {
        *self = Self { step: self.step, ..Self::new() };
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Feed one audio sample. Returns an ASCII byte when a complete Varicode word arrives.
    pub fn push(&mut self, sample: i16) -> Option<u8> {
        let (c, s) = cos_sin((self.phase >> 20) as usize);
        self.phase = self.phase.wrapping_add(self.step);
        // Use half scale so both dot products and the coherence test fit in signed 32-bit.
        self.mix[0] += (i32::from(sample) * c) >> 16;
        self.mix[1] -= (i32::from(sample) * s) >> 16;
        self.mix_count += 1;
        if self.mix_count < DECIMATE {
            return None;
        }
        self.mix_count = 0;
        let mixed = core::mem::take(&mut self.mix).map(|x| (x / i32::from(DECIMATE)) as i16);
        self.baseband(mixed)
    }

    fn baseband(&mut self, sample: [i16; 2]) -> Option<u8> {
        let old = core::mem::replace(&mut self.history[self.at], sample);
        self.average[0] += i32::from(sample[0]) - i32::from(old[0]);
        self.average[1] += i32::from(sample[1]) - i32::from(old[1]);
        self.at = (self.at + 1) % SYMBOL;
        let iq = self.average.map(|sum| sum / SYMBOL as i32);

        let power = squared(iq);
        // Track the average envelope at each phase independently. Good sampling points
        // lie on its peaks, between the low-energy centres of the preamble reversals.
        self.power[self.at] += power >> 4;
        self.power[self.at] -= self.power[self.at] >> 4;
        if self.warmup != 0 {
            self.warmup -= 1;
            return None;
        }
        if self.ticks_left == 0 {
            if self.power[self.at] < self.power.iter().copied().max().unwrap_or(0) {
                return None;
            }
        } else {
            self.ticks_left -= 1;
            if self.ticks_left != 0 {
                return None;
            }
        }
        let early = self.power[(self.at + SYMBOL - 1) % SYMBOL];
        let late = self.power[(self.at + 1) % SYMBOL];
        let here = self.power[self.at];
        let margin = here + (here >> 7).max(1);
        self.ticks_left = if early > margin && early >= late {
            SYMBOL as u8 - 1
        } else if late > margin {
            SYMBOL as u8 + 1
        } else {
            SYMBOL as u8
        };
        self.symbol(iq, power)
    }

    fn symbol(&mut self, iq: [i32; 2], power: u32) -> Option<u8> {
        let [pi, pq] = core::mem::replace(&mut self.previous, iq);
        let [i, q] = iq;
        let dot = pi * i + pq * q;
        let cross = pi * q - pq * i;
        let good = power >= MIN_POWER && squared([pi, pq]) >= MIN_POWER
            && dot != 0 && cross.unsigned_abs() <= dot.unsigned_abs() * 4;
        if !good {
            self.preamble = 0;
            self.bad_symbols = self.bad_symbols.saturating_add(1);
            if self.bad_symbols >= 4 {
                self.locked = false;
            }
            self.word.discard();
            return None;
        }
        self.bad_symbols = 0;
        let one = dot > 0;
        if !self.locked {
            let trough = self.power.iter().copied().min().unwrap_or(0);
            if one || self.power[self.at] <= trough * 2 {
                self.preamble = 0;
            } else {
                self.preamble += 1;
            }
            if self.preamble >= PREAMBLE {
                self.locked = true;
                self.idle = 0;
                self.word = Word::new();
            }
            return None;
        }
        self.idle = if one { self.idle + 1 } else { 0 };
        if self.idle >= IDLE_ONES {
            self.locked = false;
            self.preamble = 0;
            return None;
        }
        self.word.push(one)
    }
}

impl Default for Rx {
    fn default() -> Self {
        Self::new()
    }
}

fn squared([i, q]: [i32; 2]) -> u32 {
    (i * i + q * q) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn varicode_all_ascii_and_rejects_oversize_word() {
        let mut word = Word::new();
        for (expected, &code) in VARICODE.iter().enumerate() {
            for shift in (0..u16::BITS - code.leading_zeros()).rev() {
                assert_eq!(word.push(code >> shift & 1 != 0), None);
            }
            assert_eq!(word.push(false), None);
            assert_eq!(word.push(false), Some(expected as u8));
        }
        for _ in 0..99 {
            assert_eq!(word.push(true), None);
        }
        assert_eq!(word.push(false), None);
        assert_eq!(word.push(false), None);
        assert_eq!(word.push(true), None);
        assert_eq!(word.push(false), None);
        assert_eq!(word.push(false), Some(b' '));
    }

    fn send(rx: &mut Rx, source: &[u8], frequency: f64, prefix: usize, noise: i32) -> Vec<u8> {
        use core::f64::consts::PI;
        const SAMPLES_PER_SYMBOL: usize = DECIMATE as usize * SYMBOL;

        let bits = std::iter::repeat_n(false, 32).chain(source.iter().flat_map(|&ch| {
            let code = VARICODE[usize::from(ch)];
            (0..u16::BITS - code.leading_zeros()).rev().map(move |shift| code >> shift & 1 != 0)
                .chain([false, false])
        })).chain(std::iter::repeat_n(true, 32));
        let mut received = Vec::new();
        let mut random = 34u32;
        let mut sample_at = prefix;
        let mut phase = -1.0;
        for at in 0..prefix {
            let sample = ((0.3 + 2.0 * PI * 823.0 * at as f64 / SAMPLE_RATE as f64).sin() * 32.0) as i16;
            assert_eq!(rx.push(sample), None);
        }
        for bit in bits {
            for n in 0..SAMPLES_PER_SYMBOL {
                let envelope = if bit { phase } else { phase * (PI * n as f64 / SAMPLES_PER_SYMBOL as f64).cos() };
                let carrier = (2.0 * PI * frequency * sample_at as f64 / SAMPLE_RATE as f64 + 0.61).cos();
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = ((random >> 16) as i32 - 32_768) * noise / 32_768;
                let sample = (5_000.0 * envelope * carrier) as i32 + noise;
                received.extend(rx.push(sample as i16));
                sample_at += 1;
            }
            if !bit {
                phase = -phase;
            }
        }
        received
    }

    #[test]
    fn rolling_clock_decodes_shaped_bpsk31_at_arbitrary_phase() {
        let message = b"CQ CQ de N0ABC, RST 599! [PSK31]\r\n";
        let mut rx = Rx::new();
        for (hz, prefix, noise) in [(1_500.0, 123, 0), (1_504.5, 487, 1_250), (1_495.5, 72, 1_850)] {
            rx.reset();
            assert_eq!(send(&mut rx, message, hz, prefix, noise).as_slice(), message);
            assert!(!rx.locked());
        }
        rx.set_tone(1_200);
        assert_eq!(send(&mut rx, message, 1_201.0, 312, 600).as_slice(), message);
    }

    #[test]
    fn unmodulated_tone_and_silence_do_not_open_decoder() {
        let mut rx = Rx::new();
        for n in 0..(SAMPLE_RATE as usize * 3) {
            let tone = udsp::trig::cos_sin(n * 256).0 as i16 / 8;
            assert_eq!(rx.push(tone), None);
        }
        for _ in 0..SAMPLE_RATE {
            assert_eq!(rx.push(0), None);
        }
        assert!(!rx.locked());
    }
}
