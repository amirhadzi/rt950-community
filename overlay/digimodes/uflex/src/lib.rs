//! # uflex
//!
//! FLEX pager messages for microcontrollers: the paging format of most wide-area networks that are not POCSAG.
//! Part of udigimodes: `no_std`, no allocation, integer only.
//!
//! - [`Demodulator`]: discriminator audio in, frames and pages out.
//! - [`Receiver`]: symbols in (the level of each, 0 to 3), frames and pages out, at every FLEX speed.
//! - [`decode::phase`]: one phase's 88 codewords to pages, for a source that already has the codewords.
//! - [`code`]: the codeword (POCSAG's BCH(31,21) with even parity, sent the other way round) and the check sums.
//! - [`encode`]: pages to a frame's symbols, for testing and for a bench generator.
//! - [`modem`]: what a two-level hardware modem caught after FLEX's sync word, read: a bench aid.
//!
//! A FLEX frame lasts 1.875 s: a sync part sent at 1600 bit/s on two levels, which names the speed of the rest,
//! then 11 blocks of interleaved codewords at that speed. A frame carries one, two or four independent streams of
//! 88 codewords, the phases.

#![no_std]

pub mod code;
pub mod decode;
pub mod demod;
pub mod encode;
pub mod frame;
mod fixed;
pub mod modem;
pub mod stream;

pub use demod::Demodulator;
pub use decode::{Address, At, Class, Fragment, Kind, Page, PhaseState, Summary};
pub use frame::{Event, FrameInfo, Receiver};
pub use fixed::Fixed1600;

/// Codewords one phase carries in a frame: 11 blocks of 8.
pub const WORDS: usize = 88;

/// How a frame's blocks are sent: the symbol rate and the number of FSK levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 1600 bit/s: 1600 symbols a second on two levels, one phase.
    S1600L2,
    /// 3200 bit/s: 1600 symbols a second on four levels, two phases.
    S1600L4,
    /// 3200 bit/s: 3200 symbols a second on two levels, two phases.
    S3200L2,
    /// 6400 bit/s: 3200 symbols a second on four levels, four phases.
    S3200L4,
}

impl Mode {
    /// Symbols a second.
    pub const fn baud(self) -> u16 {
        match self {
            Mode::S1600L2 | Mode::S1600L4 => 1600,
            Mode::S3200L2 | Mode::S3200L4 => 3200,
        }
    }

    /// FSK levels: 2 (4.8 kHz either side of the carrier) or 4 (1.6 kHz as well).
    pub const fn levels(self) -> u8 {
        match self {
            Mode::S1600L2 | Mode::S3200L2 => 2,
            Mode::S1600L4 | Mode::S3200L4 => 4,
        }
    }

    /// Bits a second: 1600, 3200 or 6400.
    pub const fn bps(self) -> u16 {
        self.baud() * (self.levels() as u16 / 2)
    }

    /// The phases the frame carries, in the order their bits are sent.
    pub const fn phases(self) -> &'static [Phase] {
        match self {
            Mode::S1600L2 => &[Phase::A],
            Mode::S1600L4 | Mode::S3200L2 => &[Phase::A, Phase::C],
            Mode::S3200L4 => &[Phase::A, Phase::B, Phase::C, Phase::D],
        }
    }
}

/// One of a frame's streams of 88 codewords. A pager listens to the phase its address is assigned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    A,
    B,
    C,
    D,
}

impl Phase {
    pub const fn letter(self) -> char {
        match self {
            Phase::A => 'A',
            Phase::B => 'B',
            Phase::C => 'C',
            Phase::D => 'D',
        }
    }
}

/// Sync 1's mode patterns: the 16 bits that open its 32-bit word "A", a 1 being the higher frequency, first bit
/// sent in the top bit. The word's other half is fixed ([`SYNC_MARKER`]'s top half), and the whole word comes
/// again inverted after 16 bits of dotting. Two patterns mean 6400 bit/s. A `static`: read for every bit while
/// looking for a frame.
pub static SYNC_CODES: [(u16, Mode); 5] = [
    (0x78F3, Mode::S1600L2),
    (0x84E7, Mode::S3200L2),
    (0x4F97, Mode::S1600L4),
    (0x215F, Mode::S3200L4),
    (0xB383, Mode::S3200L4),
];

/// The 32 bits after a mode pattern, the same in every mode: the fixed half of word "A", then the 16 bits of
/// dotting. A hardware modem can use these as its sync word ([`Receiver::marker`]).
pub const SYNC_MARKER: u32 = 0x5939_5555;
