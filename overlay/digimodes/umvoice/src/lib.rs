//! Optional AMBE+2 2450 speech synthesis. No allocator, global decoder state or I/O.
#![no_std]

pub const SAMPLE_RATE: u32 = 8_000;
pub const FRAME_SAMPLES: usize = 160;
pub const FRAME_BITS: usize = 49;
/// Maximum `advance` calls after a successful staged begin: 34 preparation
/// calls at L=56, then at most 14 four-harmonic synthesis calls.
pub const MAX_STAGED_ADVANCES: usize = 48;

#[cfg(feature = "codec")]
mod codec {
    use super::{FRAME_BITS, FRAME_SAMPLES};
    use core::mem::MaybeUninit;

    /// Codec state and its float scratch buffer. Initialize directly in its
    /// final storage with `init_in_place`; there is no large value constructor.
    #[repr(C, align(4))]
    pub struct State {
        words: [u32; 1035],
    }

    /// A return value describes codec processing, not over-air payload integrity.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DecodeStatus {
        Decoded,
        Erasure,
        UnsupportedTone,
        InvalidBits,
        NumericalFault,
    }

    unsafe extern "C" {
        fn umvoice_init(state: *mut State, seed: u32);
        fn umvoice_begin(state: *mut State, bits: *const u8) -> i32;
        fn umvoice_begin_staged(state: *mut State, bits: *const u8) -> i32;
        fn umvoice_advance(state: *mut State) -> i32;
        fn umvoice_publish_pcm(state: *mut State, out: *mut i16) -> i32;
        fn umvoice_step_pcm(state: *mut State, out: *mut i16) -> i32;
        fn umvoice_decode_float(state: *mut State, bits: *const u8, out: *mut f32) -> i32;
        fn umvoice_decode_pcm(state: *mut State, bits: *const u8, out: *mut i16) -> i32;
    }

    fn status(value: i32) -> DecodeStatus {
        match value {
            0 => DecodeStatus::Decoded,
            1 => DecodeStatus::Erasure,
            2 => DecodeStatus::UnsupportedTone,
            3 => DecodeStatus::InvalidBits,
            _ => DecodeStatus::NumericalFault,
        }
    }

    impl State {
        /// Initialize every byte without constructing a temporary `State`.
        /// Seed zero selects a fixed nonzero default. Instances do not share RNG state.
        pub fn init_in_place(storage: &mut MaybeUninit<Self>, seed: u32) -> &mut Self {
            // SAFETY: C initializes the complete fixed-layout allocation. C and
            // Rust assert its size/alignment, and the pointer stays exclusive.
            unsafe {
                umvoice_init(storage.as_mut_ptr(), seed);
                storage.assume_init_mut()
            }
        }

        /// Cancel partial synthesis, clear history and reset the random sequence.
        pub fn reset(&mut self, seed: u32) {
            // SAFETY: exclusive initialized state with the verified C layout.
            unsafe { umvoice_init(self, seed) }
        }

        /// Prepare one unit without publishing PCM. Includes parameter decoding,
        /// enhancement and global phase initialization, but no harmonic samples.
        /// Rejected input clears history and retains a silent frame for publication.
        /// Beginning while work or output is pending fails without replacing it.
        pub fn begin(&mut self, bits: &[u8; FRAME_BITS]) -> Result<(), DecodeStatus> {
            // SAFETY: exclusive initialized state and a fixed-size input. C
            // validates bits and rejects replacement of pending synthesis.
            match unsafe { umvoice_begin(self, bits.as_ptr()) } {
                0 => Ok(()),
                value => Err(status(value)),
            }
        }

        /// Start bounded preparation without doing trigonometric/exponential
        /// loops. `advance` then performs preparation before harmonic synthesis.
        /// Busy state is preserved; early rejection retains silent ready output.
        /// Later numeric errors are returned by `advance`, never partial PCM.
        /// At most [`super::MAX_STAGED_ADVANCES`] advances finish a valid unit.
        pub fn begin_staged(&mut self, bits: &[u8; FRAME_BITS]) -> Result<(), DecodeStatus> {
            // SAFETY: the same fixed input and exclusive state contract as begin.
            match unsafe { umvoice_begin_staged(self, bits.as_ptr()) } {
                0 => Ok(()),
                value => Err(status(value)),
            }
        }

        /// Process one bounded preparation stage or at most four complete harmonics
        /// without borrowing an output
        /// slot. `None` means working; `Some(status)` retains complete float PCM
        /// until publication. Repeated calls while ready return the same status.
        /// Final validation/history commit counts in this call's timing budget.
        /// An idle call retains a silent NumericalFault frame.
        pub fn advance(&mut self) -> Option<DecodeStatus> {
            // SAFETY: exclusive initialized state; all work stays in its buffer.
            match unsafe { umvoice_advance(self) } {
                5 => None,
                value => Some(status(value)),
            }
        }

        /// Scale and publish a ready frame exactly once, then return to idle.
        /// Premature/duplicate calls write silence and return NumericalFault;
        /// a premature call leaves the in-flight work intact. Reset cancels both
        /// partial work and a completed unpublished frame.
        pub fn publish_pcm(&mut self, out: &mut [i16; FRAME_SAMPLES]) -> DecodeStatus {
            // SAFETY: fixed distinct output and exclusive verified state layout.
            status(unsafe { umvoice_publish_pcm(self, out.as_mut_ptr()) })
        }

        /// Process at most four complete harmonics. `None` leaves `out` untouched.
        /// Completion validates, scales and writes all samples, commits history,
        /// then returns `Some(Decoded)`. Errors write silence and clear history.
        /// Also publishes a rejected begin's retained silence/status. Stepping
        /// an idle/completed/reset instance returns `NumericalFault`.
        /// The final validation/commit belongs to this call's timing budget.
        pub fn step_pcm(&mut self, out: &mut [i16; FRAME_SAMPLES]) -> Option<DecodeStatus> {
            // SAFETY: exclusive state/output with fixed lengths. Pending calls
            // write no output; every terminal path writes all output elements.
            match unsafe { umvoice_step_pcm(self, out.as_mut_ptr()) } {
                5 => None,
                value => Some(status(value)),
            }
        }

        /// Decode one 20 ms unit. Each input byte must be zero or one.
        /// Output is finite 8 kHz mono, scaled by 7/32768 and clipped to
        /// +/-32760/32768, matching the original mbelib PCM gain convention.
        /// Errors/unsupported tones produce silence and clear parameter history.
        pub fn decode(
            &mut self,
            bits: &[u8; FRAME_BITS],
            out: &mut [f32; FRAME_SAMPLES],
        ) -> DecodeStatus {
            // SAFETY: fixed-size input/output, distinct exclusive state/output;
            // C validates every bit and writes all output elements on every path.
            status(unsafe { umvoice_decode_float(self, bits.as_ptr(), out.as_mut_ptr()) })
        }

        /// Signed 16-bit PCM with the same gain and clipping as `decode`.
        /// Conversion truncates toward zero and needs no temporary float array.
        pub fn decode_pcm(
            &mut self,
            bits: &[u8; FRAME_BITS],
            out: &mut [i16; FRAME_SAMPLES],
        ) -> DecodeStatus {
            // SAFETY: identical fixed-buffer contract to `decode`.
            status(unsafe { umvoice_decode_pcm(self, bits.as_ptr(), out.as_mut_ptr()) })
        }
    }

    const _: () = assert!(core::mem::size_of::<State>() == 4140);
    const _: () = assert!(core::mem::align_of::<State>() == 4);
}

#[cfg(feature = "codec")]
pub use codec::{DecodeStatus, State};
