use crate::Header;

// Yaesu Appendix A, parity columns of the generator matrix, data bit 0 first.
// Only 24 bytes, no 4096-codeword table. Named statics let the firmware linker
// keep tables read by the DSP interrupt in fast flash.
static ROWS: [u16; 12] = [
    0x8eb, 0x93e, 0xa97, 0xdc6, 0x367, 0x6cd, 0xd99, 0x3da, 0x7b4, 0xf68, 0x63b, 0xc75,
];

fn parity(data: u16) -> u16 {
    let mut out = 0;
    for (bit, &row) in ROWS.iter().enumerate() {
        if data & (1 << bit) != 0 {
            out ^= row;
        }
    }
    out
}

/// Correct up to three errors in a systematic extended Golay word. The minimum
/// distance of eight makes a result inside radius three unique. Search the
/// data-error patterns and infer parity errors from their syndrome.
pub(crate) fn golay(word: u32) -> Option<(u16, u8)> {
    let data = (word >> 12) as u16;
    let syndrome = parity(data) ^ (word as u16 & 0xfff);
    let weight = syndrome.count_ones();
    if weight <= 3 {
        return Some((data, weight as u8));
    }
    for (i, &row_i) in ROWS.iter().enumerate() {
        let a = syndrome ^ row_i;
        let weight = a.count_ones();
        if weight <= 2 {
            return Some((data ^ (1 << i), 1 + weight as u8));
        }
        for (j, &row_j) in ROWS.iter().enumerate().take(i) {
            let b = a ^ row_j;
            let weight = b.count_ones();
            if weight <= 1 {
                return Some((data ^ (1 << i) ^ (1 << j), 2 + weight as u8));
            }
        }
    }
    for (i, &row_i) in ROWS.iter().enumerate() {
        for (j, &row_j) in ROWS.iter().enumerate().take(i) {
            let pair = syndrome ^ row_i ^ row_j;
            for (k, &row) in ROWS.iter().enumerate().take(j) {
                if pair == row {
                    return Some((data ^ (1 << i) ^ (1 << j) ^ (1 << k), 3));
                }
            }
        }
    }
    None
}

pub(crate) fn crc(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    !crc
}

const fn convolution(reg: u8) -> u8 {
    (((reg & 0x19).count_ones() as u8 & 1) << 1) | ((reg & 0x17).count_ones() as u8 & 1)
}

pub(crate) static OUTPUT: [u8; 32] = {
    let mut table = [0; 32];
    let mut i = 0;
    while i < 32 {
        table[i] = convolution(i as u8);
        i += 1;
    }
    table
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Golay,
    Crc,
}

/// One trellis column per PCM sample, then a bounded traceback and one Golay
/// word per sample. No full FEC burst is run at an audio-block boundary.
pub(crate) struct Decoder {
    levels: [i8; 100],
    survivor: [u16; 100],
    metric: [u16; 16],
    words: [u32; 4],
    data: [u16; 4],
    stage: u8,
    corrected: u8,
    inverted: bool,
    errors: u8,
}

impl Decoder {
    pub(crate) const fn new() -> Self {
        Self {
            levels: [0; 100],
            survivor: [0; 100],
            metric: [0; 16],
            words: [0; 4],
            data: [0; 4],
            // Idle is zero so a constant receiver can reside in BSS.
            stage: 0,
            corrected: 0,
            inverted: false,
            errors: 0,
        }
    }

    pub(crate) fn idle(&self) -> bool {
        self.stage == 0
    }

    pub(crate) fn reset(&mut self) {
        // start() replaces everything needed before the next decode.
        self.stage = 0;
    }

    pub(crate) fn start(&mut self, levels: &[i8; 100], inverted: bool, errors: u8) {
        self.levels = *levels;
        self.metric.fill(30_000);
        self.metric[0] = 0;
        self.words.fill(0);
        self.corrected = 0;
        self.inverted = inverted;
        self.errors = errors;
        self.stage = 1;
    }

    pub(crate) fn step(&mut self) -> Option<Result<Header, Failure>> {
        if self.idle() {
            return None;
        }
        let t = usize::from(self.stage - 1);
        if t < 100 {
            // Figure 4-26: rows of five dibits written left-to-right, read
            // down twenty rows. Each convolution output pair stays together.
            let x = i16::from(self.levels[(t % 5) * 20 + t / 5]);
            let distance = [
                (x - 32).unsigned_abs(),
                (x - 96).unsigned_abs(),
                (x + 32).unsigned_abs(),
                (x + 96).unsigned_abs(),
            ];
            let mut next = [0u16; 16];
            let mut decisions = 0;
            for (state, slot) in next.iter_mut().enumerate() {
                let input = state & 1;
                let p0 = state >> 1;
                let p1 = p0 | 8;
                let m0 = self.metric[p0] + distance[usize::from(OUTPUT[(p0 << 1) | input])];
                let m1 = self.metric[p1] + distance[usize::from(OUTPUT[(p1 << 1) | input])];
                if m1 < m0 {
                    *slot = m1;
                    decisions |= 1 << state;
                } else {
                    *slot = m0;
                }
            }
            self.metric = next;
            self.survivor[t] = decisions;
        } else if t == 100 {
            // The four zero tail bits require final state zero.
            let mut state = 0usize;
            for bit in (0..100).rev() {
                if bit < 96 {
                    self.words[bit / 24] |= ((state & 1) as u32) << (23 - bit % 24);
                }
                state = (state >> 1) | (usize::from((self.survivor[bit] >> state) & 1) << 3);
            }
        } else if t < 105 {
            let word = t - 101;
            if let Some((data, corrected)) = golay(self.words[word]) {
                self.data[word] = data;
                self.corrected += corrected;
            } else {
                self.stage = 0;
                return Some(Err(Failure::Golay));
            }
        } else if t == 105 {
            self.stage = 0;
            let [a, b, c, d] = self.data;
            let raw = [
                (a >> 4) as u8,
                ((a << 4) | (b >> 8)) as u8,
                b as u8,
                (c >> 4) as u8,
            ];
            let check = ((c & 15) << 12) | d;
            return Some(if crc(&raw) == check {
                Ok(Header::new(
                    raw,
                    self.inverted,
                    self.errors,
                    self.metric[0],
                    self.corrected,
                ))
            } else {
                Err(Failure::Crc)
            });
        } else {
            return None;
        }
        self.stage += 1;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_golay_data_words_and_every_error_pattern_through_weight_three() {
        for data in 0..4096 {
            assert_eq!(golay(crate::fixtures::golay(data)), Some((data, 0)));
        }
        let data = 0x5a7;
        let code = crate::fixtures::golay(data);
        for a in 0..24 {
            assert_eq!(golay(code ^ (1 << a)), Some((data, 1)));
            for b in 0..a {
                assert_eq!(golay(code ^ (1 << a) ^ (1 << b)), Some((data, 2)));
                for c in 0..b {
                    assert_eq!(
                        golay(code ^ (1 << a) ^ (1 << b) ^ (1 << c)),
                        Some((data, 3))
                    );
                }
            }
        }
    }

    #[test]
    fn every_four_bit_error_is_outside_the_correction_radius() {
        let code = crate::fixtures::golay(0x5a7);
        for a in 0..24 {
            for b in 0..a {
                for c in 0..b {
                    for d in 0..c {
                        assert_eq!(
                            golay(code ^ (1 << a) ^ (1 << b) ^ (1 << c) ^ (1 << d)),
                            None
                        );
                    }
                }
            }
        }
    }
}
