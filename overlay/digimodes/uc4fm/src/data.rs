//! The data channel (DCH): the callsigns and data bytes that travel beside the voice.
//! Yaesu revision 1.02, section 4.5 (2) with Figures 4-27, 4-30 and 4-31; where the channel
//! sits in each frame is Figures 4-7, 4-8, 4-12 and 4-15.
//!
//! A unit is whitened with PN(9,5), given a CRC16 and four zero tail bits, coded with the
//! same K=5 rate 1/2 code as the FICH, and its dibits are interleaved twenty deep. Figure 4-27
//! draws the whitening last; on the air the CRC covers the whitened bytes. Every frame of a
//! public recording checks that way and none the other way.
use crate::fec::{crc, OUTPUT};
use crate::Frame;

/// One CRC-checked unit of the data channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    /// The first `len` bytes are the unit; the rest are zero.
    pub bytes: [u8; 20],
    /// 10 in a V/D type 2 communication frame, 20 everywhere else.
    pub len: u8,
    /// On-air bits the decoder's chosen path disagrees with (saturating).
    pub corrected: u8,
}

/// The decoder's survivor columns, kept by the caller so that no frame needs them on a stack.
pub struct Scratch([u16; 180]);

impl Scratch {
    pub const fn new() -> Self {
        Self([0; 180])
    }
}

impl Default for Scratch {
    fn default() -> Self {
        Self::new()
    }
}

impl Frame {
    /// The frame's data-channel unit. `second` asks for DCH-2 of a header, terminator or
    /// Data FR frame. None when the frame carries no such channel, or its CRC fails.
    /// What the bytes mean depends on the frame type and number (Tables 4-2 to 4-5).
    pub fn data(&self, scratch: &mut Scratch, second: bool) -> Option<Unit> {
        // Bits of the channel in each of the five 144-bit sections, and where they start.
        let (piece, offset) = match (self.header.frame_type, self.header.data_type) {
            (1, 2) if !second => (40, 0),
            (1, 0) if !second => (72, 0),
            (1, 0 | 2 | 3) | (3, _) => return None,
            _ => (72, if second { 72 } else { 0 }),
        };
        let width = piece / 8; // dibits in a row of the interleave: 5 or 9
        let steps = width * 20;
        let air = |bit: usize| {
            let at = 240 + 144 * (bit / piece) + offset + bit % piece;
            (self.raw[at / 8] >> (7 - at % 8)) & 1
        };
        // The trellis of fec.rs with hard decisions: a state is the last four input bits,
        // the newest lowest.
        let mut metric = [30_000u16; 16];
        metric[0] = 0;
        for (t, column) in scratch.0[..steps].iter_mut().enumerate() {
            // Rows are written left to right and sent column by column.
            let at = 2 * ((t % width) * 20 + t / width);
            let pair = (air(at) << 1) | air(at + 1);
            let mut next = [0u16; 16];
            let mut decisions = 0;
            for (state, slot) in next.iter_mut().enumerate() {
                let input = state & 1;
                let p0 = state >> 1;
                let p1 = p0 | 8;
                let m0 = metric[p0] + (OUTPUT[(p0 << 1) | input] ^ pair).count_ones() as u16;
                let m1 = metric[p1] + (OUTPUT[(p1 << 1) | input] ^ pair).count_ones() as u16;
                if m1 < m0 {
                    *slot = m1;
                    decisions |= 1 << state;
                } else {
                    *slot = m0;
                }
            }
            metric = next;
            *column = decisions;
        }
        // The four zero tail bits require final state zero.
        let len = (steps - 4) / 8 - 2;
        let mut body = [0u8; 22];
        let mut state = 0usize;
        for bit in (0..steps).rev() {
            if bit < steps - 4 {
                body[bit / 8] |= ((state & 1) as u8) << (7 - bit % 8);
            }
            state = (state >> 1) | (usize::from((scratch.0[bit] >> state) & 1) << 3);
        }
        if crc(&body[..len]) != u16::from_be_bytes([body[len], body[len + 1]]) {
            return None;
        }
        let mut unit = Unit {
            bytes: [0; 20],
            len: len as u8,
            corrected: metric[0].min(255) as u8,
        };
        let mut pn = 0x1c9u16; // Figure 4-28, as for the voice channel
        for (out, &byte) in unit.bytes.iter_mut().zip(&body[..len]) {
            let mut mask = 0;
            for _ in 0..8 {
                mask = (mask << 1) | (pn as u8 & 1);
                pn = (pn >> 1) | (((pn ^ (pn >> 4)) & 1) << 8);
            }
            *out = byte ^ mask;
        }
        Some(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Header;
    use std::vec::Vec;

    // The transmit side, written from the figures with shift registers and a plain loop for
    // the interleave: nothing here is shared with the decoder.
    fn whiten(unit: &[u8]) -> Vec<u8> {
        let mut pn = [1u8, 1, 1, 0, 0, 1, 0, 0, 1]; // S08..S00
        unit.iter()
            .map(|&byte| {
                let mut white = 0;
                for i in 0..8 {
                    let out = pn[8];
                    let feedback = pn[8] ^ pn[4];
                    pn.rotate_right(1);
                    pn[0] = feedback;
                    white |= (((byte >> (7 - i)) & 1) ^ out) << (7 - i);
                }
                white
            })
            .collect()
    }

    /// CRC, tail, code and interleave: the channel's on-air bits.
    fn code(body: &[u8]) -> Vec<u8> {
        let mut body = body.to_vec();
        let mut register = 0u16;
        for &byte in &body {
            for i in 0..8 {
                let top = (register >> 15) ^ u16::from((byte >> (7 - i)) & 1);
                register <<= 1;
                if top != 0 {
                    register ^= 0x1021;
                }
            }
        }
        body.extend_from_slice(&(!register).to_be_bytes());
        let mut bits = Vec::new();
        for &byte in &body {
            for i in 0..8 {
                bits.push((byte >> (7 - i)) & 1);
            }
        }
        bits.extend_from_slice(&[0; 4]);
        let mut delay = [0u8; 4]; // D, D^2, D^3, D^4
        let mut dibits = Vec::new();
        for &bit in &bits {
            dibits.push((bit ^ delay[2] ^ delay[3], bit ^ delay[0] ^ delay[1] ^ delay[3]));
            delay.rotate_right(1);
            delay[0] = bit;
        }
        let width = dibits.len() / 20;
        let mut air = Vec::new();
        for column in 0..width {
            for row in 0..20 {
                let (g1, g2) = dibits[row * width + column];
                air.extend_from_slice(&[g1, g2]);
            }
        }
        air
    }

    fn frame(fi: u8, dt: u8, first: &[u8], second: Option<&[u8]>) -> Frame {
        let mut raw = [0u8; 120];
        for (air, offset) in [(Some(first), 0), (second, 72)] {
            let Some(air) = air else { continue };
            let piece = air.len() / 5;
            for (bit, &value) in air.iter().enumerate() {
                let at = 240 + 144 * (bit / piece) + offset + bit % piece;
                raw[at / 8] |= value << (7 - at % 8);
            }
        }
        Frame {
            header: Header::new([fi << 6, 0, dt, 0], false, 0, 0, 0),
            raw,
        }
    }

    fn unit(bytes: &[u8]) -> Option<Unit> {
        let mut out = Unit {
            bytes: [0; 20],
            len: bytes.len() as u8,
            corrected: 0,
        };
        out.bytes[..bytes.len()].copy_from_slice(bytes);
        Some(out)
    }

    fn flip(frame: &mut Frame, at: usize) {
        frame.raw[at / 8] ^= 1 << (7 - at % 8);
    }

    #[test]
    fn whitening_is_the_figures_sequence() {
        // Zero bytes ahead of the CRC come back as PN(9,5) from 111001001 itself.
        let mut scratch = Scratch::new();
        let sequence = [0x93, 0xd7, 0x51, 0x21, 0x9c, 0x2f, 0x6c, 0xd0, 0xef, 0x0f];
        assert_eq!(frame(1, 2, &code(&[0; 10]), None).data(&mut scratch, false), unit(&sequence));
        assert_eq!(whiten(&[0; 10]), sequence);
    }

    #[test]
    fn every_frame_type_gives_its_channels_and_no_others() {
        let mut scratch = Scratch::new();
        let ten = *b"N0TEST   7";
        let twenty = *b"CQCQCQ    N0TEST    ";
        let other = *b"ZZ9ZZZ-NDXZZ9ZZZ-GW ";
        let vd2 = frame(1, 2, &code(&whiten(&ten)), None);
        assert_eq!(vd2.data(&mut scratch, false), unit(&ten));
        assert_eq!(vd2.data(&mut scratch, true), None);
        let vd1 = frame(1, 0, &code(&whiten(&twenty)), None);
        assert_eq!(vd1.data(&mut scratch, false), unit(&twenty));
        assert_eq!(vd1.data(&mut scratch, true), None);
        for (fi, dt) in [(0, 0), (0, 2), (0, 3), (2, 2), (1, 1)] {
            let both = frame(fi, dt, &code(&whiten(&twenty)), Some(&code(&whiten(&other))));
            assert_eq!(both.data(&mut scratch, false), unit(&twenty));
            assert_eq!(both.data(&mut scratch, true), unit(&other));
        }
        for second in [false, true] {
            for (fi, dt) in [(1, 3), (3, 2)] {
                let none = frame(fi, dt, &code(&whiten(&twenty)), Some(&code(&whiten(&other))));
                assert_eq!(none.data(&mut scratch, second), None);
            }
        }
    }

    #[test]
    fn scattered_errors_are_corrected_and_counted_and_damage_is_refused() {
        let mut scratch = Scratch::new();
        let ten = *b"N0TEST   7";
        let clean = frame(1, 2, &code(&whiten(&ten)), None);
        // Two wrong bits in every 40-bit section, which the interleave keeps at least ten
        // trellis steps apart.
        let mut damaged = clean;
        for section in 0..5 {
            for bit in [8 * section + 1, 8 * section + 4] {
                flip(&mut damaged, 240 + 144 * section + bit);
            }
        }
        let mut expected = unit(&ten);
        expected.as_mut().unwrap().corrected = 10;
        assert_eq!(damaged.data(&mut scratch, false), expected);
        // The voice bits are no part of the channel.
        let mut voice = clean;
        for at in 280..384 {
            flip(&mut voice, at);
        }
        assert_eq!(voice.data(&mut scratch, false), unit(&ten));
        // Two whole sections inverted, and bits that are nothing but noise: no unit.
        let mut burst = clean;
        for at in (240..280).chain(384..424) {
            flip(&mut burst, at);
        }
        assert_eq!(burst.data(&mut scratch, false), None);
        let mut seed = 0x2545_f491u32;
        for _ in 0..200 {
            let mut noise = clean;
            for byte in &mut noise.raw[30..] {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *byte = seed as u8;
            }
            assert_eq!(noise.data(&mut scratch, false), None);
        }
    }
}
