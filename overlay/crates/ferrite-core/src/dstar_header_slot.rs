//! A typed initializer for the legacy, discriminator-path D-STAR header receiver.

use core::mem::MaybeUninit;

// DSP setup must read a named fast template, never an anonymous whole-enum constant.
#[link_section = ".rodata.decoder_initializers"]
static INITIAL_DSTAR: udstar::Receiver = udstar::Receiver::new();

/// Private storage and marker prevent access before the full receiver is initialized.
pub struct DstarHeaderSlot {
    value: MaybeUninit<udstar::Receiver>,
    initialized: bool,
}

impl DstarHeaderSlot {
    pub(super) const fn new() -> Self {
        Self { value: MaybeUninit::uninit(), initialized: false }
    }

    #[inline(never)]
    pub(super) fn get_mut(&mut self) -> &mut udstar::Receiver {
        if !self.initialized {
            const { assert!(!core::mem::needs_drop::<udstar::Receiver>()) };
            // SAFETY: this is the exact valid discriminator-path constructor, with
            // inline modem state and no owned resources or mutable references.
            // The aligned, exclusive destination does not overlap the immutable
            // template. No reference to it exists before the typed copy completes.
            unsafe { self.value.as_mut_ptr().copy_from_nonoverlapping(&INITIAL_DSTAR, 1); }
            self.initialized = true;
        }
        // SAFETY: only the complete copy sets this private marker.
        unsafe { self.value.assume_init_mut() }
    }
}

#[cfg(test)]
#[path = "../../../digimodes/udstar/tests/support/mod.rs"]
mod air_fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoders::{Claim, Decoder, Found};
    use crate::digital::Metadata;
    use crate::msg::DecoderKind;
    use std::vec::Vec;

    fn signal() -> Vec<i16> {
        air_fixture::audio(&air_fixture::frame(&air_fixture::header()), 2,
                           6000.0, 200.0, 120.0, 50.0, true)
    }

    #[test]
    fn digital_header_slots_keep_discriminator_mode_and_independent_history() {
        let pcm = signal();
        let mut reference = udstar::Receiver::new();
        let mut expected = Vec::new();
        reference.push(&pcm, |header| expected.push(header));
        assert_eq!(expected.len(), 1);
        assert!(expected[0].inverted);

        let (mut first, mut second) = (DstarHeaderSlot::new(), DstarHeaderSlot::new());
        let (mut a, mut b) = (Vec::new(), Vec::new());
        first.get_mut().push(&pcm[..1700], |header| a.push(header));
        second.get_mut().push(&pcm, |header| b.push(header));
        first.get_mut().push(&pcm[1700..], |header| a.push(header));
        assert_eq!(a, expected);
        assert_eq!(b, expected);
    }

    #[test]
    fn digital_header_slot_mode_changes_and_reset_discard_partial_headers() {
        let pcm = signal();
        let mut slot = Decoder::Off;
        for (run, previous) in [(41, Claim::Morse), (42, Claim::C4fm(7)), (43, Claim::Dstar(8))] {
            slot.set(previous, DecoderKind::Off);
            slot.push(&pcm[..1700], |_| {});
            slot.set(Claim::Dstar(run), DecoderKind::Off);
            assert_eq!(slot.claim(), Claim::Dstar(run));
            slot.push(&pcm[..1700], |_| panic!("partial header"));
            assert!(slot.reset_metadata());
            slot.push(&pcm[1700..], |_| panic!("header survived reset"));
            let mut found = Vec::new();
            for chunk in pcm.chunks(137) {
                slot.push(chunk, |event| if let Found::Digital(got_run, Metadata::Dstar(header)) = event {
                    found.push((got_run, header.source, header.inverted));
                });
            }
            assert_eq!(found, [(run, *b"TEST    ", true)]);
        }
    }
}
