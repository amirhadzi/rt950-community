//! Amateur radio RTTY receive: 45.45 baud, 170 Hz shift and five-bit ITA2.
//!
//! The 24 kHz audio decoder measures the two tones in overlapping half-bit windows. A mark-to-space
//! edge starts the clock for each character, so the 1.5-bit stop interval cannot shift the next frame.
//! See ITU-T S.1 for ITA2 and ARRL's Getting Started in Digital Communications, Part 3, for amateur RTTY.

use udsp::goertzel::Goertzel;

const RATE_HZ: u32 = 24_000;
const HALF_SHIFT_HZ: u16 = 85;
const BIT_SAMPLES: usize = 528; // 22 ms, the 45.45-baud bit period.
const TICKS_PER_BIT: u8 = 8;
const HOP: usize = BIT_SAMPLES / TICKS_PER_BIT as usize;
const WINDOWS: usize = 4;
const WINDOW: usize = HOP * WINDOWS;

/// The standard 2125 Hz mark and 2295 Hz space tones have this centre.
pub const CENTER_HZ: u16 = 2210;
pub const MIN_CENTER_HZ: u16 = 300;
pub const MAX_CENTER_HZ: u16 = 3000;

#[derive(Clone, Copy)]
struct Window {
    mark: Goertzel,
    space: Goertzel,
    energy: u64,
}

impl Window {
    fn push(&mut self, sample: i16, energy: u64) {
        self.mark.push(sample);
        self.space.push(sample);
        self.energy += energy;
    }

    fn take(&mut self) -> Option<bool> {
        let mark = self.mark.power();
        let space = self.space.power();
        let (strong, weak) = (mark.max(space), mark.min(space));
        // The winning tone must account for a quarter of the input energy, and exceed the other tone.
        let valid = strong > self.energy * WINDOW as u64 / 8 && strong > weak + weak / 4;
        self.mark.reset();
        self.space.reset();
        self.energy = 0;
        valid.then_some(mark > space)
    }
}

/// A streaming receiver. State stays bounded and is kept across blocks of any length.
pub struct Rtty {
    windows: [Window; WINDOWS],
    next: usize,
    samples: usize,
    warmup: usize,
    framer: Framer,
}

impl Rtty {
    /// Standard high tones in their normal order (mark below space in the audio).
    pub fn new() -> Self {
        Self::with_center(CENTER_HZ, false)
    }

    /// Set the audio centre while keeping the 170 Hz shift. Reverse swaps the two tones.
    pub fn with_center(center_hz: u16, reverse: bool) -> Self {
        let center = center_hz.clamp(MIN_CENTER_HZ, MAX_CENTER_HZ);
        let (lower, upper) = (center - HALF_SHIFT_HZ, center + HALF_SHIFT_HZ);
        let (mark, space) = if reverse { (upper, lower) } else { (lower, upper) };
        let window = Window {
            mark: Goertzel::new(u32::from(mark) * 1000, RATE_HZ),
            space: Goertzel::new(u32::from(space) * 1000, RATE_HZ),
            energy: 0,
        };
        Self { windows: [window; WINDOWS], next: 0, samples: 0, warmup: WINDOWS - 1, framer: Framer::default() }
    }

    /// Feed signed 24 kHz audio. The callback gets printable ASCII, carriage returns and line feeds.
    pub fn feed(&mut self, samples: &[i16], mut out: impl FnMut(u8)) {
        for &sample in samples {
            let energy = (i32::from(sample) * i32::from(sample)) as u64;
            for window in &mut self.windows {
                window.push(sample, energy);
            }
            self.samples += 1;
            if self.samples < HOP {
                continue;
            }
            self.samples = 0;
            let tone = self.windows[self.next].take();
            self.next = (self.next + 1) % WINDOWS;
            if self.warmup > 0 {
                self.warmup -= 1;
            } else if let Some(byte) = self.framer.tick(tone) {
                out(byte);
            }
        }
    }
}

#[derive(Default)]
struct Framer {
    frame: Option<Frame>,
    armed: bool,
    figures: bool,
    quiet: u8,
}

struct Frame {
    wait: u8,
    bit: u8,
    code: u8,
}

impl Framer {
    /// One tone reading every eighth of a bit. Uncertain edges are normal, but the centre of each bit must be clear.
    fn tick(&mut self, tone: Option<bool>) -> Option<u8> {
        if tone.is_some() {
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet >= TICKS_PER_BIT {
                self.frame = None;
                self.armed = false;
                self.figures = false;
                return None;
            }
        }

        let Some(frame) = &mut self.frame else {
            match tone {
                Some(true) => self.armed = true,
                Some(false) if self.armed => {
                    self.armed = false;
                    self.frame = Some(Frame { wait: TICKS_PER_BIT / 2, bit: 0, code: 0 });
                }
                _ => {}
            }
            return None;
        };
        frame.wait -= 1;
        if frame.wait != 0 {
            return None;
        }

        // Check the start and stop bits. The five data bits in between are sent least significant first.
        match (frame.bit, tone) {
            (0, Some(false)) => {}
            (1..=5, Some(mark)) => frame.code |= u8::from(mark) << (frame.bit - 1),
            (6, Some(true)) => {
                let code = frame.code;
                self.frame = None;
                self.armed = true;
                return self.character(code);
            }
            _ => {
                self.frame = None;
                self.armed = tone == Some(true);
                return None;
            }
        }
        frame.bit += 1;
        frame.wait = TICKS_PER_BIT;
        None
    }

    fn character(&mut self, code: u8) -> Option<u8> {
        match code {
            27 => self.figures = true,
            31 => self.figures = false,
            _ => {
                let table = if self.figures { &FIGURES } else { &LETTERS };
                let byte = table[usize::from(code)];
                return (byte != 0).then_some(byte);
            }
        }
        None
    }
}

// Named tables stay in the fast flash with the other decoders. Use the common amateur ASCII figures.
static LETTERS: [u8; 32] = *b"\0E\nA SIU\rDRJNFCKTZLWHYPQOBG\0MXV\0";
static FIGURES: [u8; 32] = *b"\x003\n- \x0087\r$4',!:(5+)2#6019?&\x00./=\x00";

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    fn signal(words: &[u8], center: u16, reverse: bool, offset: i32, start: usize, stop_halves: usize) -> Vec<i16> {
        let mut pcm = Vec::new();
        let mut phase = 0.73_f64;
        let mut noise = 1_u32;
        let mut tone = |mark: bool, len: usize| {
            let shift = if mark != reverse { -85 } else { 85 };
            let hz = f64::from(i32::from(center) + shift + offset);
            let step = 2.0 * std::f64::consts::PI * hz / f64::from(RATE_HZ);
            for _ in 0..len {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let hiss = i32::from((noise >> 16) as i16) / 14;
                pcm.push((phase.sin() * 10_000.0) as i16 + hiss as i16);
                phase += step;
            }
        };
        tone(true, 2 * BIT_SAMPLES + start);
        for &word in words {
            tone(false, BIT_SAMPLES);
            for bit in 0..5 {
                tone(word & (1 << bit) != 0, BIT_SAMPLES);
            }
            tone(true, stop_halves * BIT_SAMPLES / 2);
        }
        tone(true, BIT_SAMPLES);
        pcm
    }

    #[test]
    fn decodes_ita2_shifts_across_blocks() {
        let words = [31, 16, 1, 5, 16, 4, 27, 16, 24, 24, 4, 31, 17, 8, 2];
        for (center, reverse, offset) in [(CENTER_HZ, false, 0), (1360, true, 25), (2210, true, -25)] {
            let mut d = Rtty::with_center(center, reverse);
            let pcm = signal(&words, center, reverse, offset, 39, 3);
            let mut result = Vec::new();
            for block in pcm.chunks(191) {
                d.feed(block, |byte| result.push(byte));
            }
            assert_eq!(result, b"TEST 599 Z\r\n");
        }
    }

    #[test]
    fn silence_and_mark_idle_do_not_make_characters() {
        let mut d = Rtty::new();
        let mut result = Vec::new();
        d.feed(&[0; 2048], |byte| result.push(byte));
        d.feed(&signal(&[], CENTER_HZ, false, 0, 144, 3), |byte| result.push(byte));
        assert!(result.is_empty());
    }
}
