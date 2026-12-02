//! Low-frequency compensation for the RT-950's normal FM audio to PA2, after 48-to-24 kHz decimation.

#[derive(Default)]
struct Section {
    previous: i32,
    state: i32,
    remainder: i32,
}

impl Section {
    #[inline]
    fn sample(&mut self, x: i32, gain: i32, limit: i32) -> i32 {
        // Bilinear (s+2*pi*fz)/(s+2*pi*10). The 24 kHz coefficients are Q12.
        // Retain the fractional update so a steady or silent input has no rounding dead band.
        let delta = gain * (x + self.previous) - 11 * self.state + self.remainder;
        let change = (delta + 2048) >> 12;
        self.remainder = delta - (change << 12);
        self.state = (self.state + change).clamp(-limit, limit);
        self.previous = x;
        x + self.state
    }
}

/// Both coupling poles are compensated on the normal EARO path. A direct discriminator
/// selected with the bench AF override already has its low-frequency levels.
pub struct Coupling {
    first: Section,
    second: Section,
    enabled: bool,
}

impl Coupling {
    fn new(enabled: bool) -> Self {
        Self { first: Section::default(), second: Section::default(), enabled }
    }

    pub(crate) fn normal() -> Self {
        Self::new(true)
    }

    pub(crate) fn select(&mut self, enabled: bool) {
        *self = Self::new(enabled);
    }

    #[inline]
    pub(crate) fn sample(&mut self, x: i16) -> i16 {
        if !self.enabled {
            return x;
        }
        // The clamps exceed the steady full-scale response. With the first state bounded,
        // |first output| <= 1457768 and the second update's worst sum is under 657 million.
        // This includes a reversal from one rail to the other and fits in i32 throughout.
        let first = self.first.sample(i32::from(x), 236, 1_425_000);
        let restored = self.second.sample(first, 112, 30_000_000);
        // Normal data uses only a fraction of full scale. Keep 18 dB of headroom
        // before saturating loud low-frequency interference or an ADC rail step.
        (restored >> 3).clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_at_the_rails_and_reset_on_route_change() {
        let mut eq = Coupling::normal();
        for x in [i16::MAX, i16::MIN, i16::MAX] {
            for _ in 0..24_000 {
                eq.sample(x);
            }
            assert_eq!(eq.sample(x), x);
            assert!(eq.first.state.unsigned_abs() < 1_425_000);
            assert!(eq.second.state.unsigned_abs() < 30_000_000);
        }
        for _ in 0..24_000 {
            eq.sample(0);
        }
        assert!(eq.sample(0).unsigned_abs() <= 1, "a previous rail offset must decay");
        eq.select(true);
        assert_eq!(eq.sample(0), 0);
        eq.select(false);
        for x in [i16::MIN, -12, 0, 97, i16::MAX] {
            assert_eq!(eq.sample(x), x);
        }
    }

    #[test]
    fn clipped_noise_and_dc_steps_produce_no_pager_events() {
        use crate::decoders::{Claim, Decoder};
        use crate::msg::DecoderKind;
        for baud in [1200, super::super::FLEX, 2400] {
            let mut decoder = Decoder::Off;
            decoder.set(Claim::None, DecoderKind::Pager(baud));
            let mut seed = 0x1832_a73fu32;
            let mut count = 0;
            for block in 0..500 {
                let bias = if block & 32 == 0 { -24_000 } else { 24_000 };
                let mut samples = [0; 96];
                for sample in &mut samples {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let noise = i32::from((seed >> 16) as i16);
                    *sample = (noise + bias).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                }
                decoder.push_pager(&samples, &mut |_| count += 1);
            }
            assert_eq!(count, 0, "{baud} baud");
        }
    }
}
