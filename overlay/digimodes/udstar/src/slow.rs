//! Slow data: the 24 data bits that follow each 72-bit voice frame of a DV transmission.
//! JARL STD 6.0, section 4.1.2 (frames, resynchronisation, last frame), chapter 6 (mini-headers)
//! and Ap1 (scrambler, bit order).
//!
//! Every 21st data frame is the resynchronisation pattern. Between two of them twenty data
//! frames carry ten six-byte blocks; the first byte of a block is its mini-header. Nothing in
//! a block is error-protected: what the bytes mean, and whether to believe them, is the
//! caller's business (D-PRS text carries its own CRC, a resent header its own, a message none).

/// One six-byte block of slow data, as transmitted after descrambling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// The mini-header: `0x31..=0x35` simple data with that many valid bytes (GPS and D-PRS
    /// text), `0x40..=0x43` a quarter of the 20-character message, `0x51..=0x55` bytes of the
    /// radio header sent again, `0xC2` the code squelch digits.
    pub mini: u8,
    pub bytes: [u8; 5],
}

/// What the receiver reports with the `data` feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A complete radio header that passed its CRC.
    Header(crate::Header),
    /// A block from twenty data frames that had the resynchronisation pattern before them and
    /// the pattern, or the last frame, after them. Blocks are held until that is known, so they
    /// arrive up to 420 ms late and none comes from a stretch that lost its place.
    Block(Block),
    /// Acquisition without a header, or a missing expected sync. Discard partial assemblies
    /// and station association before accepting further blocks; completed UI history may stay.
    Gap,
    /// The last frame's pattern, or the resynchronisation pattern twice missing.
    End,
}

const FRAME: u16 = 96; // 72 voice bits, then 24 data bits
const SUPERFRAME: u16 = 21 * FRAME;
/// "101010101011010001101000", the first bit sent in the top place.
const SYNC: u32 = 0xaa_b468;
/// The last frame: 32 alternating bits, "000100110101111" and a zero.
const LAST: u64 = 0xaaaa_aaaa_135e;
const LAST_MASK: u64 = 0xffff_ffff_ffff;
/// Ap1's scrambler started afresh for each data frame, packed as the bytes are (first bit lowest).
const SCRAMBLE: [u8; 3] = [0x70, 0x4f, 0x93];
/// Enough boxcar outputs to look back over one resynchronisation pattern and two samples each way.
const RING: usize = 128;
const STEP: u32 = crate::PHASES as u32;

/// Follows one DV transmission bit by bit at the audio rate, keeping its place from one
/// resynchronisation pattern to the next.
pub(crate) struct Stream {
    ring: [i16; RING],
    /// Samples seen, wrapping.
    now: u32,
    /// The pattern search of a receiver that heard no header: one history per sample phase.
    late: [u32; crate::PHASES],
    locked: bool,
    /// The position came from a decoded header or has been confirmed by a second pattern.
    sure: bool,
    inverted: bool,
    /// The sample at which the next bit is read.
    next: u32,
    /// Position in the 21-frame cycle; frame 0 carries the pattern.
    bit: u16,
    history: u64,
    /// The pattern ended one bit ago: measure where it sat best.
    settle: bool,
    /// Bit changes whose crossing came after the middle between two readings, less those whose
    /// crossing came before it, in the current frame.
    lean: i16,
    misses: u8,
    half: Option<[u8; 3]>,
    /// The blocks since the last pattern, until the next one vouches for them.
    held: [[u8; 6]; 10],
    count: u8,
    maybe_end: bool,
    flat: bool,
    quality: [i32; crate::PHASES],
}

impl Stream {
    pub(crate) const fn new(equalized: bool) -> Self {
        Self {
            ring: [0; RING],
            now: 0,
            late: [0; crate::PHASES],
            locked: false,
            sure: false,
            inverted: false,
            next: 0,
            bit: 0,
            history: 0,
            settle: false,
            lean: 0,
            misses: 0,
            half: None,
            held: [[0; 6]; 10],
            count: 0,
            maybe_end: false,
            flat: !equalized,
            quality: [0; crate::PHASES],
        }
    }

    pub(crate) fn reset(&mut self) {
        self.ring.fill(0);
        self.late.fill(0);
        self.now = 0;
        self.locked = false;
        self.sure = false;
        self.half = None;
        self.count = 0;
        self.maybe_end = false;
        self.misses = 0;
        self.quality.fill(0);
    }

    /// A header ended with the sample just pushed: the first voice bit is one symbol on.
    pub(crate) fn follow(&mut self, inverted: bool) {
        self.lock(inverted, 0, true);
    }

    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    fn lock(&mut self, inverted: bool, bit: u16, sure: bool) {
        self.locked = true;
        self.sure = sure;
        self.inverted = inverted;
        self.next = self.now.wrapping_add(STEP - 1);
        self.bit = bit;
        self.history = 0;
        self.settle = false;
        self.lean = 0;
        self.misses = 0;
        self.half = None;
        self.count = 0;
        self.maybe_end = false;
    }

    /// Report every held block, including padding/reserved types. A caller needs those
    /// boundaries to reject partial assemblies separated by unrelated data.
    fn release(&mut self, emit: &mut impl FnMut(Event)) {
        for block in &self.held[..usize::from(self.count)] {
            emit(Event::Block(Block {
                mini: block[0],
                bytes: [block[1], block[2], block[3], block[4], block[5]],
            }));
        }
        self.count = 0;
    }

    fn at(&self, sample: u32) -> i32 {
        i32::from(self.ring[sample as usize % RING])
    }

    /// How well the pattern fits if its last bit was read `offset` samples from `end`.
    fn fit(&self, end: u32, offset: i32) -> i32 {
        let mut sum = 0;
        for k in 0..24u32 {
            let sample = self.at(end
                .wrapping_add_signed(offset)
                .wrapping_sub(STEP * (23 - k)));
            sum += if (SYNC >> (23 - k)) & 1 != 0 {
                sample
            } else {
                -sample
            };
        }
        if self.inverted {
            -sum
        } else {
            sum
        }
    }

    /// One boxcar output per audio sample, in order.
    pub(crate) fn push(&mut self, mean: i16, emit: &mut impl FnMut(Event)) {
        let now = self.now;
        self.ring[now as usize % RING] = mean;
        self.now = now.wrapping_add(1);
        let phase = now as usize % crate::PHASES;
        if !self.flat {
            let error = (i32::from(mean).abs() - 1024).abs().min(8192);
            self.quality[phase] += ((error << 6) - self.quality[phase]) >> 5;
        }
        self.late[phase] = (self.late[phase] << 1) | u32::from(mean > 0);
        if !self.locked {
            // A receiver that came in late: the pattern, exactly, in either polarity. It is
            // believed only when the next one is where it should be.
            let seen = self.late[phase] & 0xff_ffff;
            if seen == SYNC || seen == SYNC ^ 0xff_ffff {
                self.lock(seen != SYNC, FRAME, false);
                self.settle = true;
                emit(Event::Gap);
            }
            return;
        }
        if now != self.next {
            return;
        }
        self.next = now.wrapping_add(STEP);
        if self.settle && self.flat {
            // The pattern's last bit was read one symbol ago. Move to where it fits best, two
            // samples at most: a transmitter 200 parts per million off drifts that far between
            // patterns.
            self.settle = false;
            let end = now.wrapping_sub(STEP);
            let mut best = (self.fit(end, 0), 0i32);
            for offset in [-1, 1, -2, 2] {
                let fit = self.fit(end, offset);
                if fit > best.0 {
                    best = (fit, offset);
                }
            }
            self.next = self.next.wrapping_add_signed(best.1);
        }
        // Between two readings that differ, the signal crosses over. Five samples a bit put the
        // middle between the second and third sample back: if those two already lean to the
        // new bit the readings are late. A constant offset leans rising and falling changes
        // opposite ways and cancels.
        if (mean > 0) != (self.at(now.wrapping_sub(STEP)) > 0) {
            let middle = self.at(now.wrapping_sub(2)) + self.at(now.wrapping_sub(3));
            self.lean += if (middle > 0) == (mean > 0) { 1 } else { -1 };
        }
        let one = (mean > 0) != self.inverted;
        self.history = (self.history << 1) | u64::from(one);
        if self.bit % FRAME == 23 && ((self.history ^ LAST) & LAST_MASK).count_ones() <= 2 {
            self.locked = false;
            // The pattern's first 24 bits stood where a data frame would have: if that frame
            // closed a block, the block's second half is no data.
            let before = (self.bit / FRAME + 20) % 21;
            if self.bit % FRAME == 23 && before != 0 && before % 2 == 0 && self.count > 0 {
                self.count -= 1;
            }
            if self.sure {
                self.release(emit);
            }
            self.count = 0;
            self.half = None;
            emit(Event::End);
            return;
        }
        if self.bit % FRAME == 23 && self.maybe_end {
            self.maybe_end = false;
            self.count = 0;
            self.misses += 1;
            emit(Event::Gap);
            if self.misses >= 2 || !self.sure {
                self.locked = false;
                emit(Event::End);
                return;
            }
        }
        let (frame, within) = (self.bit / FRAME, self.bit % FRAME);
        self.bit = (self.bit + 1) % SUPERFRAME;
        if !self.flat && within % 24 == 23 && !self.maybe_end {
            // Independent equalizer phases are not samples of a smooth analogue waveform,
            // so a zero-crossing PLL is inappropriate. Follow the phase whose normalized
            // decisions stay closest to +/-1024, with hysteresis and one-sample steps.
            let data = self.history as u32 & 0xff_ffff;
            if (data ^ 0xaa_aaaa).count_ones() > 2 && data != 0 && data != 0xff_ffff {
                let current = self.quality[phase];
                let earlier = self.quality[(phase + 4) % crate::PHASES];
                let later = self.quality[(phase + 1) % crate::PHASES];
                if earlier + 256 < current && earlier < later {
                    self.next = self.next.wrapping_sub(1);
                } else if later + 256 < current {
                    self.next = self.next.wrapping_add(1);
                }
            }
        }
        if within != FRAME - 1 {
            return;
        }
        let data = self.history as u32 & 0xff_ffff;
        let end_prefix = (data ^ 0xaa_aaaa).count_ones() <= 2;
        // About 48 changes a frame: half of them agreeing is far outside what noise does to
        // readings that are in place, and one sample out is enough to make them all agree.
        if self.lean.abs() >= 24 && self.flat && !end_prefix {
            self.next = self
                .next
                .wrapping_add_signed(if self.lean > 0 { -1 } else { 1 });
        }
        self.lean = 0;
        if frame == 0 {
            if end_prefix {
                // A last-frame marker can replace a sync data field. Wait for its final
                // 24 bits before discarding blocks that this marker would validate.
                self.maybe_end = true;
                return;
            }
            self.settle = true;
            self.half = None;
            if (data ^ SYNC).count_ones() <= 3 {
                self.misses = 0;
                self.sure = true;
                self.release(emit);
            } else {
                self.count = 0;
                self.misses += 1;
                if self.misses == 1 {
                    emit(Event::Gap);
                }
                if self.misses == 2 || !self.sure {
                    self.locked = false;
                    if self.sure {
                        emit(Event::End);
                    }
                }
            }
            return;
        }
        // Bytes are sent lowest bit first (Ap1.4).
        let mut bytes = [(data >> 16) as u8, (data >> 8) as u8, data as u8];
        for (byte, mask) in bytes.iter_mut().zip(SCRAMBLE) {
            *byte = byte.reverse_bits() ^ mask;
        }
        if frame % 2 == 1 {
            self.half = Some(bytes);
            return;
        }
        let Some(first) = self.half.take() else {
            return;
        };
        if let Some(slot) = self.held.get_mut(usize::from(self.count)) {
            *slot = [first[0], first[1], first[2], bytes[0], bytes[1], bytes[2]];
            self.count += 1;
        }
    }
}
