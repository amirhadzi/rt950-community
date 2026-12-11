//! Bounded decision-feedback compensation for the provisional RT-950 audio-path model.
//! Three feed-forward taps and 24 previous decisions, evaluated once per symbol per phase.
//! Coefficients are Q12, generated from synthetic bits, not captured traffic or decoder code.
//! `tools/train_equalizer.py` reproduces the seed. Adjustment state is Q15, limited to +/-0.25
//! per tap; decision-directed LMS uses a 1/128 step and clipped error/input. No payload training.

// Named statics let the firmware place these IRQ-read tables in fast storage. Anonymous
// constant promotions can otherwise leave coefficient reads in external slow flash.
static FORWARD: [i32; 3] = [6329, -762, 1372];
static FEEDBACK: [i32; 24] = [
    538, 3358, 1095, 913, 75, -256, -310, -284, -234, -195, -156, -121, -96, -77, -56, -43, -33,
    -20, -16, -10, -7, -4, -4, -3,
];

pub(crate) struct Equalizer {
    past: [[i16; 2]; crate::PHASES],
    decisions: [u32; crate::PHASES],
    // Absolute envelope with eight fractional bits. Global over all five phases so the
    // normalization does not favour one point in the symbol waveform.
    envelope: i32,
    adjustments: [[i16; 27]; crate::PHASES],
    seen: u16,
    learning: bool,
}

impl Equalizer {
    pub(crate) const fn new() -> Self {
        Self {
            past: [[0; 2]; crate::PHASES],
            decisions: [0; crate::PHASES],
            envelope: 0,
            adjustments: [[0; 27]; crate::PHASES],
            seen: 0,
            learning: false,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.past.fill([0; 2]);
        self.decisions.fill(0);
        self.envelope = 0;
        self.adjustments.fill([0; 27]);
        self.seen = 0;
        self.learning = false;
    }

    pub(crate) fn push(&mut self, sample: i16, phase: usize, learning: bool) -> i16 {
        // Learn only after preamble+sync acquisition, or a slow-data sync. Idle noise must
        // not train the next call's coefficients. A failed candidate/end restores the seed.
        if self.learning && !learning {
            self.adjustments.fill([0; 27]);
        }
        self.learning = learning;
        // Idle follows level changes in about 2.7 ms, including noise giving way to a weak
        // preamble. Reception uses about 11 ms initially, then 43 ms so equal-bit runs do
        // not collapse the level estimate. Values retain eight fractional bits.
        self.envelope += ((i32::from(sample).abs() << 8) - self.envelope)
            >> if !learning {
                6
            } else if self.seen < 1280 {
                8
            } else {
                10
            };
        let amplitude = ((self.envelope >> 8) * 5 / 4).max(1);
        let past = &mut self.past[phase];
        let input = [sample, past[0], past[1]];
        let adjust = &mut self.adjustments[phase];
        let mut value = 0;
        for i in 0..3 {
            value += (FORWARD[i] + i32::from(adjust[i]) / 8) * i32::from(input[i]);
        }
        *past = [sample, past[0]];
        let history = &mut self.decisions[phase];
        let mut feedback = 0;
        for (i, &tap) in FEEDBACK.iter().enumerate() {
            let coefficient = tap + i32::from(adjust[i + 3]) / 8;
            feedback += if (*history >> i) & 1 != 0 {
                coefficient
            } else {
                -coefficient
            };
        }
        value += feedback * amplitude;
        // Even i16::MIN input, the maximum envelope and every tap adjustment at its limit
        // keep the accumulator below 1.72e9. Scaling below also remains within i32.
        let normalized = ((value >> 12) * 1024 / amplitude).clamp(-32768, 32767);
        self.seen = self.seen.saturating_add(1);
        if learning && self.seen > 320 && normalized.abs() < 2048 {
            // Truncate updates toward zero in both directions. Arithmetic right shifts
            // here would bias tiny negative updates and slowly drive coefficients away.
            let error =
                ((if normalized > 0 { 1024 } else { -1024 }) - normalized).clamp(-512, 512) * 4;
            for i in 0..3 {
                let u = (i32::from(input[i]) * 4096 / amplitude).clamp(-16384, 16384);
                adjust[i] = (i32::from(adjust[i]) + (error * u) / 65_536).clamp(-8192, 8192) as i16;
            }
            for i in 0..24 {
                let step = if (*history >> i) & 1 != 0 {
                    error
                } else {
                    -error
                };
                adjust[i + 3] = (i32::from(adjust[i + 3]) + step / 16).clamp(-8192, 8192) as i16;
            }
        }
        *history = (*history << 1) | u32::from(value > 0);
        normalized as i16
    }
}
