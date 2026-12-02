//! A personal build's Morse reader (`hacker`), its side of the UI task: while the Signals screen's Morse page is up the
//! DSP task's decoder slot is the reader's ([`DspCmd::Morse`]); each over it reads comes back on [`MORSE_RX`].

use super::dsp::{MORSE_RX, MORSE_TONE};
use crate::chan::DSP;
use core::sync::atomic::Ordering::Relaxed;
use ferrite_app::App;
use ferrite_core::msg::DspCmd;

pub struct Morse {
    /// What the DSP task was last told.
    on: bool,
}

impl Morse {
    pub const fn new() -> Self {
        Morse { on: false }
    }

    /// One turn of the UI task's loop, in a frame of its own.
    #[inline(never)]
    pub fn poll(&mut self, app: &mut App) {
        let want = app.signals_morse();
        if self.on != want && DSP.try_send(DspCmd::Morse(want)).is_ok() {
            self.on = want;
        }
        if want {
            let t = MORSE_TONE.load(Relaxed);
            app.morse_tone((t >> 1) as u16, t & 1 != 0);
        }
        while let Ok(o) = MORSE_RX.try_receive() {
            app.morse_heard(&o);
        }
    }
}
