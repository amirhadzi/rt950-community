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
    upocsag::bch::correct(cw.reverse_bits()).map(|(c, n)| (c.reverse_bits() & INFO, n))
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
