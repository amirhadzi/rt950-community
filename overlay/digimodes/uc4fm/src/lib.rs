//! Experimental C4FM/Fusion FICH reception from 24 kHz FM discriminator PCM.
//!
//! Integer-only, fixed storage, no allocation and no voice codec. A [`Header`]
//! is emitted only after convolutional/Golay decoding and a valid FICH CRC.
//! See the crate README for the specification, acquisition limits and tests.

#![no_std]
#![cfg_attr(feature = "adaptive", feature(optimize_attribute))]
#![forbid(unsafe_code)]

#[cfg(feature = "adaptive")]
mod adaptive;
#[cfg(feature = "adaptive")]
mod adaptive_fit;
#[cfg(feature = "data")]
mod data;
mod fec;
#[cfg(feature = "adaptive")]
pub use adaptive::{AdaptiveReceiver, AdaptiveStats, TimedFrame};
#[cfg(feature = "mlse")]
pub mod mlse;
#[cfg(feature = "payload")]
mod payload;
mod receive;

#[cfg(test)]
extern crate std;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod fixtures;

#[cfg(feature = "data")]
pub use data::{Scratch, Unit};
#[cfg(feature = "payload")]
pub use payload::{Frame, Voice};
pub use receive::Receiver;

pub const SAMPLE_RATE: u32 = 24_000;
pub const SYMBOL_RATE: u32 = 4_800;

/// CRC-checked FICH metadata. Numeric field values follow Yaesu Table 4-1.
/// Callsigns and voice are in other channels and are not decoded here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Four information bytes, most significant bit first on air.
    pub raw: [u8; 4],
    /// FI: 0 header, 1 communication, 2 terminator, 3 test.
    pub frame_type: u8,
    /// DT: 0 V/D1, 1 data full rate, 2 V/D2, 3 voice full rate.
    pub data_type: u8,
    pub frame_number: u8,
    /// FT is the transmitted value (the last frame index), not a count.
    pub frame_total: u8,
    pub block_number: u8,
    pub block_total: u8,
    pub callsign_type: u8,
    pub call_mode: u8,
    pub narrow: bool,
    pub routing: u8,
    pub internet: bool,
    pub squelch_enabled: bool,
    pub squelch_code: u8,
    /// Discriminator polarity estimated from the sync pattern.
    pub inverted: bool,
    pub sync_errors: u8,
    /// Soft Viterbi distance, useful for diagnostics, not a BER estimate.
    pub convolution_cost: u16,
    pub golay_corrected: u8,
}

impl Header {
    pub(crate) fn new(
        raw: [u8; 4],
        inverted: bool,
        sync_errors: u8,
        cost: u16,
        corrected: u8,
    ) -> Self {
        Self {
            raw,
            frame_type: raw[0] >> 6,
            data_type: raw[2] & 3,
            frame_number: (raw[1] >> 3) & 7,
            frame_total: raw[1] & 7,
            block_number: raw[0] & 3,
            block_total: raw[1] >> 6,
            callsign_type: (raw[0] >> 4) & 3,
            call_mode: (raw[0] >> 2) & 3,
            narrow: raw[2] & 0x40 != 0,
            routing: (raw[2] >> 3) & 7,
            internet: raw[2] & 4 != 0,
            squelch_enabled: raw[3] & 0x80 == 0,
            squelch_code: raw[3] & 0x7f,
            inverted,
            sync_errors,
            convolution_cost: cost,
            golay_corrected: corrected,
        }
    }
}

/// Saturating counters. Candidates count timing hypotheses, not RF frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub samples: u32,
    pub sync_candidates: u32,
    pub fec_attempts: u32,
    pub fec_failures: u32,
    pub crc_failures: u32,
    pub fich_valid: u32,
}
