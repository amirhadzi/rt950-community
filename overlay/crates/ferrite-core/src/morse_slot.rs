//! A typed Morse initializer without a template as large as every decoder.

use core::mem::MaybeUninit;
use crate::morse::Morse;

// DSP setup reads only Morse's own constructor state, from named fast storage.
#[link_section = ".rodata.decoder_initializers"]
static INITIAL_MORSE: Morse = Morse::new();

/// Private storage and marker prevent observing the receiver before initialization.
pub struct MorseSlot {
    value: MaybeUninit<Morse>,
    initialized: bool,
}

impl MorseSlot {
    pub(super) const fn new() -> Self {
        Self { value: MaybeUninit::uninit(), initialized: false }
    }

    #[inline(never)]
    pub(super) fn get_mut(&mut self) -> &mut Morse {
        if !self.initialized {
            const { assert!(!core::mem::needs_drop::<Morse>()) };
            // SAFETY: the immutable template is the exact valid Morse constructor,
            // containing only inline integer/bool/filter state and no references
            // or owned resources. The exclusive aligned destination is distinct
            // from that static; no receiver reference exists until copying ends.
            unsafe { self.value.as_mut_ptr().copy_from_nonoverlapping(&INITIAL_MORSE, 1); }
            self.initialized = true;
        }
        // SAFETY: only the complete typed copy sets the private marker.
        unsafe { self.value.assume_init_mut() }
    }

    pub(super) fn tone(&self) -> (u16, bool) {
        if self.initialized {
            // SAFETY: the marker is set only after the entire receiver is valid.
            unsafe { self.value.assume_init_ref() }.tone()
        } else {
            // The same fresh, idle tone as Morse::new(), without a temporary.
            (500, false)
        }
    }
}
