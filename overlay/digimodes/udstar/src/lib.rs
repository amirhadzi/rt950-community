//! D-STAR header and optional slow data from 24 kHz mono receive audio.
//!
//! This is an experimental receive-only modem, not a voice codec. [`BitReceiver`] separates the
//! standard's header framing/FEC from [`Receiver`]'s initial five-phase audio acquisition. Every
//! reported header has passed its CRC; a sync candidate alone is never reported as a station.
//! See the README for the primary specifications, test scope and analog-path limitations.

#![no_std]
#![forbid(unsafe_code)]

mod equalizer;
mod header;
pub use header::{BitReceiver, Header, Stats};
#[cfg(feature = "data")]
mod slow;
#[cfg(feature = "data")]
pub use slow::{Block, Event};

/// The firmware decoder pipeline's sample rate. Input is signed, demodulated mono PCM, not RF I/Q.
pub const SAMPLE_RATE: u32 = 24_000;
pub const SYMBOL_RATE: u32 = 4_800;
const PHASES: usize = (SAMPLE_RATE / SYMBOL_RATE) as usize;

/// Select the audio conditioning explicitly. The handset response is still a model and needs
/// independent D-STAR reception validation; it is unsuitable for already-flat discriminator PCM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioPath {
    /// Provisional handset compensation. Zero-valued so the firmware's idle state fits BSS.
    Radtel,
    /// A five-sample moving average for an approximately flat discriminator source.
    Discriminator,
}

/// Five fixed symbol phases acquire a short header without requiring a pre-existing timing lock.
///
/// A five-sample boxcar precedes slicing. [`AudioPath::Radtel`] additionally compensates the
/// provisional handset model using integer decision feedback. Synthetic tests do not establish
/// sensitivity or over-air interoperability. Clipping and a different analogue response can
/// prevent decoding. Call [`Self::reset`] on a retune, source/sample-rate change or discontinuity.
/// The `data` feature follows slow data with clock tracking; speech is never decoded.
pub struct Receiver {
    branches: [BitReceiver; PHASES],
    window: [i16; PHASES],
    sum: i32,
    phase: usize,
    filled: usize,
    headers: u32,
    audio_path: AudioPath,
    equalizer: equalizer::Equalizer,
    #[cfg(feature = "data")]
    stream: slow::Stream,
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl Receiver {
    pub const fn new() -> Self {
        Self::with_audio_path(AudioPath::Discriminator)
    }

    pub const fn with_audio_path(audio_path: AudioPath) -> Self {
        Self {
            branches: [const { BitReceiver::new() }; PHASES],
            window: [0; PHASES],
            sum: 0,
            phase: 0,
            filled: 0,
            headers: 0,
            audio_path,
            equalizer: equalizer::Equalizer::new(),
            #[cfg(feature = "data")]
            stream: slow::Stream::new(matches!(audio_path, AudioPath::Radtel)),
        }
    }

    /// Discard an incomplete reception and reset the counters without constructing a large temporary.
    pub fn reset(&mut self) {
        for branch in &mut self.branches {
            branch.reset();
        }
        self.window.fill(0);
        self.sum = 0;
        self.phase = 0;
        self.filled = 0;
        self.headers = 0;
        self.equalizer.reset();
        #[cfg(feature = "data")]
        self.stream.reset();
    }

    /// Feed any chunk size. A callback receives each complete, CRC-valid header once.
    pub fn push(&mut self, pcm: &[i16], mut emit: impl FnMut(Header)) {
        for &sample in pcm {
            if let Some(mean) = self.boxcar(sample) {
                #[cfg(feature = "data")]
                self.stream.push(mean, &mut |_| {});
                if let Some(header) = self.header(mean) {
                    #[cfg(feature = "data")]
                    self.stream.follow(header.inverted);
                    emit(header);
                }
            }
            self.phase = (self.phase + 1) % PHASES;
        }
    }

    /// As [`Self::push`], and the slow data of the transmission that follows a header or whose
    /// resynchronisation pattern has been found twice. See [`Event`].
    #[cfg(feature = "data")]
    pub fn push_events(&mut self, pcm: &[i16], mut emit: impl FnMut(Event)) {
        for &sample in pcm {
            if let Some(mean) = self.boxcar(sample) {
                self.stream.push(mean, &mut emit);
                if let Some(header) = self.header(mean) {
                    self.stream.follow(header.inverted);
                    emit(Event::Header(header));
                }
            }
            self.phase = (self.phase + 1) % PHASES;
        }
    }

    /// The five-sample mean ending at this sample, once five have been seen.
    fn boxcar(&mut self, sample: i16) -> Option<i16> {
        self.sum += i32::from(sample) - i32::from(self.window[self.phase]);
        self.window[self.phase] = sample;
        self.filled = (self.filled + 1).min(PHASES);
        // The mean is safe for full-scale i16 input. BitReceiver clips confidence to 127;
        // strong inputs become hard decisions, while small samples retain soft information.
        if self.filled != PHASES {
            return None;
        }
        let mean = (self.sum / PHASES as i32) as i16;
        Some(match self.audio_path {
            AudioPath::Discriminator => mean,
            AudioPath::Radtel => {
                let acquiring = self.branches.iter().any(BitReceiver::acquiring);
                #[cfg(feature = "data")]
                let acquiring = acquiring || self.stream.locked();
                self.equalizer.push(mean, self.phase, acquiring)
            }
        })
    }

    fn header(&mut self, mean: i16) -> Option<Header> {
        let header = self.branches[self.phase].push_soft(mean)?;
        // Adjacent phases are still collecting the same header. Cancel them before
        // their FEC pass, avoiding duplicate callbacks and redundant successful work.
        // A bad-CRC phase does not cancel other phases: one of them may still decode.
        for branch in &mut self.branches {
            branch.discard();
        }
        self.headers = self.headers.saturating_add(1);
        Some(header)
    }

    /// Sync/CRC counts include all five phases; `headers` counts deduplicated callback events.
    pub fn stats(&self) -> Stats {
        let mut result = Stats {
            headers: self.headers,
            ..Stats::default()
        };
        for branch in &self.branches {
            let stats = branch.stats();
            result.syncs = result.syncs.saturating_add(stats.syncs);
            result.crc_fail = result.crc_fail.saturating_add(stats.crc_fail);
        }
        result
    }
}

// The existing firmware has one shared decoder slot with a 13 KiB budget. Leave integration
// headroom and make accidental growth visible in both host and target compilation.
const _: () = assert!(core::mem::size_of::<Receiver>() <= 8 * 1024);
