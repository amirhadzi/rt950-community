//! A typed SSTV initializer without padding for the largest decoder variant.

use core::mem::MaybeUninit;
use super::RATE_HZ;

#[link_section = ".rodata.decoder_initializers"]
static INITIAL_SSTV: usstv::Decoder = usstv::Decoder::dormant();

/// Private storage and marker keep the uninitialized receiver inaccessible.
pub struct SstvSlot {
    value: MaybeUninit<usstv::Decoder>,
    initialized: bool,
}

impl SstvSlot {
    pub(super) const fn new() -> Self {
        Self { value: MaybeUninit::uninit(), initialized: false }
    }

    #[inline(never)]
    pub(super) fn get_mut(&mut self) -> &mut usstv::Decoder {
        if !self.initialized {
            const { assert!(!core::mem::needs_drop::<usstv::Decoder>()) };
            // SAFETY: the valid dormant receiver contains inline filter/image
            // state and immutable mode references, with no owned resources or
            // shared mutable state. This copies the same constructor as the old
            // whole-enum template into a distinct, aligned, exclusive location.
            // No receiver reference exists until the complete typed copy.
            unsafe { self.value.as_mut_ptr().copy_from_nonoverlapping(&INITIAL_SSTV, 1); }
            // SAFETY: the typed copy initialized the receiver. Arm before
            // publishing the private marker so every getter returns ready state.
            unsafe { self.value.assume_init_mut() }.arm(RATE_HZ);
            self.initialized = true;
        }
        // SAFETY: only the complete typed copy and arm set this private marker.
        unsafe { self.value.assume_init_mut() }
    }
}
