//! Symbols to frames: sync, the frame information word, the blocks taken apart, each phase to [`decode::phase`].
//!
//! A frame, 1.875 s:
//! 1. **Sync 1**, 112 bits at 1600 bit/s on two levels: 32 bits of dotting, the 32-bit word "A" (a 16-bit pattern
//!    naming the mode, then 16 fixed bits), 16 bits of dotting, word "A" again inverted.
//! 2. **The frame information word**, one codeword at the same speed: which cycle and frame this is.
//! 3. **Sync 2**, 25 ms at the mode's speed, for a receiver to settle at it. Only counted here.
//! 4. **Eleven blocks**, 160 ms each. A block is 8 codewords of each phase, sent a column at a time: bit 0 of each
//!    of the 8, then bit 1 of each. A burst of noise up to 16 bits long at 1600 bit/s so costs each codeword no
//!    more than the two bits its code corrects. On four levels a symbol carries two phases' bits; at 3200 symbols
//!    a second two symbols share a bit time, the first for phases A and B, the second for C and D.
//!
//! The four levels in order of frequency carry 00, 01, 11, 10: next-door levels differ in one bit. The first bit
//! is 1 for the upper two, and is all a two-level symbol carries.
//!
//! Sync 1 is looked for in either polarity (receivers differ), in a window of 64 bits: the mode pattern, the 32
//! bits after it ([`SYNC_MARKER`]), the pattern inverted. Three bits of the 32 and four of the two patterns may
//! be wrong.

use crate::decode::{self, At, Page, Summary};
use crate::{code, Mode, SYNC_CODES, SYNC_MARKER, WORDS};

/// A frame's sync part, read: what the frame is and how the rest of it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    pub mode: Mode,
    /// 0 to 14.
    pub cycle: u8,
    /// 0 to 127.
    pub frame: u8,
    /// The frame information word's 21 bits: its check, the cycle, the frame, then 6 bits not read here.
    pub info: u32,
    /// The signal's polarity is the other way up: the receiver's high level was the lower frequency.
    pub inverted: bool,
    /// Bit errors corrected in the frame information word.
    pub corrected: u8,
}

impl FrameInfo {
    /// Interpret a complete frame information word following a recognized sync.
    pub(crate) fn from_word(mode: Mode, inverted: bool, word: u32) -> Option<Self> {
        let (info, corrected) = code::correct(word)?;
        let (cycle, frame) = (((info >> 4) & 15) as u8, ((info >> 8) & 127) as u8);
        (code::checked(info) && cycle < 15).then_some(Self { mode, inverted, cycle, frame, info, corrected })
    }
}

/// What a [`Receiver`] found.
pub enum Event<'a> {
    /// A frame's sync part was read; its blocks follow at [`Receiver::rate`].
    Frame(FrameInfo),
    /// A page, at the frame's end.
    Page(&'a Page<'a>),
    /// A phase is done: its pages have all been reported.
    Phase(Summary),
}

#[derive(Clone, Copy)]
enum State {
    /// Looking for sync 1.
    Hunt,
    /// A hardware modem found the marker: the mode pattern, inverted, comes next.
    CodeBar { n: u8, bits: u16 },
    /// The rest of sync 1.
    Tail { left: u8 },
    /// The frame information word.
    Info { n: u8, word: u32 },
    Sync2 { left: u16 },
    Data { k: u16 },
}

/// The mode a pattern means, and whether the signal is inverted, when the last 64 bits end a sync 1.
fn find<const ONLY_1600: bool>(sr: u64) -> Option<(Mode, bool)> {
    for inverted in [false, true] {
        let s = if inverted { !sr } else { sr };
        if ((s >> 16) as u32 ^ SYNC_MARKER).count_ones() > 3 {
            continue;
        }
        let (code, again) = ((s >> 48) as u16, !(s as u16));
        if ONLY_1600 {
            let pattern = SYNC_CODES[0].0;
            if (code ^ pattern).count_ones() + (again ^ pattern).count_ones() <= 4 {
                return Some((Mode::S1600L2, inverted));
            }
            continue;
        }
        if let Some(&(_, mode)) = SYNC_CODES.iter().find(|(c, _)| (code ^ c).count_ones() + (again ^ c).count_ones() <= 4) {
            return Some((mode, inverted));
        }
    }
    None
}

/// Symbols in, frames and pages out. `P` phases are kept (the mode's first `P`: 1 is enough for 1600 bit/s, 2
/// for 3200, 4 for 6400) and `N` bytes of text. RAM: 352 bytes a phase, `N`, and about 40 of state.
/// `ONLY_1600` restricts acquisition and deinterleaving to 1600 bit/s on two levels.
pub struct Receiver<const P: usize = 4, const N: usize = 256, const ONLY_1600: bool = false> {
    state: State,
    sr: u64,
    info: FrameInfo,
    words: [[u32; WORDS]; P],
    text: [u8; N],
}

impl<const P: usize, const N: usize, const ONLY_1600: bool> Default for Receiver<P, N, ONLY_1600> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const P: usize, const N: usize, const ONLY_1600: bool> Receiver<P, N, ONLY_1600> {
    pub const fn new() -> Self {
        Receiver {
            state: State::Hunt,
            sr: 0,
            info: FrameInfo { mode: Mode::S1600L2, cycle: 0, frame: 0, info: 0, inverted: false, corrected: 0 },
            words: [[0; WORDS]; P],
            text: [0; N],
        }
    }

    /// How the next symbol is sent: symbols a second, and 2 or 4 levels. 1600 on two levels until a frame's
    /// sync part has been read, then the frame's own until its last block.
    pub fn rate(&self) -> (u16, u8) {
        if ONLY_1600 {
            return (1600, 2);
        }
        match self.state {
            State::Sync2 { .. } | State::Data { .. } => (self.info.mode.baud(), self.info.mode.levels()),
            _ => (1600, 2),
        }
    }

    /// In a frame: sync 1 was found and the frame's last symbol has not come yet.
    pub fn locked(&self) -> bool {
        !matches!(self.state, State::Hunt)
    }

    /// Give up the frame in progress and look for the next sync 1: the signal went, or the source can't follow
    /// this frame's speed.
    pub fn reset(&mut self) {
        self.state = State::Hunt;
        self.sr = 0;
    }

    /// A hardware modem's sync word matched [`SYNC_MARKER`] (`inverted`: its complement): the symbols that
    /// follow are the rest of sync 1, which names the mode once more.
    pub fn marker(&mut self, inverted: bool) {
        self.info.inverted = inverted;
        self.state = State::CodeBar { n: 0, bits: 0 };
    }

    /// The next symbol: its level, 0 (the lowest frequency) to 3. A two-level source gives 0 or 3.
    pub fn push(&mut self, level: u8, mut found: impl FnMut(Event)) {
        let level = level.min(3);
        // While looking for sync 1 the polarity is not known: `find` tries both.
        let level = if self.info.inverted && !matches!(self.state, State::Hunt) { 3 - level } else { level };
        let bit = level >= 2;
        self.state = match self.state {
            State::Hunt => {
                self.sr = self.sr << 1 | bit as u64;
                match find::<ONLY_1600>(self.sr) {
                    Some((mode, inverted)) => {
                        (self.info.mode, self.info.inverted, self.sr) = (mode, inverted, 0);
                        State::Tail { left: 16 }
                    }
                    None => State::Hunt,
                }
            }
            State::CodeBar { n, bits } => {
                let bits = bits << 1 | bit as u16;
                if n < 15 {
                    State::CodeBar { n: n + 1, bits }
                } else if let Some(&(_, mode)) = SYNC_CODES.iter().take(if ONLY_1600 { 1 } else { SYNC_CODES.len() })
                    .find(|(c, _)| (!bits ^ c).count_ones() <= 2) {
                    self.info.mode = mode;
                    State::Tail { left: 16 }
                } else {
                    State::Hunt
                }
            }
            State::Tail { left } if left > 1 => State::Tail { left: left - 1 },
            State::Tail { .. } => State::Info { n: 0, word: 0 },
            State::Info { n, word } => {
                let word = word >> 1 | (bit as u32) << 31;
                if n < 31 {
                    State::Info { n: n + 1, word }
                } else {
                    self.frame_info(word, &mut found)
                }
            }
            State::Sync2 { left } if left > 1 => State::Sync2 { left: left - 1 },
            State::Sync2 { .. } => {
                self.words = [[0; WORDS]; P];
                State::Data { k: 0 }
            }
            State::Data { k } => {
                self.data(k, level);
                // 1.76 s of blocks
                if k + 1 < self.mode().baud() / 25 * 44 {
                    State::Data { k: k + 1 }
                } else {
                    self.finish(&mut found);
                    State::Hunt
                }
            }
        };
    }

    /// The frame information word, as received: i4 to i7 the cycle, i8 to i14 the frame.
    fn frame_info(&mut self, word: u32, found: &mut impl FnMut(Event)) -> State {
        let Some(info) = FrameInfo::from_word(self.info.mode, self.info.inverted, word) else { return State::Hunt };
        self.begin(info, found);
        self.state
    }

    /// Continue at the first symbol following a checked frame information word.
    pub(crate) fn begin(&mut self, info: FrameInfo, found: &mut impl FnMut(Event)) {
        self.info = info;
        self.state = State::Sync2 { left: self.mode().baud() / 40 };
        found(Event::Frame(info));
    }

    fn mode(&self) -> Mode {
        if ONLY_1600 { Mode::S1600L2 } else { self.info.mode }
    }

    /// Symbol `k` of the blocks, to the bit of the codeword of the phase (or two) it carries.
    fn data(&mut self, k: u16, level: u8) {
        let mode = self.mode();
        // n: the bit's place in its phase's stream
        let (n, half) = if mode.baud() == 3200 { ((k / 2) as usize, (k % 2) as usize) } else { (k as usize, 0) };
        let (word, bit) = (n / 256 * 8 + n % 8, n % 256 / 8);
        let (first, second) = (level >= 2, level == 1 || level == 2);
        let mut set = |slot: usize, on: bool| {
            if on && slot < P {
                self.words[slot][word] |= 1 << bit;
            }
        };
        match mode {
            Mode::S1600L2 => set(0, first),
            Mode::S1600L4 => {
                set(0, first);
                set(1, second);
            }
            Mode::S3200L2 => set(half, first),
            Mode::S3200L4 => {
                set(2 * half, first);
                set(2 * half + 1, second);
            }
        }
    }

    /// The frame's last symbol is in: each phase kept, to its pages.
    fn finish(&mut self, found: &mut impl FnMut(Event)) {
        let mode = self.mode();
        let Self { words, text, info, .. } = self;
        for (slot, &phase) in mode.phases().iter().enumerate().take(P) {
            let at = At { mode, cycle: info.cycle, frame: info.frame, phase };
            let sum = decode::phase(&mut words[slot], at, text, |p| found(Event::Page(p)));
            found(Event::Phase(sum));
        }
    }
}
