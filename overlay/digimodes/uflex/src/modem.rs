//! The BK4829's own FSK modem as a source of FLEX bits: a bench aid, untried on a radio.
//!
//! The modem is two-level. It wants a preamble of dotting and then a sync word of four bytes, and hands over
//! the bytes that follow. A FLEX frame's sync part fits, and is sent at 1600 bit/s on two levels whatever the
//! frame's own speed: 32 bits of dotting, the 32-bit word "A" (a 16-bit pattern naming the mode, then 16 fixed
//! bits), 16 bits of dotting, word "A" inverted, the frame information word. So the modem can find the frames of
//! every mode and say which they are, though it can only go on to read the blocks of a 1600 bit/s one.
//!
//! Two sync words to try on a Ferrite bench build (`fsk rx 1600 nocrc sync=HEX pre=4`, then `fsk` for the 32
//! bytes after the last sync):
//! - a mode's word "A" ([`sync_word`]: `78f35939` for 1600 bit/s), straight after the dotting;
//! - [`MARKER`] (`59395555`), the 32 bits after any mode's pattern: one sync word for every mode, but with the
//!   pattern between the dotting and it.
//!
//! [`capture`] reads what came after either. It says whether it is FLEX's, which way round the modem hands its
//! bytes over, the mode, and which cycle and frame it was. It reads nothing of the blocks: no address, no message.

use crate::{code, Mode, SYNC_CODES, SYNC_MARKER};

/// A mode's word "A" (its pattern from [`SYNC_CODES`]) as a modem's four sync bytes, the first sent first;
/// `inverted` for a signal the other way up.
pub const fn sync_word(pattern: u16, inverted: bool) -> [u8; 4] {
    let a = (pattern as u32) << 16 | SYNC_MARKER >> 16;
    (if inverted { !a } else { a }).to_be_bytes()
}

/// Word "A" for 1600 bit/s on two levels, and for such a signal the other way up.
pub const SYNC_1600: [u8; 4] = sync_word(0x78F3, false);
pub const SYNC_1600_INVERTED: [u8; 4] = sync_word(0x78F3, true);
/// The 32 bits after any mode's pattern ([`SYNC_MARKER`]) as sync bytes.
pub const MARKER: [u8; 4] = SYNC_MARKER.to_be_bytes();

/// Sync 2 at 1600 bit/s as this crate's encoder sends it: 4 bits of dotting and a 16-bit pattern, then both
/// inverted.
const SYNC2: [u8; 5] = [0xAE, 0xD8, 0x45, 0x12, 0x7B];

/// The bytes after a modem's sync, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capture {
    /// The sync word was [`MARKER`], not a word "A": the bytes start at word "A" inverted.
    pub after_marker: bool,
    /// The bytes read right with each pair the other way round: the modem's words came low byte first.
    pub swapped: bool,
    /// The bytes read right with every bit inverted.
    pub inverted: bool,
    /// The mode word "A" inverted names.
    pub mode: Mode,
    /// How many of the bits before the frame information word (`tail_bits` of them: 48 after a word "A", 32
    /// after the marker) are not what FLEX sends there. A few is a frame with bit errors; half is not FLEX.
    pub tail_errors: u8,
    pub tail_bits: u8,
    /// The frame information word when it is one: the cycle, the frame, and the bits corrected in it.
    pub frame: Option<(u8, u8, u8)>,
    /// For a 1600 bit/s frame, how many of sync 2's 40 bits differ from what this crate's encoder sends there;
    /// `None` for the other modes (their sync 2 is not at the modem's speed) or when the capture ends before it.
    pub sync2_errors: Option<u8>,
}

impl Capture {
    /// The sync part is FLEX's: at most one bit in eight wrong before the frame information word, and that word
    /// one.
    pub fn is_flex(&self) -> bool {
        self.tail_errors <= self.tail_bits / 8 && self.frame.is_some()
    }
}

/// Reads the bytes a modem caught after its sync word, in the order it reported them. Tries both sync words,
/// both byte orders, both polarities and every mode, and keeps what fits the bits before the frame information
/// word best. `None` if there are fewer than the 8 bytes that word ends at after the marker.
pub fn capture(bytes: &[u8]) -> Option<Capture> {
    let mut best: Option<Capture> = None;
    for (after_marker, swapped, inverted) in
        [(false, false, false), (false, true, false), (false, false, true), (false, true, true), (true, false, false), (true, true, false), (true, false, true), (true, true, true)]
    {
        // where word "A" inverted starts: after the 16 bits of dotting, or at once
        let at = if after_marker { 0 } else { 2 };
        if bytes.len() < at + 8 {
            continue;
        }
        let byte = |i: usize| {
            let j = if swapped && (i ^ 1) < bytes.len() { i ^ 1 } else { i };
            bytes[j] ^ if inverted { 0xFF } else { 0 }
        };
        let errors = |from: usize, want: &[u8]| want.iter().enumerate().map(|(k, w)| (byte(from + k) ^ w).count_ones()).sum::<u32>() as u8;
        let dotting = if after_marker { 0 } else { errors(0, &[0x55, 0x55]) };
        for &(pattern, mode) in &SYNC_CODES {
            let tail_errors = dotting + errors(at, &sync_word(pattern, true));
            let tail_bits = if after_marker { 32 } else { 48 };
            // the better fit is the one with the smaller share of wrong bits
            if best.is_some_and(|b| b.tail_errors as u32 * tail_bits as u32 <= tail_errors as u32 * b.tail_bits as u32) {
                continue;
            }
            // The frame information word: its first bit sent is the top bit of its first byte and bit 0 of the
            // codeword.
            let word = (0..32).fold(0u32, |w, n| w | ((byte(at + 4 + n / 8) as u32 >> (7 - n % 8)) & 1) << n);
            let frame = code::correct(word)
                .filter(|&(info, _)| code::checked(info) && (info >> 4) & 0xF < 15)
                .map(|(info, fixed)| (((info >> 4) & 0xF) as u8, ((info >> 8) & 0x7F) as u8, fixed));
            let sync2_errors = (matches!(mode, Mode::S1600L2) && bytes.len() >= at + 13).then(|| errors(at + 8, &SYNC2));
            best = Some(Capture { after_marker, swapped, inverted, mode, tail_errors, tail_bits, frame, sync2_errors });
        }
    }
    best
}
