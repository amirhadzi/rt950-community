//! Synthetic transmitter built directly from the JARL diagrams. No production decoder helpers
//! are imported. This fixture generator is test-only; it is not linked into the handset.
#![allow(dead_code)]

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
    let samples_per_symbol = 5.0 / (1.0 + ppm / 1_000_000.0);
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
