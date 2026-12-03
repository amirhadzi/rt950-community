//! Payload bit handling from Yaesu revision 1.02, Figures 4-12, 4-28 and 4-32.
use crate::Header;

/// One complete 100 ms frame, admitted by its CRC-valid FICH.
/// The CRC protects the FICH only, not the payload. `raw` contains the sliced
/// on-air bits, MSB first, including sync and the uncorrected encoded FICH.
/// Payload phase selection can differ from the phase that decoded `header`;
/// header quality counters describe that FICH decode, not every raw bit.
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
        let mut out = Voice {
            bits: [0; 49],
            corrected: 0,
            pad_ok: false,
        };
        let mut at = 0;
        (out.corrected, out.pad_ok) = Self::vd2_unit(&self.raw, index, |bit| {
            out.bits[at] = bit;
            at += 1;
        });
        Some(out)
    }

    /// Distance to the nearest repetition/padding codeword, only where the
    /// validated FICH identifies V/D2 speech. Tail bits are unprotected.
    /// This is a phase-selection aid, not a payload validity test or CRC.
    pub(crate) fn selection_distance(header: &Header, raw: &[u8; 120]) -> u16 {
        if header.frame_type != 1 || header.data_type != 2 {
            return 0;
        }
        let mut distance = 0;
        for index in 0..5 {
            let (corrected, pad_ok) = Self::vd2_unit(raw, index, |_| {});
            distance += u16::from(corrected) + u16::from(!pad_ok);
        }
        distance
    }

    fn vd2_unit(raw: &[u8; 120], index: usize, mut emit: impl FnMut(u8)) -> (u8, bool) {
        // Figure 4-12: each 144-bit section has 40 DCH then 104 voice bits.
        let start = 240 + index * 144 + 40;
        let mut pn = 0x1c9u16; // Figure 4-28, S08..S00 = 111001001.
        let mut ones = 0;
        let mut corrected = 0;
        let mut pad_ok = false;
        for i in 0..104 {
            // Figure 4-32: write four rows of 26 bits, transmit by column.
            let at = start + (i % 26) * 4 + i / 26;
            let wire = (raw[at / 8] >> (7 - at % 8)) & 1;
            let bit = wire ^ (pn as u8 & 1);
            let feedback = (pn ^ (pn >> 4)) & 1;
            pn = (pn >> 1) | (feedback << 8);
            if i < 81 {
                ones += bit;
                if i % 3 == 2 {
                    emit(u8::from(ones >= 2));
                    corrected += u8::from(ones == 1 || ones == 2);
                    ones = 0;
                }
            } else if i < 103 {
                emit(bit);
            } else {
                pad_ok = bit == 0;
            }
        }
        (corrected, pad_ok)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_distance_checks_redundancy_without_inventing_a_voice_crc() {
        // Independently generated with a Boolean PN shift register and
        // row/column traversal: one all-zero 49-bit voice unit on air.
        const ZERO: [u8; 13] = [
            0xf3, 0x19, 0x37, 0xda, 0x8c, 0x4c, 0x3b, 0xb9, 0x6b, 0x7f, 0x55, 0x0c, 0x63,
        ];
        let mut frame = Frame {
            header: Header::new([0x60, 5, 2, 0], false, 0, 0, 0),
            raw: [0; 120],
        };
        for unit in 0..5 {
            let start = 35 + unit * 18;
            frame.raw[start..start + 13].copy_from_slice(&ZERO);
        }
        assert_eq!(Frame::selection_distance(&frame.header, &frame.raw), 0);
        for unit in 0..5 {
            for plain_bit in 0..104 {
                let mut damaged = frame;
                let at = 280 + unit * 144 + (plain_bit % 26) * 4 + plain_bit / 26;
                damaged.raw[at / 8] ^= 1 << (7 - at % 8);
                let expected = u16::from(plain_bit < 81 || plain_bit == 103);
                assert_eq!(
                    Frame::selection_distance(&damaged.header, &damaged.raw),
                    expected
                );
            }
        }
        // Three flipped bits form another valid repetition codeword. A zero
        // score therefore must not be interpreted as CRC-validated speech.
        for plain_bit in 0..3 {
            let at = 280 + plain_bit * 4;
            frame.raw[at / 8] ^= 1 << (7 - at % 8);
        }
        assert_eq!(Frame::selection_distance(&frame.header, &frame.raw), 0);
        assert_eq!(frame.vd2_voice(0).unwrap().bits[0], 1);

        frame.raw.fill(0xff);
        for fi in [0, 2, 3] {
            frame.header.frame_type = fi;
            assert_eq!(Frame::selection_distance(&frame.header, &frame.raw), 0);
        }
        frame.header.frame_type = 1;
        for dt in [0, 1, 3] {
            frame.header.data_type = dt;
            assert_eq!(Frame::selection_distance(&frame.header, &frame.raw), 0);
        }
    }
}
