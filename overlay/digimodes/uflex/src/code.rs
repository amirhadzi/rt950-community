//! FLEX's codeword and check sums.
//!
//! A codeword is 32 bits: 21 information bits (i0 to i20, i0 sent first), 10 check bits, 1 even parity bit. The
//! code is POCSAG's BCH(31,21), generator x^10 + x^9 + x^8 + x^6 + x^5 + x^3 + 1, with the information bits as
//! the polynomial's top terms. POCSAG sends its codeword's top bit first and holds it that way round; FLEX's words
//! are held here with the first bit sent in bit 0, so a FLEX codeword is a POCSAG codeword with its bits reversed
//! and [`upocsag::bch`] does the work.
//!
//! The words that steer a frame (the frame information word, the block information word, the vectors) carry a
//! 4-bit check in i0 to i3: with it, the word's 4-bit groups add up to 15 in their low four bits.

/// The 21 information bits of a word.
pub const INFO: u32 = 0x1F_FFFF;

/// A codeword from its 21 information bits: bit 0 is sent first.
pub const fn encode(info: u32) -> u32 {
    upocsag::bch::encode((info & INFO).reverse_bits() >> 11).reverse_bits()
}

/// A received codeword's information bits with up to two bit errors corrected, and how many were; `None` if it
/// cannot be corrected.
pub fn correct(cw: u32) -> Option<(u32, u8)> {
    correct_codeword(cw).map(|(c, n)| (c & INFO, n))
}

fn correct_codeword(cw: u32) -> Option<(u32, u8)> {
    upocsag::bch::correct(cw.reverse_bits()).map(|(c, n)| (c.reverse_bits(), n))
}

/// The unique minimum-cost BCH word among the tested Chase candidates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoftWord {
    /// Corrected 21 information bits in FLEX order.
    pub info: u32,
    /// Sum of the magnitudes of the original samples whose hard bits changed.
    pub cost: u32,
    /// Number of changed bits, including parity.
    pub changed: u8,
}

/// Decode 32 signed measurements in transmission order. A positive sample represents one.
/// Tries all assignments to the `WEAK` least reliable positions (0 to 8 inclusive), then
/// applies the same two-error BCH decoder as [`correct`]. Ties when choosing weak positions
/// go to the earlier transmitted bit. A common scale factor on all samples preserves the cost ordering.
///
/// Returns `None` for a fully erased word, no legal candidate, or equal best costs for
/// distinct candidates. A caller must check the chosen word's protocol fields and the
/// complete message checksum. Those checks never influence this word selection.
pub fn correct_soft<const WEAK: usize>(samples: &[i16; 32]) -> Option<SoftWord> {
    const { assert!(WEAK <= 8) };
    if samples.iter().all(|&s| s == 0) {
        return None;
    }
    let mut hard = 0u32;
    for (i, &sample) in samples.iter().enumerate() {
        hard |= u32::from(sample > 0) << i;
    }

    let mut weak_bits = [0u32; WEAK];
    let mut used = 0u32;
    for mask in &mut weak_bits {
        let mut weakest = None;
        for (i, &sample) in samples.iter().enumerate() {
            if used & (1 << i) == 0 && weakest.is_none_or(|(_, mag)| sample.unsigned_abs() < mag) {
                weakest = Some((i, sample.unsigned_abs()));
            }
        }
        *mask = 1 << weakest?.0;
        used |= *mask;
    }

    let mut best: Option<SoftWord> = None;
    let mut tied = false;
    let mut trial_word = hard;
    for trial in 0..1usize << WEAK {
        // Consecutive Gray-code trials differ at the position of the lowest set bit of trial.
        if trial != 0 {
            trial_word ^= weak_bits[trial.trailing_zeros() as usize];
        }
        let Some((word, _)) = correct_codeword(trial_word) else { continue };
        let info = word & INFO;
        if best.is_some_and(|b| b.info == info) {
            continue;
        }
        let difference = word ^ hard;
        let mut flips = difference;
        let mut cost = 0;
        while flips != 0 {
            cost += u32::from(samples[flips.trailing_zeros() as usize].unsigned_abs());
            flips &= flips - 1;
        }
        if best.is_none_or(|b| cost < b.cost) {
            best = Some(SoftWord { info, cost, changed: difference.count_ones() as u8 });
            tied = false;
        } else if best.is_some_and(|b| cost == b.cost) {
            tied = true;
        }
    }
    best.filter(|_| !tied)
}

/// The sum of an information word's 4-bit groups (i0 to i3, i4 to i7 and so on; the last is i20 alone).
const fn nibbles(w: u32) -> u32 {
    (w & 0xF) + ((w >> 4) & 0xF) + ((w >> 8) & 0xF) + ((w >> 12) & 0xF) + ((w >> 16) & 0xF) + ((w >> 20) & 1)
}

/// Whether an information word's 4-bit check (i0 to i3) holds.
pub const fn checked(w: u32) -> bool {
    nibbles(w) & 0xF == 0xF
}

/// An information word with its 4-bit check filled in (whatever i0 to i3 held).
pub const fn with_check(w: u32) -> u32 {
    let w = w & INFO & !0xF;
    w | (0xF - (nibbles(w) & 0xF))
}

/// The sum the message checks are made of: an information word as three groups, i0 to i7, i8 to i15 and i16 to
/// i20.
pub const fn groups(w: u32) -> u32 {
    (w & 0xFF) + ((w >> 8) & 0xFF) + ((w >> 16) & 0x1F)
}
