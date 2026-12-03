//! Payload bit handling from Yaesu revision 1.02, Figures 4-12, 4-28 and 4-32.
use crate::Header;

/// One complete 100 ms frame, admitted by its CRC-valid FICH.
/// The CRC protects the FICH only, not the payload. `raw` contains the sliced
/// on-air bits, MSB first, including sync and the uncorrected encoded FICH.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub header: Header,
    pub raw: [u8; 120],
}

/// One 20 ms V/D2 vocoder input, in the encoder's original bit order.
/// No speech synthesis or concealment is performed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice {
    /// Unpacked bits, each zero or one, suitable for a 49-bit AMBE+2 decoder.
    pub bits: [u8; 49],
    /// Number of triplets with a minority bit (0..27). Two errors in a
    /// triplet cannot be detected, so this is not a measured error rate.
    pub corrected: u8,
    /// The final fixed bit was zero after dewhitening. No voice CRC exists.
    pub pad_ok: bool,
}

impl Frame {
    /// Units 0..4 are chronological. Other frame/data types and invalid
    /// indices return None. Header and terminator payloads are not voice.
    pub fn vd2_voice(&self, index: usize) -> Option<Voice> {
        if self.header.frame_type != 1 || self.header.data_type != 2 || index >= 5 {
            return None;
        }
        // Figure 4-12: each 144-bit section has 40 DCH then 104 voice bits.
        let start = 240 + index * 144 + 40;
        let mut decoded = [0u8; 104];
        let mut pn = 0x1c9u16; // Figure 4-28, S08..S00 = 111001001.
        for (i, bit) in decoded.iter_mut().enumerate() {
            // Figure 4-32: write four rows of 26 bits, transmit by column.
            let at = start + (i % 26) * 4 + i / 26;
            let wire = (self.raw[at / 8] >> (7 - at % 8)) & 1;
            *bit = wire ^ (pn as u8 & 1);
            let feedback = (pn ^ (pn >> 4)) & 1;
            pn = (pn >> 1) | (feedback << 8);
        }
        let mut out = Voice {
            bits: [0; 49],
            corrected: 0,
            pad_ok: decoded[103] == 0,
        };
        for (i, triplet) in decoded[..81].as_chunks::<3>().0.iter().enumerate() {
            let ones = triplet[0] + triplet[1] + triplet[2];
            out.bits[i] = u8::from(ones >= 2);
            out.corrected += u8::from(ones == 1 || ones == 2);
        }
        out.bits[27..].copy_from_slice(&decoded[81..103]);
        Some(out)
    }
}

pub(crate) struct Wire {
    pub(crate) bytes: [u8; 120],
    // Zero is idle, 20..480 means symbols collected (including sync).
    pub(crate) symbols: u16,
    pub(crate) residual: u32,
}

impl Wire {
    pub(crate) const fn new() -> Self {
        Self {
            bytes: [0; 120],
            symbols: 0,
            residual: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.symbols = 0;
        self.residual = 0;
    }

    pub(crate) fn collecting(&self) -> bool {
        self.symbols >= 20 && self.symbols < 480
    }

    pub(crate) fn start(&mut self, history: &[i16; 20], at: usize, offset: i32, unit: i32) {
        self.reset();
        for i in 0..20 {
            self.push(history[(at + i) % 20], offset, unit);
        }
    }

    pub(crate) fn push(&mut self, sample: i16, offset: i32, unit: i32) {
        let normal = (i32::from(sample) - offset) * unit.signum();
        let pair = if normal >= 0 {
            u8::from(normal >= 2 * unit.abs())
        } else {
            2 | u8::from(normal <= -2 * unit.abs())
        };
        let level = match pair {
            0 => 1,
            1 => 3,
            2 => -1,
            _ => -3,
        };
        let error = (normal - level * unit.abs()).unsigned_abs();
        self.residual = self
            .residual
            .saturating_add(error * 32 / unit.unsigned_abs());
        let symbol = usize::from(self.symbols);
        // Every byte is replaced, including the first dibit, before use.
        if symbol % 4 == 0 {
            self.bytes[symbol / 4] = 0;
        }
        self.bytes[symbol / 4] |= pair << (6 - 2 * (symbol % 4));
        self.symbols += 1;
    }
}
