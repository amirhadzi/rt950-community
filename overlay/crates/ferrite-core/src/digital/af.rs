//! Runtime-only AF DAC trial. Radio is the only writer; UI reads chosen settings.
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// The BK4829's AF output level a C4FM session starts at (2 dB a step). The decoder's ADC and the speech DAC
/// share one node ahead of the volume control (`crate::c4voice::echo`): what the decoder reads is also what the
/// listener hears under the speech, and above about 9 the node clips. Level 12, the first choice, clipped it and
/// put the raw C4FM signal well above the speech in the speaker. At 3 the decoder was clean but the listener
/// (2026-12-05) found the speech buried under the raw signal; at 2 the two are about level in the speaker, and the
/// leak canceller keeps the decoder as clean (97.7 % of voice units against 98.5 % in the PC emulation).
pub const DEFAULT: u8 = 2;
// Zero keeps this diagnostic in BSS. Levels 0..15 are encoded as 1..16.
static CHOSEN: AtomicU8 = AtomicU8::new(0);

pub fn chosen() -> Option<u8> { CHOSEN.load(Relaxed).checked_sub(1) }

/// Radio lifecycle only: a new C4FM source starts at the default; exit forgets it.
pub fn session(active: bool) { CHOSEN.store(if active { DEFAULT + 1 } else { 0 }, Relaxed); }

/// Radio only, after source/mode/idle-route checks. Invalid values never change state.
pub fn choose(level: u8) -> bool {
    if level > 15 { return false; }
    CHOSEN.store(level + 1, Relaxed);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_level_is_distinct_from_inactive_and_sessions_do_not_retain_overrides() {
        session(false);
        assert_eq!(chosen(), None);
        session(true);
        assert_eq!(chosen(), Some(DEFAULT));
        for level in 0..=15 { assert!(choose(level)); assert_eq!(chosen(), Some(level)); }
        for bad in 16..=255 { assert!(!choose(bad)); assert_eq!(chosen(), Some(15)); }
        session(false);
        assert_eq!(chosen(), None);
        session(true);
        assert_eq!(chosen(), Some(DEFAULT));
        session(false);
    }
}
