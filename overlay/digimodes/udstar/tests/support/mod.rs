//! Synthetic transmitter built directly from the JARL diagrams. No production decoder helpers
//! are imported. This fixture generator is test-only; it is not linked into the handset.
#![allow(dead_code)]
use std::{vec, vec::Vec};

pub const SYNC: [u8; 15] = [1, 1, 1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0, 0];

pub fn reference_crc(bytes: &[u8]) -> u16 {
    // Use the normal (left-shifting) 0x1021 polynomial and explicit wire bit order, unlike
    // the production receiver's byte-at-a-time reflected recurrence.
    let mut register = 0xffffu16;
    for byte in bytes {
        for bit in 0..8 {
            let feedback = ((register >> 15) as u8) ^ ((byte >> bit) & 1);
            register <<= 1;
            if feedback != 0 {
                register ^= 0x1021;
            }
        }
    }
    !register.reverse_bits()
}

pub fn header() -> [u8; 41] {
    let mut data = [0u8; 41];
    data[3..11].copy_from_slice(b"DIRECT  ");
    data[11..19].copy_from_slice(b"DIRECT  ");
    data[19..27].copy_from_slice(b"CQCQCQ  ");
    data[27..35].copy_from_slice(b"TEST    ");
    data[35..39].copy_from_slice(b"DEMO");
    let check = reference_crc(&data[..39]);
    data[39..41].copy_from_slice(&check.to_le_bytes());
    data
}

pub fn convolution(bits: &[u8]) -> Vec<u8> {
    let mut register = 0u8;
    let mut result = Vec::new();
    for &bit in bits {
        register = ((register << 1) | bit) & 7;
        result.push(((register & 7).count_ones() & 1) as u8);
        result.push(((register & 5).count_ones() & 1) as u8);
    }
    result
}

pub fn scramble(bits: &mut [u8]) {
    // The physical seven-register drawing, oldest on the left. The feedback is also
    // the output PN bit. Starting with the old register output instead is a bit-order bug.
    let mut cells = [1u8; 7];
    for bit in bits {
        let pn = cells[0] ^ cells[3];
        cells.rotate_left(1);
        cells[6] = pn;
        *bit ^= pn;
    }
}

pub fn frame(data: &[u8; 41]) -> Vec<u8> {
    let mut source = Vec::new();
    for byte in data {
        for bit in 0..8 {
            source.push((byte >> bit) & 1);
        }
    }
    source.extend([0, 0]);
    let coded = convolution(&source);
    assert_eq!(coded.len(), 660);
    let mut interleaved = Vec::new();
    for row in 0..24 {
        for column in 0..28 {
            if let Some(&bit) = coded.get(row + column * 24) {
                interleaved.push(bit);
            }
        }
    }
    scramble(&mut interleaved);
    let mut air: Vec<u8> = (0..64).map(|i| (i & 1) as u8).collect();
    air.extend(SYNC);
    air.extend(interleaved);
    air
}

/// Signed discriminator output from binary Gaussian-filtered modulation, generated at the
/// requested clock offset and sampled at 24 kHz. This does not model a specific radio's analog path.
pub fn audio(
    bits: &[u8],
    offset: usize,
    gain: f64,
    dc: f64,
    noise: f64,
    ppm: f64,
    inverted: bool,
) -> Vec<i16> {
    shaped_audio(bits, offset, gain, dc, noise, ppm, inverted, 5.0)
}

fn shaped_audio(
    bits: &[u8],
    offset: usize,
    gain: f64,
    dc: f64,
    noise: f64,
    ppm: f64,
    inverted: bool,
    nominal: f64,
) -> Vec<i16> {
    let samples_per_symbol = nominal / (1.0 + ppm / 1_000_000.0);
    let n = (bits.len() as f64 * samples_per_symbol).ceil() as usize;
    let mut nrz = vec![0.0; offset];
    for i in 0..n {
        let bit = bits[((i as f64 / samples_per_symbol) as usize).min(bits.len() - 1)];
        nrz.push(if bit != 0 { 1.0 } else { -1.0 });
    }
    nrz.extend([0.0; 24]);
    // BT=0.5 Gaussian impulse response. Pulse shape is intentionally generated in floating
    // point, independently of the receiver's five-sample integer moving average.
    let sigma = 2.0f64.ln().sqrt() / (2.0 * core::f64::consts::PI * 0.5) * samples_per_symbol;
    let mut taps: Vec<f64> = (-10i32..=10)
        .map(|i| (-(f64::from(i).powi(2)) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f64 = taps.iter().sum();
    for tap in &mut taps {
        *tap /= sum;
    }
    let mut seed = 0x4652_4958u32;
    (0..nrz.len())
        .map(|i| {
            let shaped: f64 = taps
                .iter()
                .enumerate()
                .map(|(j, tap)| {
                    let at = i as isize + j as isize - 10;
                    if at >= 0 {
                        nrz.get(at as usize).copied().unwrap_or(0.0) * tap
                    } else {
                        0.0
                    }
                })
                .sum();
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let dither = (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0) * noise;
            ((if inverted { -shaped } else { shaped }) * gain + dc + dither)
                .round()
                .clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

/// Provisional handset model, not a measured D-STAR fixture. Gaussian discriminator at
/// 48 kHz, HP 110/110/975 Hz, LP 1450 Hz, ADC quantization and the firmware's DC/FIR decimator.
/// Levels are ADC peak-to-peak counts between the 0.5th and 99.5th percentiles before clipping.
pub fn radtel_audio(
    bits: &[u8],
    offset: usize,
    pp: f64,
    noise: f64,
    ppm: f64,
    inverted: bool,
    corners: [f64; 3],
) -> Vec<i16> {
    let mut values: Vec<f64> =
        shaped_audio(bits, 2 * offset, 12000.0, 0.0, 0.0, ppm, inverted, 10.0)
            .into_iter()
            .map(f64::from)
            .collect();
    for (hz, high) in [
        (110.0 * corners[0], true),
        (110.0 * corners[0], true),
        (975.0 * corners[1], true),
        (1450.0 * corners[2], false),
    ] {
        let k = (core::f64::consts::PI * hz / 48000.0).tan();
        let b0 = if high { 1.0 } else { k } / (1.0 + k);
        let b1 = if high { -b0 } else { b0 };
        let a1 = (k - 1.0) / (k + 1.0);
        let (mut px, mut py) = (0.0, 0.0);
        for x in &mut values {
            let y = b0 * *x + b1 * px - a1 * py;
            px = *x;
            py = y;
            *x = y;
        }
    }
    let mut sorted = values.clone();
    sorted.sort_by(f64::total_cmp);
    let scale = pp / (sorted[sorted.len() * 995 / 1000] - sorted[sorted.len() * 5 / 1000]);
    const FIR: [i64; 31] = [
        -4, 7, 46, 104, 135, 69, -150, -490, -788, -780, -199, 1070, 2877, 4799, 6275, 6826, 6275,
        4799, 2877, 1070, -199, -780, -788, -490, -150, 69, 135, 104, 46, 7, -4,
    ];
    let mut seed = 0xabc1_2345u32;
    let mut dc = 0i64;
    let mut history = [0i64; 31];
    let mut result = Vec::new();
    for (i, x) in values.into_iter().enumerate() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        // Uniform noise with requested RMS, separately seeded from the voice and data bits.
        let dither = (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0) * noise * 3.0f64.sqrt();
        let adc = (1242.0 + x * scale + dither).round().clamp(0.0, 3195.0) as i64;
        let fixed = adc << 16;
        if i == 0 {
            dc = fixed;
        }
        dc += (fixed - dc) >> 11;
        history[i % 31] = ((fixed - dc) >> 12).clamp(-32768, 32767);
        if i & 1 != 0 {
            let sum: i64 = FIR
                .iter()
                .enumerate()
                .map(|(j, t)| t * history[(i + 31 - j) % 31])
                .sum();
            result.push((sum >> 15).clamp(-32768, 32767) as i16);
        }
    }
    result
}
