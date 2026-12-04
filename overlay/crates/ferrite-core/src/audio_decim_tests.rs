//! Independent sequential-convolution reference for the shared ADC frontend.
use super::*;
extern crate std;
use std::vec::Vec;

struct Sequential {
    hist: [i16; N_TAPS],
    at: usize,
    phase: usize,
    dc_q16: i32,
    primed: bool,
    taps: &'static [i32; N_TAPS],
}

impl Sequential {
    fn from_decim(d: &Decim) -> Self {
        Self { hist: d.hist, at: d.at as usize, phase: d.phase as usize, dc_q16: d.dc_q16, primed: d.primed, taps: d.taps }
    }

    fn push(&mut self, adc: u16) -> Option<i16> {
        let x = (adc as i32) << 16;
        if !self.primed {
            self.dc_q16 = x;
            self.primed = true;
        }
        self.dc_q16 += (x - self.dc_q16) >> 11;
        self.hist[self.at] = ((x - self.dc_q16) >> 12).clamp(-32768, 32767) as i16;
        self.at = (self.at + 1) % N_TAPS;
        self.phase += 1;
        if self.phase != DECIM {
            return None;
        }
        self.phase = 0;
        // The former algorithm, kept sequential and widened independently. No paired indices.
        let sum: i64 = (0..N_TAPS).map(|i| self.taps[i] as i64 * self.hist[(self.at + i) % N_TAPS] as i64).sum();
        assert!(i32::try_from(sum).is_ok());
        Some((sum >> 15).clamp(-32768, 32767) as i16)
    }
}

fn compare(d: &mut Decim, old: &mut Sequential, adc: u16) {
    let expected = old.push(adc);
    let mut got = None;
    d.push(adc, |sample| {
        assert!(got.replace(sample).is_none(), "more than one output per input");
    });
    assert_eq!(got, expected);
    assert_eq!(d.hist, old.hist);
    assert_eq!(d.at as usize, old.at);
    assert_eq!(d.phase as usize, old.phase);
    assert_eq!(d.dc_q16, old.dc_q16);
    assert_eq!(d.primed, old.primed);
    assert!(core::ptr::eq(d.taps, old.taps));
}

fn random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

#[test]
fn coefficients_are_symmetric_and_full_range_sums_fit_i32() {
    for taps in [&TAPS, &WIDE_TAPS] {
        assert_eq!(taps.iter().sum::<i32>(), 32768);
        for i in 0..N_TAPS {
            assert_eq!(taps[i], taps[N_TAPS - 1 - i]);
        }
        let bound = taps.iter().map(|&t| i64::from(t).abs()).sum::<i64>() * 32768;
        assert!(bound <= i32::MAX as i64);
    }
}

#[test]
fn sequential_parity_at_every_ring_position_and_output_phase() {
    let mut seed = 0x83c1_905b;
    for taps in [&TAPS, &WIDE_TAPS] {
        for at in 0..N_TAPS {
            for phase in 0..DECIM {
                for pattern in 0..70 {
                    let mut d = Decim { at: at as u8, phase: phase as u8, taps, primed: true, ..Decim::new() };
                    for i in 0..N_TAPS {
                        let next_output_at = (at + DECIM - phase) % N_TAPS;
                        let coefficient = taps[(i + N_TAPS - next_output_at) % N_TAPS];
                        d.hist[i] = match pattern {
                            0 => i16::MIN,
                            1 => i16::MAX,
                            2 => {
                                if i % 2 == 0 {
                                    i16::MIN
                                } else {
                                    i16::MAX
                                }
                            }
                            3 => {
                                if coefficient < 0 {
                                    i16::MIN
                                } else {
                                    i16::MAX
                                }
                            }
                            4 => {
                                if coefficient < 0 {
                                    i16::MAX
                                } else {
                                    i16::MIN
                                }
                            }
                            5 => -1,
                            _ => random(&mut seed) as i16,
                        };
                    }
                    let mut old = Sequential::from_decim(&d);
                    for adc in [0, 4095, 2048, 1, 4094, (random(&mut seed) & 4095) as u16] {
                        compare(&mut d, &mut old, adc);
                    }
                }
            }
        }
    }
}

#[test]
fn sequential_parity_for_priming_extremes_and_long_adc_streams() {
    let mut seed = 0xb097_f3a1;
    for wide in [false, true] {
        for initial in [0, 1, 1700, 2048, 4094, 4095] {
            let mut d = if wide { Decim::wide() } else { Decim::new() };
            let mut old = Sequential::from_decim(&d);
            compare(&mut d, &mut old, initial);
            for adc in 0..4096 {
                compare(&mut d, &mut old, adc);
                compare(&mut d, &mut old, 4095 - adc);
            }
            for n in 0..50_000 {
                let adc = if n < 5000 {
                    if n % 2 == 0 {
                        0
                    } else {
                        4095
                    }
                } else {
                    (random(&mut seed) & 4095) as u16
                };
                compare(&mut d, &mut old, adc);
            }
        }
    }
}

#[test]
fn block_boundaries_do_not_change_samples_or_output_cadence() {
    let mut seed = 0x193d_704e;
    let input: Vec<_> = (0..10_003).map(|_| (random(&mut seed) & 4095) as u16).collect();
    for wide in [false, true] {
        for phase in 0..DECIM {
            let mut d = if wide { Decim::wide() } else { Decim::new() };
            d.phase = phase as u8;
            let mut old = Sequential::from_decim(&d);
            let expected: Vec<_> = input.iter().filter_map(|&adc| old.push(adc)).collect();
            let mut got = Vec::new();
            let mut at = 0;
            while at < input.len() {
                d.block(&[], |s| got.push(s));
                let len = (1 + random(&mut seed) as usize % BLOCK_IN).min(input.len() - at);
                d.block(&input[at..at + len], |s| got.push(s));
                at += len;
            }
            assert_eq!(got, expected);
            assert_eq!(got.len(), (input.len() + phase) / DECIM);
            assert_eq!(d.hist, old.hist);
            assert_eq!(d.dc_q16, old.dc_q16);
            assert_eq!(d.phase as usize, old.phase);
        }
    }
}
