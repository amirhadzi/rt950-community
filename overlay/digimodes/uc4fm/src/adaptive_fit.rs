//! Known-sync-only least-squares channel fitting for the optional receiver.
use core::cmp::Ordering;

use crate::mlse::{quantize_ratio_wide, Error, Model};
use crate::receive::SYNC;

pub(crate) const DENOMINATOR: i64 = 186480;
const LIMIT: i32 = 6245;
const MIN_CURRENT: u32 = (16 * DENOMINATOR) as u32;
const RECIPROCAL_SCALE: u64 = 1 << 48;
const _: () = assert!(RECIPROCAL_SCALE / MIN_CURRENT as u64 <= u32::MAX as u64);
static LEVELS: [i8; 4] = [1, 3, -1, -3];

// Let X[i] = [SYNC[i+2], SYNC[i+1], SYNC[i], 1]. These original integer
// weights satisfy W*X = 186480*I exactly. They describe the public sync only,
// not a measured channel. Four fixed dot products replace a runtime solve.
static WEIGHTS: [[i16; 18]; 4] = [
    [
        5436, 4950, 7560, -5976, -1476, 3294, -5976, -1476, -6210, 3996, 6858, 198, 666, -9540,
        1854, 684, -6696, 1854,
    ],
    [
        4746, 9030, 5880, 2604, -6846, -546, 2604, -6846, -4830, -1554, 6888, 6888, -1554, -4830,
        -6846, 2604, -546, -6846,
    ],
    [
        -4554, 8280, 7560, 684, 1854, -6696, 684, 1854, -9540, 666, 198, 6858, 3996, -6210, -1476,
        -5976, 3294, -1476,
    ],
    [
        6608, -4480, -3640, 12152, 14672, 12992, 12152, 14672, 24080, 8288, 1064, 1064, 8288,
        24080, 14672, 12152, 12992, 14672,
    ],
];

#[derive(Clone, Copy)]
pub(crate) struct Fit {
    coefficient: [i32; 4],
    squared_error: u64,
    reciprocal: u32,
    residual_errors: u8,
}
const _: () = assert!(core::mem::size_of::<Fit>() == 32);

fn statistics(history: &[i16; 20]) -> (i64, i64) {
    let mut sum = 0i64;
    let mut energy = 0i64;
    let mut dot = 0i64;
    for i in 2..20 {
        let value = i64::from(history[i]);
        sum += value;
        energy += value * value;
        dot += value * i64::from(SYNC[i]);
    }
    (18 * energy - sum * sum, 18 * dot - 12 * sum)
}

/// Cheap trigger only. Neighboring timing phases still receive their own fit;
/// the residual arithmetic below does not assume each neighbor passed this.
pub(crate) fn coarse(variance: i64, correlation: i64) -> bool {
    variance >= 1764 * 16 * 16 && correlation * correlation * 10 >= variance * 1764 * 7
}

impl Fit {
    /// Inactive typed storage only. A frame must replace this with from_sync.
    pub(crate) const fn empty() -> Self {
        Self {
            coefficient: [0; 4],
            squared_error: 0,
            reciprocal: 0,
            residual_errors: 0,
        }
    }

    pub(crate) fn inverted(&self) -> bool {
        self.coefficient[0] < 0
    }

    /// Known-sync samples whose fitted-channel residual exceeds one level unit.
    pub(crate) fn residual_errors(&self) -> u8 {
        self.residual_errors
    }

    pub(crate) fn from_sync(history: &[i16; 20]) -> Option<Self> {
        if history
            .iter()
            .any(|&sample| i32::from(sample).unsigned_abs() > LIMIT as u32)
        {
            return None;
        }
        let mut coefficient = [0i32; 4];
        for (out, weights) in coefficient.iter_mut().zip(WEIGHTS.iter()) {
            *out = weights
                .iter()
                .zip(&history[2..])
                .map(|(&w, &y)| i32::from(w) * i32::from(y))
                .sum();
        }
        let current = coefficient[0].unsigned_abs();
        if current < MIN_CURRENT
            || current < coefficient[1].unsigned_abs()
            || current < coefficient[2].unsigned_abs()
        {
            return None;
        }
        let extreme = 3 * coefficient[..3]
            .iter()
            .map(|&x| i64::from(x).abs())
            .sum::<i64>();
        if quantize_ratio_wide(extreme, current).ok()? > i32::from(i16::MAX) {
            return None;
        }
        let (variance, correlation) = statistics(history);
        let delta = (variance * 1764 - correlation * correlation) as u64;
        let rms_cap = 18 * u64::from(current) * u64::from(current);
        // Exact 50% scalar-residual cap. Multiplying only when it lowers the
        // RMS cap avoids overflowing even on neighboring phases that did not
        // pass coarse(). D^2/(18*1764)/2 is exactly 547600.
        let cap = if delta <= rms_cap / 547600 {
            delta * 547600
        } else {
            rms_cap
        };
        let mut squared_error = 0u64;
        let mut residual_errors = 0;
        for i in 2..20 {
            let predicted = i64::from(coefficient[0]) * i64::from(SYNC[i])
                + i64::from(coefficient[1]) * i64::from(SYNC[i - 1])
                + i64::from(coefficient[2]) * i64::from(SYNC[i - 2])
                + i64::from(coefficient[3]);
            let residual = DENOMINATOR * i64::from(history[i]) - predicted;
            // R = D*I-X*W has maximum absolute row sum 410080. With |y|<=6245,
            // |residual|<=2560949600, so each signed wide square fits i64.
            let square = (residual * residual) as u64;
            if square > cap - squared_error {
                return None;
            }
            squared_error += square;
            residual_errors += u8::from(residual.unsigned_abs() > u64::from(current));
        }
        Some(Self {
            coefficient,
            squared_error,
            // The minimum-current gate above makes this fit u32. Cache only
            // after every channel-fit gate succeeds, never for an empty fit.
            reciprocal: (RECIPROCAL_SCALE / u64::from(current)) as u32,
            residual_errors,
        })
    }

    pub(crate) fn better_than(&self, other: &Self) -> bool {
        let a = u64::from(self.coefficient[0].unsigned_abs());
        let b = u64::from(other.coefficient[0].unsigned_abs());
        fraction_cmp(self.squared_error, a * a, other.squared_error, b * b) == Some(Ordering::Less)
    }

    pub(crate) fn model(&self) -> Option<Model> {
        let divisor = self.coefficient[0].unsigned_abs();
        let mut predictions = [0i16; 64];
        for (index, value) in predictions.iter_mut().enumerate() {
            let prediction = i64::from(self.coefficient[0]) * i64::from(LEVELS[index / 16])
                + i64::from(self.coefficient[1]) * i64::from(LEVELS[index / 4 % 4])
                + i64::from(self.coefficient[2]) * i64::from(LEVELS[index % 4]);
            // from_sync validated the largest complete prediction, including
            // nearest-even rounding. Every table value therefore fits i16.
            *value = i16::try_from(quantize_ratio_wide(prediction, divisor).ok()?).ok()?;
        }
        Some(Model::new(predictions))
    }

    pub(crate) fn normalize(&self, sample: i16) -> Result<i32, Error> {
        // This numerator can exceed i32 even for a valid fitted sync. Keep it
        // wide until the original-ratio range check and nearest-even rounding.
        quantize_cached(
            DENOMINATOR * i64::from(sample) - i64::from(self.coefficient[3]),
            self.coefficient[0].unsigned_abs(),
            self.reciprocal,
        )
    }
}

/// Exact nearest-even Q12 using the validated fit's cached floor(2^48 / d).
/// The generic quantizer and model-table quantization remain unchanged.
fn quantize_cached(numerator: i64, denominator: u32, reciprocal: u32) -> Result<i32, Error> {
    if denominator == 0 {
        return Err(Error::ZeroDenominator);
    }
    let magnitude = numerator.unsigned_abs();
    let divisor = u64::from(denominator);
    if magnitude > 16 * divisor {
        return Err(Error::OutOfRange);
    }
    // Let R=floor(2^48/d). The exact scaled quotient exceeds m*R/2^36
    // by less than m/2^36 < 1, since m<=16*d and d<=u32::MAX.
    // Thus this estimate is at most one low. The product is <=2^52;
    // both the original scaled numerator and the correction fit u64.
    let mut quotient = (magnitude * u64::from(reciprocal)) >> 36;
    let mut remainder = (magnitude << 12) - quotient * divisor;
    if remainder >= divisor {
        quotient += 1;
        remainder -= divisor;
    }
    if 2 * remainder > divisor || (2 * remainder == divisor && quotient & 1 != 0) {
        quotient += 1;
    }
    let signed = quotient as i32;
    Ok(if numerator < 0 { -signed } else { signed })
}

/// Exact positive-fraction ordering without overflowing cross-products.
/// Euclidean continued fractions need fewer than128 rounds for u64 inputs.
fn fraction_cmp(mut a: u64, mut b: u64, mut c: u64, mut d: u64) -> Option<Ordering> {
    if b == 0 || d == 0 {
        return None;
    }
    let mut reverse = false;
    for _ in 0..128 {
        let order = (a / b).cmp(&(c / d));
        if order != Ordering::Equal {
            return Some(if reverse { order.reverse() } else { order });
        }
        let (r, s) = (a % b, c % d);
        if r == 0 || s == 0 {
            let order = r.cmp(&s);
            return Some(if reverse { order.reverse() } else { order });
        }
        (a, b, c, d) = (b, r, d, s);
        reverse = !reverse;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_public_sync_weights_and_full_scale_residual_bounds() {
        for (row, weights) in WEIGHTS.iter().enumerate() {
            for column in 0..4 {
                let dot: i64 = (0..18)
                    .map(|i| {
                        i64::from(weights[i])
                            * i64::from(if column == 3 { 1 } else { SYNC[i + 2 - column] })
                    })
                    .sum();
                assert_eq!(dot, if row == column { DENOMINATOR } else { 0 });
            }
        }
        let mut maximum = 0i64;
        for row in 0..18 {
            let bound: i64 = (0..18)
                .map(|column| {
                    let projected: i64 = (0..4)
                        .map(|k| {
                            i64::from(if k == 3 { 1 } else { SYNC[row + 2 - k] })
                                * i64::from(WEIGHTS[k][column])
                        })
                        .sum();
                    ((if row == column { DENOMINATOR } else { 0 }) - projected).abs()
                })
                .sum();
            maximum = maximum.max(bound * i64::from(LIMIT));
        }
        assert_eq!(maximum, 2560949600);
        assert!(i128::from(maximum) * i128::from(maximum) < i128::from(i64::MAX));
    }

    #[test]
    fn original_synthetic_channels_fit_without_rounding_coefficients() {
        for taps in [[101, -50, -25], [-200, 50, 25], [80, 10, 20]] {
            let mut history = [0i16; 20];
            for i in 2..20 {
                history[i] = (taps[0] * i32::from(SYNC[i])
                    + taps[1] * i32::from(SYNC[i - 1])
                    + taps[2] * i32::from(SYNC[i - 2])
                    + 37) as i16;
            }
            let fit = Fit::from_sync(&history).unwrap();
            assert_eq!(
                fit.coefficient,
                [
                    taps[0] * DENOMINATOR as i32,
                    taps[1] * DENOMINATOR as i32,
                    taps[2] * DENOMINATOR as i32,
                    37 * DENOMINATOR as i32
                ]
            );
            assert_eq!(fit.squared_error, 0);
        }
    }

    #[test]
    fn late_normalization_rejects_before_narrowing() {
        let mut history = [0i16; 20];
        for i in 0..20 {
            history[i] = (6197 + 16 * i32::from(SYNC[i])) as i16;
        }
        let fit = Fit::from_sync(&history).unwrap();
        assert!(DENOMINATOR * -6245 - i64::from(fit.coefficient[3]) < i64::from(i32::MIN));
        assert_eq!(fit.normalize(-6245), Err(Error::OutOfRange));
    }

    #[test]
    fn cached_normalization_matches_division_for_every_input_sample() {
        assert_eq!(Fit::empty().normalize(0), Err(Error::ZeroDenominator));
        for (taps, dc) in [
            ([16, 0, 0], 6197),
            ([101, -50, -25], 37),
            ([-200, 50, 25], -37),
        ] {
            let mut history = [0i16; 20];
            for i in 2..20 {
                history[i] = (taps[0] * i32::from(SYNC[i])
                    + taps[1] * i32::from(SYNC[i - 1])
                    + taps[2] * i32::from(SYNC[i - 2])
                    + dc) as i16;
            }
            let fit = Fit::from_sync(&history).unwrap();
            let divisor = fit.coefficient[0].unsigned_abs();
            assert!(divisor >= MIN_CURRENT);
            assert_eq!(
                u64::from(fit.reciprocal),
                RECIPROCAL_SCALE / u64::from(divisor)
            );
            for sample in i16::MIN..=i16::MAX {
                let numerator = DENOMINATOR * i64::from(sample) - i64::from(fit.coefficient[3]);
                assert_eq!(
                    fit.normalize(sample),
                    quantize_ratio_wide(numerator, divisor)
                );
            }
        }
        let low_gain = SYNC.map(|symbol| 15 * i16::from(symbol));
        assert!(Fit::from_sync(&low_gain).is_none());
    }

    #[test]
    fn cached_ratio_preserves_limits_signed_ties_and_single_correction() {
        let mut corrections = 0;
        let mut check = |numerator: i64, divisor: u32| {
            let reciprocal = (RECIPROCAL_SCALE / u64::from(divisor)) as u32;
            assert_eq!(
                quantize_cached(numerator, divisor, reciprocal),
                quantize_ratio_wide(numerator, divisor),
                "{numerator}/{divisor}"
            );
            let magnitude = numerator.unsigned_abs();
            if magnitude <= 16 * u64::from(divisor) {
                let approximate = (u128::from(magnitude) * u128::from(reciprocal)) >> 36;
                let exact = (u128::from(magnitude) << 12) / u128::from(divisor);
                assert!(approximate <= exact && exact - approximate <= 1);
                corrections += usize::from(approximate != exact);
            }
        };
        for divisor in [
            MIN_CURRENT,
            MIN_CURRENT + 1,
            (1 << 22) - 1,
            1 << 22,
            (1 << 28) - 1,
            1 << 28,
            (1 << 31) - 1,
            1 << 31,
            u32::MAX - 1,
            u32::MAX,
        ] {
            for numerator in [
                i64::MIN,
                i64::MAX,
                -16 * i64::from(divisor) - 1,
                -16 * i64::from(divisor),
                16 * i64::from(divisor),
                16 * i64::from(divisor) + 1,
            ] {
                check(numerator, divisor);
            }
            for quotient in [0u64, 1, 2, 3, 4095, 4096, 32767, 65534, 65535, 65536] {
                // Include exact integer and half-integer boundaries, nearby
                // numerators, both signs, and odd/even nearest-even ties.
                for boundary in [
                    quotient * u64::from(divisor) / 4096,
                    (2 * quotient + 1) * u64::from(divisor) / 8192,
                ] {
                    for offset in [-1, 0, 1] {
                        let numerator = boundary as i64 + offset;
                        check(numerator, divisor);
                        check(-numerator, divisor);
                    }
                }
            }
        }
        let mut seed = 0x9500_f123_9876_5432u64;
        for _ in 0..20000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let divisor = MIN_CURRENT + (seed as u32) % (u32::MAX - MIN_CURRENT + 1);
            let numerator = (seed % (34 * u64::from(divisor) + 1)) as i64 - 17 * i64::from(divisor);
            check(numerator, divisor);
        }
        assert!(
            corrections != 0,
            "exercise the one-step quotient correction"
        );
        assert_eq!(quantize_cached(0, 0, 0), Err(Error::ZeroDenominator));
    }

    #[test]
    fn phase_ratio_order_matches_wide_independent_products() {
        let mut seed = 0x9500_f123_9876_5432u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..10000 {
            let (a, b, c, d) = (next(), next() | 1, next(), next() | 1);
            assert_eq!(
                fraction_cmp(a, b, c, d),
                Some((u128::from(a) * u128::from(d)).cmp(&(u128::from(c) * u128::from(b))))
            );
        }
        assert_eq!(fraction_cmp(0, 1, 0, u64::MAX), Some(Ordering::Equal));
        assert_eq!(
            fraction_cmp(u64::MAX, u64::MAX, 1, 1),
            Some(Ordering::Equal)
        );
        assert_eq!(fraction_cmp(1, 0, 1, 1), None);
    }
}
