//! Discriminator audio to symbols, for a [`Receiver`]. Integer only.
//!
//! FLEX is FSK, so after an FM discriminator a symbol is the audio's level: two levels 4.8 kHz either side of the
//! carrier, or four with 1.6 kHz either side as well. For each sample:
//! 1. **Average over half a symbol** (a running sum). A FLEX transmitter rounds its symbols' edges (a low-pass
//!    filter near 4 kHz), and a receiver's audio path rounds them more, so only the middle of a symbol sits at
//!    its level: on a live 6400 bit/s signal an average over the whole symbol could not tell the inner levels
//!    from the outer ones.
//! 2. **Recover the clock** with a digital PLL, as `upocsag` does: each crossing of the middle level pulls it
//!    into line, and it takes a symbol half-way between crossings, where the window sits in the middle of one.
//!    On two levels a crossing pulls it a quarter of the way. On four, a step between unlike levels crosses the middle
//!    a quarter of a symbol early or late, as often the one as the other, so a crossing pulls it a sixteenth of
//!    the way and the two average out.
//! 3. **Slice.** While looking for a frame the signal is two-level and the threshold is half-way between a peak
//!    and a valley tracker, so a frequency offset does not matter. The 64 symbols that end sync 1 are half high and
//!    half low whatever the mode, so when the receiver finds them their mean is the middle level and their mean
//!    distance from it the outer levels' height. The height is held for the frame; the inner levels sit at a
//!    third of it and the thresholds between at two thirds. The middle level is followed through the frame, each
//!    symbol moving it an eighth of the way to where that symbol's level says it is.
//!
//! A frame's sync part is at 1600 symbols a second; when the receiver asks for 3200 the window, the clock and the
//! held levels are rescaled at that symbol, and back at the frame's end.
//!
//! Audio should be flat down to a few hertz, from a discriminator. A high-pass lets the levels sag through a run
//! of like symbols; following the middle level takes up what a sound card's or a recording's does, not a speaker
//! output's 300 Hz.

use crate::frame::{Event, Receiver};

/// Longest window, in samples: half a symbol of 1600 a second at 48000 samples/s is 15.
const RING: usize = 16;
// Used by the DSP interrupt when it creates the decoder. Named data stays in the fast region.
static INPUT_RATES: core::ops::RangeInclusive<u32> = 9600..=48000;
/// Symbols kept for measuring a frame's levels: the 64 that end with sync 1's second mode pattern.
const SYMS: usize = 64;

/// Audio in, frames and pages out: a [`Receiver`] and the slicer that feeds it. RAM: the receiver's, and 360
/// bytes.
pub struct Demodulator<const P: usize = 4, const N: usize = 256, const ONLY_1600: bool = false> {
    rx: Receiver<P, N, ONLY_1600>,
    rate: u32,
    ring: [i16; RING],
    pos: usize,
    /// Samples in the window (half a symbol), and the sum of the last that many.
    len: usize,
    sum: i32,
    peak: i32,
    valley: i32,
    decay: u32,
    pll: i32,
    step: i32,
    /// The last sample's distance from the middle level.
    d: i32,
    /// The clock has passed a symbol's start since the last symbol was taken: the next middle is a new symbol's.
    /// Without this, a crossing that pulls the clock back over a middle would take the same symbol twice.
    armed: bool,
    baud: u16,
    /// In a frame: the levels are `centre` and `amp`, not the trackers'.
    held: bool,
    centre: i32,
    amp: i32,
    syms: [i32; SYMS],
    at: usize,
}

fn step(baud: u16, rate: u32) -> i32 {
    (((baud as u64) << 32) / rate as u64) as u32 as i32
}

/// Half a symbol, in samples.
fn window(baud: u16, rate: u32) -> usize {
    (((rate + baud as u32) / (2 * baud as u32)) as usize).max(2)
}

impl<const P: usize, const N: usize, const ONLY_1600: bool> Demodulator<P, N, ONLY_1600> {
    /// `rate_hz`: 9600 to 48000 samples/s. Frames at 3200 symbols a second want 16000 or more.
    pub fn new(rate_hz: u32) -> Self {
        assert!(INPUT_RATES.contains(&rate_hz), "rate must be 9600 to 48000 samples/s");
        Demodulator {
            rx: Receiver::new(),
            rate: rate_hz,
            ring: [0; RING],
            pos: 0,
            len: window(1600, rate_hz),
            sum: 0,
            peak: 0,
            valley: 0,
            // Trackers decay with a time constant of about 0.1 s.
            decay: (rate_hz / 8).ilog2(),
            pll: 0,
            step: step(1600, rate_hz),
            d: 0,
            armed: false,
            baud: 1600,
            held: false,
            centre: 0,
            amp: 1,
            syms: [0; SYMS],
            at: 0,
        }
    }

    /// The receiver the symbols go to.
    pub fn receiver(&self) -> &Receiver<P, N, ONLY_1600> {
        &self.rx
    }

    /// Feed one sample.
    pub fn push(&mut self, x: i16, mut found: impl FnMut(Event)) {
        let pos = self.pos;
        self.pos = (pos + 1) % RING;
        self.sum += x as i32 - self.ring[(pos + RING - self.len) % RING] as i32;
        self.ring[pos] = x;
        let y = self.sum;
        if !self.held {
            if y > self.peak {
                self.peak += (y - self.peak) >> 1;
            } else {
                self.peak -= (self.peak - y) >> self.decay;
            }
            if y < self.valley {
                self.valley -= (self.valley - y) >> 1;
            } else {
                self.valley += (y - self.valley) >> self.decay;
            }
        }
        let d = y - if self.held { self.centre } else { (self.peak >> 1) + (self.valley >> 1) };
        let before = self.pll;
        self.pll = self.pll.wrapping_add(self.step);
        if (d > 0) != (self.d > 0) {
            // The crossing was a fraction of a sample ago (linear interpolation, Q8): the clock should read that
            // fraction of a step now.
            let t = (d.unsigned_abs() << 8) / (d - self.d).unsigned_abs().max(1);
            let ideal = (self.step >> 8) * t as i32;
            let gain = if self.held && self.rx.rate().1 == 4 { 4 } else { 2 };
            self.pll = self.pll.wrapping_sub(self.pll.wrapping_sub(ideal) >> gain);
        }
        self.d = d;
        // A symbol is taken at the sample nearest half-way round the clock.
        let half = self.step >> 1;
        let (b, a) = (before.wrapping_add(half), self.pll.wrapping_add(half));
        if b < 0 && a >= 0 {
            self.armed = true;
        } else if self.armed && b >= 0 && a < 0 {
            self.armed = false;
            self.symbol(y, d, &mut found);
        }
    }

    /// The clock says the window is in the middle of a symbol: slice it and hand it on.
    fn symbol(&mut self, y: i32, d: i32, found: &mut impl FnMut(Event)) {
        let level = if self.held && self.rx.rate().1 == 4 {
            let t = self.amp * 2 / 3;
            match d {
                _ if d > t => 3,
                _ if d > 0 => 2,
                _ if d > -t => 1,
                _ => 0,
            }
        } else if d > 0 {
            3
        } else {
            0
        };
        if self.held {
            // Follow the middle level through the frame: an eighth of the way to where this symbol says it is.
            // Audio that is not flat to DC lets it wander with the data: on live 6400 bit/s recordings by a
            // third of the outer level, which is where the threshold between inner and outer is.
            let ideal = match level {
                0 => -self.amp,
                1 => -self.amp / 3,
                2 => self.amp / 3,
                _ => self.amp,
            };
            self.centre += (d - ideal) >> 3;
        }
        self.syms[self.at] = y;
        self.at = (self.at + 1) % SYMS;

        let was = self.rx.locked();
        self.rx.push(level, &mut *found);
        let baud = self.rx.rate().0;
        if !ONLY_1600 && baud != self.baud {
            self.retime(baud);
        }
        match (was, self.rx.locked()) {
            (false, true) => {
                let mean = (self.syms.iter().map(|&v| v as i64).sum::<i64>() / SYMS as i64) as i32;
                let amp = (self.syms.iter().map(|&v| (v - mean).unsigned_abs() as i64).sum::<i64>() / SYMS as i64) as i32;
                (self.centre, self.amp, self.held) = (mean, amp.max(1), true);
            }
            (true, false) => {
                // The frame is over, or its information word was not one: the trackers again, from where the
                // frame's levels were.
                (self.peak, self.valley, self.held) = (self.centre + self.amp, self.centre - self.amp, false);
            }
            _ => {}
        }
    }

    /// The receiver wants another symbol rate from here: the last symbol at the old one has just been taken.
    fn retime(&mut self, baud: u16) {
        let len = window(baud, self.rate);
        // the levels are sums over the window: they scale with it
        let scale = |v: i32| (v as i64 * len as i64 / self.len as i64) as i32;
        (self.centre, self.amp) = (scale(self.centre), scale(self.amp).max(1));
        self.sum = (0..len).map(|k| self.ring[(self.pos + RING - 1 - k) % RING] as i32).sum();
        // A symbol is taken a quarter of a symbol after its middle, when the half-symbol window has it all. So the
        // old rate's last symbol ends a quarter of an old symbol from here, and the new rate's first is taken
        // three quarters of a new symbol after that: 1.25 new symbols away when the rate doubles, 0.875 when it
        // halves. The clock is set that far short of half-way round, plus the little it had already gone past.
        // Where it doubles, a half-way point comes before the first symbol's: it is not taken, the clock not
        // having passed a symbol's start.
        let past = (self.pll.wrapping_sub(i32::MIN) as i64 * baud as i64 / self.baud as i64) as i32;
        let to_go: u32 = if baud > self.baud { 0x4000_0000 } else { 0xE000_0000 };
        self.pll = i32::MIN.wrapping_sub(to_go as i32).wrapping_add(past);
        (self.step, self.len, self.baud) = (step(baud, self.rate), len, baud);
        (self.d, self.armed) = (self.sum - self.centre, false);
    }
}
