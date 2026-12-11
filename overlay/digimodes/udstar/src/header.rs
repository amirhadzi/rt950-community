//! JARL radio header: AP1 scrambling, AP2 convolutional coding, AP3 interleaving.

const CODED_BITS: usize = 660;
const HEADER_BITS: usize = 41 * 8;
const STEPS: usize = HEADER_BITS + 2;
const SYNC: u16 = 0b111_0110_0101_0000;
const MASK: u16 = 0x7fff;

/// Validated header fields, still space-padded as transmitted. Bytes are untrusted display input;
/// callers should replace non-printable characters rather than treating fields as UTF-8 or markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub flags: [u8; 3],
    pub rpt2: [u8; 8],
    pub rpt1: [u8; 8],
    pub destination: [u8; 8],
    pub source: [u8; 8],
    pub suffix: [u8; 4],
    /// Hard-decision disagreements against the winning convolutional-code path, not a measured BER.
    pub corrected_bits: u16,
    pub inverted: bool,
}

impl Header {
    /// Validate an assembled 41-byte radio header, including the little-endian CRC.
    /// Used for headers repeated in slow data as well as the initial FEC-protected header.
    pub fn from_bytes(bytes: &[u8; 41]) -> Option<Self> {
        if crc(&bytes[..39]) != u16::from_le_bytes([bytes[39], bytes[40]]) {
            return None;
        }
        Some(Self {
            flags: bytes[0..3].try_into().ok()?,
            rpt2: bytes[3..11].try_into().ok()?,
            rpt1: bytes[11..19].try_into().ok()?,
            destination: bytes[19..27].try_into().ok()?,
            source: bytes[27..35].try_into().ok()?,
            suffix: bytes[35..39].try_into().ok()?,
            corrected_bits: 0,
            inverted: false,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub syncs: u32,
    pub crc_fail: u32,
    pub headers: u32,
}

/// Streaming radio-header decoder at one signed soft sample per 4,800-baud symbol.
/// Positive means one, negative means zero; zero is an erasure. Magnitude is confidence,
/// clipped to 127. Handles either polarity. It requires 32 alternating preamble bits before
/// sync (up to six preamble errors and one sync error), then exactly 660 coded header bits.
/// This stage performs no audio filtering or clock recovery.
pub struct BitReceiver {
    history: u64,
    seen: u8,
    candidates: [Candidate; 2],
    stats: Stats,
}

// Two candidates prevent an inexact sync just before the real sync from hiding a valid header.
// Their bounded storage also prevents a hostile/noisy stream from allocating unbounded work.
struct Candidate {
    active: bool,
    at: u16,
    inverted: bool,
    pn: u8,
    coded: [i8; CODED_BITS],
}

impl Candidate {
    const fn new() -> Self {
        // An idle receiver is all zero, so a const static can live in BSS rather than carrying
        // several KiB of nonzero initialization bytes in flash. PN is seeded at acquisition.
        Self {
            active: false,
            at: 0,
            inverted: false,
            pn: 0,
            coded: [0; CODED_BITS],
        }
    }
}

impl Default for BitReceiver {
    fn default() -> Self {
        Self::new()
    }
}

impl BitReceiver {
    pub const fn new() -> Self {
        Self {
            history: 0,
            seen: 0,
            candidates: [const { Candidate::new() }; 2],
            stats: Stats {
                syncs: 0,
                crc_fail: 0,
                headers: 0,
            },
        }
    }

    /// Reset after a gap/retune. Old array contents are never read until all 660 cells are replaced.
    pub fn reset(&mut self) {
        self.discard();
        self.stats = Stats::default();
    }

    pub(crate) fn discard(&mut self) {
        self.history = 0;
        self.seen = 0;
        for candidate in &mut self.candidates {
            candidate.active = false;
        }
    }

    pub const fn stats(&self) -> Stats {
        self.stats
    }

    pub(crate) fn acquiring(&self) -> bool {
        self.candidates.iter().any(|candidate| candidate.active)
    }

    pub fn push_soft(&mut self, sample: i16) -> Option<Header> {
        for candidate in &mut self.candidates {
            if !candidate.active {
                continue;
            }
            let pn_bit = ((candidate.pn >> 6) ^ (candidate.pn >> 3)) & 1;
            candidate.pn = ((candidate.pn << 1) | pn_bit) & 0x7f;
            let soft = sample.clamp(-127, 127) as i8;
            candidate.coded[deinterleave(usize::from(candidate.at))] =
                if candidate.inverted ^ (pn_bit != 0) {
                    -soft
                } else {
                    soft
                };
            candidate.at += 1;
            if usize::from(candidate.at) < CODED_BITS {
                continue;
            }
            candidate.active = false;
            if let Some(mut header) = decode(&candidate.coded) {
                header.inverted = candidate.inverted;
                self.stats.headers = self.stats.headers.saturating_add(1);
                self.discard();
                return Some(header);
            }
            self.stats.crc_fail = self.stats.crc_fail.saturating_add(1);
        }
        self.history = (self.history << 1) | u64::from(sample > 0);
        self.seen = self.seen.saturating_add(1);
        if self.seen < 47 {
            return None;
        }
        let sync = self.history as u16 & MASK;
        let normal = (sync ^ SYNC).count_ones();
        let inverted = (sync ^ SYNC ^ MASK).count_ones();
        if normal > 1 && inverted > 1 {
            return None;
        }
        let preamble = (self.history >> 15) as u32;
        let errors = (preamble ^ 0xaaaa_aaaa).count_ones();
        if errors.min(32 - errors) > 6 {
            return None;
        }
        if let Some(candidate) = self
            .candidates
            .iter_mut()
            .find(|candidate| !candidate.active)
        {
            candidate.active = true;
            candidate.inverted = inverted < normal;
            candidate.at = 0;
            candidate.pn = 0x7f;
            self.stats.syncs = self.stats.syncs.saturating_add(1);
        }
        None
    }
}

/// AP3's 24-row ragged matrix: first twelve rows have 28 cells, the rest 27.
const fn deinterleave(wire: usize) -> usize {
    if wire < 12 * 28 {
        wire / 28 + (wire % 28) * 24
    } else {
        let rest = wire - 12 * 28;
        12 + rest / 27 + (rest % 27) * 24
    }
}

/// CRC-16/X.25, reflected 0x1021 with initial/final all-ones, least significant byte first.
fn crc(data: &[u8]) -> u16 {
    let mut state = 0xffffu16;
    for &byte in data {
        state ^= u16::from(byte);
        for _ in 0..8 {
            state = (state >> 1) ^ if state & 1 != 0 { 0x8408 } else { 0 };
        }
    }
    !state
}

fn cost(soft: i8, bit: u8) -> i32 {
    let value = i32::from(soft);
    if bit != 0 {
        -value
    } else {
        value
    }
}

/// Four-state soft Viterbi; each step stores four survivor choices in one nibble.
/// State bit 0 is X1 (previous input), bit 1 is X2. AP2 sends G1 then G2.
fn decode(coded: &[i8; CODED_BITS]) -> Option<Header> {
    let mut survivor = [0u8; STEPS / 2];
    let mut metric = [0, 1_000_000, 1_000_000, 1_000_000];
    for step in 0..STEPS {
        let mut next = [0i32; 4];
        let mut choices = 0u8;
        for (state, value) in next.iter_mut().enumerate() {
            let input = (state & 1) as u8;
            let x1 = (state >> 1) as u8;
            let previous0 = usize::from(x1);
            let previous1 = previous0 | 2;
            let g1 = input ^ x1;
            let g2 = input;
            let a = metric[previous0] + cost(coded[2 * step], g1) + cost(coded[2 * step + 1], g2);
            let b = metric[previous1]
                + cost(coded[2 * step], g1 ^ 1)
                + cost(coded[2 * step + 1], g2 ^ 1);
            if b < a {
                *value = b;
                choices |= 1 << state;
            } else {
                *value = a;
            }
        }
        survivor[step / 2] |= choices << ((step & 1) * 4);
        metric = next;
    }
    let mut bytes = [0u8; 41];
    let mut state = 0usize; // two zero tail bits terminate the encoder at zero
    for step in (0..STEPS).rev() {
        if step < HEADER_BITS {
            bytes[step / 8] |= ((state & 1) as u8) << (step & 7);
        }
        let choices = survivor[step / 2] >> ((step & 1) * 4);
        state = (state >> 1) | (usize::from((choices >> state) & 1) << 1);
    }
    if state != 0 {
        return None;
    }
    let mut header = Header::from_bytes(&bytes)?;
    let mut corrected_bits = 0u16;
    let (mut x1, mut x2) = (0u8, 0u8);
    for step in 0..STEPS {
        let bit = if step < HEADER_BITS {
            (bytes[step / 8] >> (step & 7)) & 1
        } else {
            0
        };
        for (offset, encoded) in [bit ^ x1 ^ x2, bit ^ x2].into_iter().enumerate() {
            let soft = coded[2 * step + offset];
            if soft != 0 && (soft > 0) != (encoded != 0) {
                corrected_bits += 1;
            }
        }
        x2 = x1;
        x1 = bit;
    }
    header.corrected_bits = corrected_bits;
    Some(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x25_check_value_and_matrix_corners() {
        assert_eq!(crc(b"123456789"), 0x906e);
        for (wire, coded) in [
            (0, 0),
            (27, 648),
            (28, 1),
            (335, 659),
            (336, 12),
            (362, 636),
            (659, 647),
        ] {
            assert_eq!(deinterleave(wire), coded);
        }
        let mut seen = [false; CODED_BITS];
        for wire in 0..CODED_BITS {
            let index = deinterleave(wire);
            assert!(!seen[index]);
            seen[index] = true;
        }
        assert!(seen.into_iter().all(|v| v));
    }
}
