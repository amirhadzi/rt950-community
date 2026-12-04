//! Bounded AF DAC trial. No generic register access or persistent setting.
use super::*;
use ferrite_core::digital::{af, RxMode};

impl Radio {
    #[inline(never)] // Rare control path: keep its frame separate from Radio::cmd.
    pub(super) fn c4fm_af(&mut self, source: u32, level: u8) {
        // speech_route verifies PTT, current PA2 source, tuned chip/frequency, Raw9,
        // receive ownership, mode, mute/tone/probe state and ADC capture.
        if level > 15 || source == 0 || source != self.digital_rx
            || self.digital_mode != RxMode::C4fm || !self.speech_route() { return; }
        self.speech_cancel(false);
        crate::tasks::hf_digital::set_source(None);
        let _ = af::choose(level);
        self.retune(self.active);
    }
}
