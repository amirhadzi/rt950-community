//! A typed AFSK initializer, without a template as large as every decoder.

use core::mem::MaybeUninit;
use super::{Afsk, RATE_HZ};

// Copy the same constructor value as before, but only the active modem's bytes.
// Named fast storage is required because DSP setup can read this template.
#[link_section = ".rodata.decoder_initializers"]
static INITIAL_AFSK: Afsk = Afsk::new(uafsk::fsk::Config::new(RATE_HZ));

/// Private storage and marker prevent safe callers from observing an uninitialized modem.
/// The enum constructs this ordinary Rust value before initializing its payload in place.
pub struct AfskSlot {
    value: MaybeUninit<Afsk>,
    initialized: bool,
}

impl AfskSlot {
    pub(super) const fn new() -> Self {
        Self { value: MaybeUninit::uninit(), initialized: false }
    }

    #[inline(never)]
    pub(super) fn get_mut(&mut self) -> &mut Afsk {
        if !self.initialized {
            const { assert!(!core::mem::needs_drop::<Afsk>()) };
            // SAFETY: INITIAL_AFSK is a valid immutable modem with inline state
            // and immutable lookup references, no owned resources or interior
            // mutation. This is the same copy made by the former whole-enum
            // template. The aligned exclusive destination cannot overlap it.
            // No reference to the destination exists until the copy completes.
            unsafe { self.value.as_mut_ptr().copy_from_nonoverlapping(&INITIAL_AFSK, 1); }
            self.initialized = true;
        }
        // SAFETY: the private marker is set only after the complete typed copy.
        unsafe { self.value.assume_init_mut() }
    }

    pub(super) fn busy(&self) -> bool {
        // A fresh uninitialized slot has the same idle state as Afsk::new.
        // SAFETY: short-circuiting prevents any access before initialization.
        self.initialized && unsafe { self.value.assume_init_ref() }.busy()
    }
}
