#![allow(dead_code)]

use std::vec::Vec;

// Synthetic test-only encoder. It does not call any production codec helper.
// Golay polynomial division and a Boolean shift register are deliberately
// different from the decoder's generator matrix and trellis implementation.
pub fn golay(data: u16) -> u32 {
    let mut remainder = u32::from(data) << 11;
    for bit in (11..23).rev() {
        if remainder & (1 << bit) != 0 {
            remainder ^= 0xc75 << (bit - 11);
        }
    }
    let word = (u32::from(data) << 11) | remainder;
    (word << 1) | (word.count_ones() & 1)
}

pub fn crc(raw: [u8; 4]) -> u16 {
    let mut polynomial = u64::from(u32::from_be_bytes(raw)) << 16;
    for bit in (16..48).rev() {
        if polynomial & (1 << bit) != 0 {
            polynomial ^= 0x11021u64 << (bit - 16);
        }
    }
    polynomial as u16 ^ 0xffff
}

pub fn convolution(bits: &[bool]) -> Vec<u8> {
    let mut delays = [false; 4];
    let mut out = Vec::new();
    for &input in bits {
        let a = input ^ delays[2] ^ delays[3];
        let b = input ^ delays[0] ^ delays[1] ^ delays[3];
        out.push((u8::from(a) << 1) | u8::from(b));
        delays.rotate_right(1);
        delays[0] = input;
    }
    out
}

pub fn information(raw: [u8; 4], bad_crc: bool) -> Vec<bool> {
    let payload =
        (u64::from(u32::from_be_bytes(raw)) << 16) | u64::from(crc(raw) ^ u16::from(bad_crc));
    let mut bits = Vec::new();
    for shift in [36, 24, 12, 0] {
        let word = golay(((payload >> shift) & 0xfff) as u16);
        for bit in (0..24).rev() {
            bits.push(word & (1 << bit) != 0);
        }
    }
    bits.extend([false; 4]);
    bits
}

pub fn interleave(bits: &[bool]) -> Vec<u8> {
    let pairs = convolution(bits);
    let mut on_air = Vec::new();
    for column in 0..5 {
        for row in 0..20 {
            on_air.push(pairs[row * 5 + column]);
        }
    }
    on_air
}

pub fn fich(raw: [u8; 4], bad_crc: bool) -> Vec<u8> {
    interleave(&information(raw, bad_crc))
}

pub fn frame(raw: [u8; 4], bad_crc: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let sync = 0xd471c9634du64;
    for pair in (0..20).rev() {
        out.push(((sync >> (2 * pair)) & 3) as u8);
    }
    out.extend(fich(raw, bad_crc));
    // 720 payload bits, not decoded by the receiver.
    out.extend((0..360).map(|i| ((i * 7 + i / 5) & 3) as u8));
    out
}

pub fn levels(pairs: &[u8]) -> Vec<f64> {
    pairs
        .iter()
        .map(|&pair| [1., 3., -1., -3.][usize::from(pair)])
        .collect()
}

pub fn rectangular(pairs: &[u8], unit: i16, dc: i16, inverted: bool) -> Vec<i16> {
    let sign = if inverted { -1. } else { 1. };
    levels(pairs)
        .iter()
        .flat_map(|&x| [((sign * x * f64::from(unit)) as i32 + i32::from(dc)) as i16; 5])
        .collect()
}

pub fn rrc(t: f64) -> f64 {
    let a = 0.2;
    let pi = std::f64::consts::PI;
    if t.abs() < 1e-10 {
        return 1. + a * (4. / pi - 1.);
    }
    if (t.abs() - 1. / (4. * a)).abs() < 1e-10 {
        return a / 2f64.sqrt()
            * ((1. + 2. / pi) * (pi / (4. * a)).sin() + (1. - 2. / pi) * (pi / (4. * a)).cos());
    }
    ((pi * t * (1. - a)).sin() + 4. * a * t * (pi * t * (1. + a)).cos())
        / (pi * t * (1. - (4. * a * t).powi(2)))
}

/// Floating-point TX RRC, alpha .2, +/- eight symbols. Fractional sample
/// offset and symbol-rate error are independent of the integer receiver FIR.
pub fn shaped(
    pairs: &[u8],
    unit: f64,
    dc: f64,
    inverted: bool,
    offset: f64,
    ppm: f64,
    noise: f64,
) -> Vec<i16> {
    let sps = 5. * (1. + ppm / 1_000_000.);
    let symbols = levels(pairs);
    let mut rng = 0x8b27_c641u32;
    let count = ((symbols.len() as f64 + 20.) * sps).ceil() as usize;
    (0..count)
        .map(|sample| {
            let symbol_at = (sample as f64 - 40. - offset) / sps;
            let mid = symbol_at.floor() as isize;
            let mut value = 0.;
            for index in (mid - 8)..=(mid + 8) {
                if index >= 0 && (index as usize) < symbols.len() {
                    value += symbols[index as usize] * rrc(symbol_at - index as f64);
                }
            }
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            let jitter = (f64::from(rng) / f64::from(u32::MAX) * 2. - 1.) * noise;
            let sign = if inverted { -1. } else { 1. };
            (dc + sign * value * unit + jitter)
                .round()
                .clamp(-32768., 32767.) as i16
        })
        .collect()
}

pub fn packed(pairs: &[u8]) -> Vec<u8> {
    pairs
        .chunks(4)
        .map(|p| p.iter().fold(0, |acc, &x| (acc << 2) | x))
        .collect()
}
