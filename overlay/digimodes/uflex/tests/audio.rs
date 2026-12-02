//! The demodulator on synthetic discriminator audio: every speed at several sample rates, both polarities, a DC
//! offset, noise, a transmitter whose clock is off, frames back to back, and no signal.

mod common;
use common::*;
use uflex::Mode;

struct Channel {
    /// Samples a second.
    rate: u32,
    /// The outer levels' height.
    amp: f64,
    /// What a mistuned receiver adds to every sample.
    offset: f64,
    /// Noise on each sample, standard deviation.
    noise: f64,
    /// The sender's clock against the receiver's, parts per million.
    ppm: f64,
    invert: bool,
}

impl Channel {
    fn clean(rate: u32) -> Self {
        Channel { rate, amp: 9000.0, offset: 0.0, noise: 0.0, ppm: 0.0, invert: false }
    }

    /// Frames as audio: each one's first 144 symbols at 1600 a second, the rest at its mode's rate, the levels a
    /// third of `amp` apart from each other's neighbours; some noise before and after.
    fn audio(&self, frames: &[(Mode, &[u8])], rng: &mut Rng) -> Vec<i16> {
        let sample = |level: f64, rng: &mut Rng| {
            let v = if self.invert { -level } else { level } * self.amp + self.offset + rng.gauss() * self.noise;
            v.clamp(-32768.0, 32767.0) as i16
        };
        let mut out: Vec<i16> = (0..self.rate / 4).map(|_| sample(rng.gauss() * 0.3, rng)).collect();
        // where the next symbol ends, in samples from the first symbol's start
        let (start, mut end) = (out.len(), 0.0);
        for &(mode, levels) in frames {
            for (i, &l) in levels.iter().enumerate() {
                let baud = if i < SYNC { 1600 } else { mode.baud() };
                end += self.rate as f64 / (baud as f64 * (1.0 + self.ppm / 1e6));
                while ((out.len() - start) as f64) < end {
                    out.push(sample((2.0 * l as f64 - 3.0) / 3.0, rng));
                }
            }
        }
        out.extend((0..self.rate / 4).map(|_| sample(rng.gauss() * 0.3, rng)));
        out
    }
}

#[test]
fn every_mode_at_every_rate() {
    let mut rng = Rng(11);
    for mode in MODES {
        let (levels, want) = busy(mode, 6, 31);
        for rate in [9600, 16000, 22050, 32000, 44100, 48000] {
            if mode.baud() == 3200 && rate < 16000 {
                continue; // three samples a symbol are too few
            }
            let h = hear_audio(rate, &Channel::clean(rate).audio(&[(mode, &levels)], &mut rng));
            assert_eq!(h.frames.len(), 1, "{mode:?} at {rate}");
            assert_eq!((h.frames[0].mode, h.frames[0].cycle, h.frames[0].frame, h.frames[0].inverted), (mode, 6, 31, false));
            assert_eq!(h.pages, want, "{mode:?} at {rate}");
            assert_eq!(h.phases.iter().map(|s| s.bad_words as u32 + s.corrected as u32).sum::<u32>(), 0, "{mode:?} at {rate}");
        }
    }
}

/// A receiver off frequency (a DC offset as large as the signal), the other way up, quiet and loud.
#[test]
fn offset_polarity_and_level() {
    let mut rng = Rng(12);
    for mode in MODES {
        let (levels, want) = busy(mode, 0, 0);
        for (amp, offset, invert) in [(9000.0, 9000.0, false), (9000.0, -7000.0, true), (300.0, 100.0, false), (16000.0, -12000.0, true)] {
            let ch = Channel { amp, offset, invert, ..Channel::clean(22050) };
            let h = hear_audio(22050, &ch.audio(&[(mode, &levels)], &mut rng));
            assert_eq!(h.pages, want, "{mode:?} amp {amp} offset {offset}");
            assert_eq!(h.frames[0].inverted, invert);
        }
    }
}

/// Noise a sixth of the outer level on every sample, and a sender 150 parts in a million fast or slow: over a
/// frame that is most of a 3200-baud symbol, so the clock has to follow it through the blocks.
#[test]
fn noise_and_a_clock_that_is_off() {
    let mut rng = Rng(13);
    for mode in MODES {
        let (levels, want) = busy(mode, 1, 100);
        for ppm in [-150.0, 150.0] {
            for rate in [22050, 48000] {
                let ch = Channel { noise: 1500.0, ppm, ..Channel::clean(rate) };
                let h = hear_audio(rate, &ch.audio(&[(mode, &levels)], &mut rng));
                assert_eq!(h.pages, want, "{mode:?} at {rate}, {ppm} ppm");
                assert_eq!(h.phases.iter().map(|s| s.bad_words as u32).sum::<u32>(), 0, "{mode:?} at {rate}, {ppm} ppm");
            }
        }
    }
}

/// Frames of different speeds one after another, as on a busy channel: the clock and the levels go back to the
/// sync part's rate for each.
#[test]
fn frames_back_to_back() {
    let mut rng = Rng(14);
    let frames: Vec<(Mode, Vec<u8>, Vec<Got>)> = [Mode::S3200L4, Mode::S1600L2, Mode::S3200L2, Mode::S1600L4, Mode::S3200L4]
        .iter()
        .enumerate()
        .map(|(n, &mode)| {
            let (levels, want) = busy(mode, 2, n as u8);
            (mode, levels, want)
        })
        .collect();
    let audio = Channel { noise: 800.0, offset: 2000.0, ..Channel::clean(22050) }
        .audio(&frames.iter().map(|(m, l, _)| (*m, &l[..])).collect::<Vec<_>>(), &mut rng);
    let h = hear_audio(22050, &audio);
    assert_eq!(h.frames.iter().map(|f| (f.mode, f.frame)).collect::<Vec<_>>(), frames.iter().enumerate().map(|(n, f)| (f.0, n as u8)).collect::<Vec<_>>());
    assert_eq!(h.pages, frames.iter().flat_map(|f| f.2.clone()).collect::<Vec<_>>());
}

#[test]
fn nothing_in_noise_or_silence() {
    let mut rng = Rng(15);
    let noise: Vec<i16> = (0..22050 * 60).map(|_| (rng.gauss() * 6000.0) as i16).collect();
    let h = hear_audio(22050, &noise);
    assert!(h.frames.is_empty() && h.pages.is_empty());
    let h = hear_audio(48000, &vec![0; 48000 * 10]);
    assert!(h.frames.is_empty() && h.pages.is_empty());
}
