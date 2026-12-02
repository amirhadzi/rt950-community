//! Known receive waveforms, starting at the ADC sample boundary. One block at a time keeps the
//! bench handset responsive and uses the existing decoder slot. No DAC or RF transmitter is used.

use super::fixture::FIFO;
use crate::audio::{Decim, ADC_HZ, BLOCK_OUT};
use crate::decoders::{Decoder, Found, Page};

// Packed FLEX S1600L2, cycle 2 frame 17, one alphanumeric page for 1234567, "RT950 FLEX RX 42".
// The rest of the 375 bytes are 0x55 (interleaved all-zero and all-one idle codewords).
static FLEX_START: [u8; 86] = [
    0xaa, 0xaa, 0xaa, 0xaa, 0x78, 0xf3, 0x59, 0x39, 0x55, 0x55, 0x87, 0x0c,
    0xa6, 0xc6, 0xd4, 0x88, 0x06, 0xcf, 0xae, 0xd8, 0x45, 0x12, 0x7b, 0xc5,
    0xc0, 0xf9, 0x1c, 0x2c, 0x06, 0x31, 0x64, 0x2a, 0x46, 0x41, 0x9d, 0x54,
    0x0b, 0x60, 0x20, 0x6a, 0x42, 0x0c, 0x05, 0x4a, 0x7b, 0xb8, 0x05, 0x89,
    0x25, 0x1c, 0xa6, 0xef, 0x20, 0x1f, 0x5b, 0x15, 0x95, 0x55, 0x15, 0xd5,
    0x55, 0x95, 0x15, 0x55, 0x15, 0x95, 0xd5, 0x55, 0x95, 0x55, 0x55, 0x15,
    0x15, 0x15, 0x95, 0x15, 0x55, 0xd5, 0xd5, 0x15, 0x15, 0x15, 0x55, 0xd5,
    0xd5, 0xd5,
];

fn flex_byte(i: usize) -> u8 {
    FLEX_START.get(i).copied().unwrap_or(0x55)
}

fn pocsag_byte(i: usize) -> u8 {
    static SYNC: [u8; 4] = super::SYNC_BYTES;
    match i {
        0..72 => 0xaa, // 576-bit alternating preamble
        72..76 => SYNC[i - 72],
        _ => FIFO[(i - 76) / 2].to_le_bytes()[(i - 76) % 2],
    }
}

pub struct Replay {
    pub baud: u16,
    pub freq: crate::freq::Freq10,
    bit: usize,
    quiet_before: u16,
    quiet_after: u16,
    left: u8,
    per_bit: u8,
    level: u16,
    coupling_450: i32,
    coupling_220: i32,
    lowpass_3100: i32,
    #[cfg(test)]
    clean: bool,
    count: u8,
    page: Option<Page>,
}

impl Replay {
    pub fn new(freq: crate::freq::Freq10, baud: u16) -> Option<Self> {
        if !matches!(baud, 1200 | 1600 | 2400) { return None; }
        // The ADC is already sampling the channel when an RF burst arrives, and keeps sampling
        // while the last symbol clears the filters. Match the reference recordings' 200 ms guards.
        let guard = (ADC_HZ / 5) as u16;
        Some(Self { baud, freq, bit: 0, quiet_before: guard, quiet_after: guard,
                    left: 0, per_bit: (ADC_HZ / u32::from(baud)) as u8,
                    level: 2048, coupling_450: 0, coupling_220: 0, lowpass_3100: 0,
                    #[cfg(test)]
                    clean: false,
                    count: 0, page: None })
    }

    fn symbol_sample(&mut self) -> Option<u16> {
        if self.left == 0 {
            let i = self.bit / 8;
            let data_bytes = if self.baud == 1600 { 375 } else { 76 + FIFO.len() * 2 };
            if i >= data_bytes + 1 { return None; }
            let b = if i == data_bytes { 0xaa } // let the final symbol clear the ADC filter
                else if self.baud == 1600 { flex_byte(i) } else { pocsag_byte(i) };
            self.level = if b & (0x80 >> (self.bit % 8)) != 0 { 2432 } else { 1664 };
            self.left = self.per_bit;
            self.bit += 1;
        }
        self.left -= 1;
        Some(self.level)
    }

    fn sample(&mut self) -> Option<u16> {
        if self.quiet_before != 0 {
            self.quiet_before -= 1;
            return Some(2048);
        }
        let level = match self.symbol_sample() {
            Some(level) => level,
            None if self.quiet_after != 0 => {
                self.quiet_after -= 1;
                2048
            }
            None => return None,
        };
        #[cfg(test)]
        if self.clean { return Some(level); }
        // Model normal BK EARO at the ADC pin: two coupling poles and a voice-band low pass.
        // Q6 counts, with Q12 pole coefficients round((1 - exp(-2 pi f / 48000)) * 4096).
        // Poles receive signed discriminator levels; the ADC bias is added after the filters.
        let mut x = (i32::from(level) - 2048) << 6;
        self.coupling_450 += ((x - self.coupling_450) * 234 + 2048) >> 12;
        x -= self.coupling_450;
        self.coupling_220 += ((x - self.coupling_220) * 116 + 2048) >> 12;
        x -= self.coupling_220;
        self.lowpass_3100 += ((x - self.lowpass_3100) * 1366 + 2048) >> 12;
        Some((2048 + ((self.lowpass_3100 + 32) >> 6)) as u16)
    }

    /// Supply one DMA half of generated ADC counts to the production decimator and decoder.
    /// Returns true once all samples have been consumed.
    #[inline(never)]
    pub fn block(&mut self, dec: &mut Decim, slot: &mut Decoder) -> bool {
        let mut buf = [0i16; BLOCK_OUT];
        let mut k = 0;
        while k < buf.len() {
            let Some(adc) = self.sample() else { break };
            dec.push(adc, |x| { buf[k] = x; k += 1; });
        }
        slot.push_pager(&buf[..k], &mut |f| {
            if let Found::Page(page) = f {
                self.count = self.count.saturating_add(1);
                self.page = Some(page);
            }
        });
        k < buf.len()
    }

    /// Only send the decoder's own page when the entire fixture produced the expected result.
    pub fn verified_page(&self) -> Option<Page> {
        let expected: &[u8] = if self.baud == 1600 { b"RT950 FLEX RX 42" } else { b"RT950 RX TEST 42" };
        self.page.filter(|p| self.count == 1 && p.baud == self.baud && p.capcode == 1_234_567
            && (self.baud == 1600 || p.function == 3) && !p.numeric && p.text() == expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decoders::Claim, msg::DecoderKind};

    #[test]
    fn flex_fixture_matches_encoder() {
        let m = uflex::encode::Msg { address: uflex::Address::from_capcode(1_234_567).unwrap(),
            content: uflex::encode::Content::alpha(b"RT950 FLEX RX 42") };
        let words = uflex::encode::phase(&[m]).unwrap();
        let mut n = 0;
        uflex::encode::frame(uflex::Mode::S1600L2, 2, 17, &[words], |s| {
            assert_eq!(s != 0, flex_byte(n / 8) & (0x80 >> (n % 8)) != 0, "symbol {n}");
            n += 1;
        });
        assert_eq!(n, 3000);
    }

    fn check_replay(clean: bool) {
        for baud in [1200, 1600, 2400] {
            let mut fixture = Replay::new(15_302_500, baud).unwrap();
            fixture.clean = clean;
            let mut slot = Decoder::Off;
            slot.set(Claim::None, DecoderKind::Pager(baud));
            if clean { slot.set_pager_coupled(false); }
            let mut dec = if baud == crate::pagerrx::FLEX { Decim::wide() } else { Decim::new() };
            assert!(fixture.verified_page().is_none());
            while !fixture.block(&mut dec, &mut slot) {}
            assert!(fixture.verified_page().is_some(), "baud {baud}, got {:?}", fixture.page);
        }
    }

    #[test]
    fn pager_audio_replay_recovers_each_known_page() {
        check_replay(false);
    }

    #[test]
    fn pager_audio_replay_recovers_clean_flat_input() {
        check_replay(true);
    }
}
