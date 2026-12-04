//! Runtime-only AF DAC trial. Radio is the only writer; UI reads chosen settings.
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub const DEFAULT: u8 = 12;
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
        assert_eq!(chosen(), Some(12));
        for level in 0..=15 { assert!(choose(level)); assert_eq!(chosen(), Some(level)); }
        for bad in 16..=255 { assert!(!choose(bad)); assert_eq!(chosen(), Some(15)); }
        session(false);
        assert_eq!(chosen(), None);
        session(true);
        assert_eq!(chosen(), Some(12));
        session(false);
    }
}
