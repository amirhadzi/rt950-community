//! Receive-only text on the SI4732's sideband audio or a tuned BK4829's FM audio.

use super::dsp::HF_TEXT;
use crate::chan::DSP;
use core::cell::Cell;
use embassy_sync::blocking_mutex::{raw::CriticalSectionRawMutex, Mutex};
use ferrite_app::App;
use ferrite_core::audioout::slot_source;
use ferrite_core::decoders::HfDigital;
use ferrite_core::freq::Freq10;
use ferrite_core::msg::{DspCmd, LiveAll, ModeLive};

// The radio task publishes PA2's actual source and a counter of route changes together. The DSP
// task uses the counter to discard a half-buffer even if PA2 left and returned within 8 ms.
type Route = Option<(u8, u32, bool)>; // chip, packed slot/frequency, discriminator route
static PA2: Mutex<CriticalSectionRawMutex, Cell<(Route, u32)>> = Mutex::new(Cell::new((None, 0)));

pub(super) fn set_source(source: Route) {
    #[cfg(feature = "c4fm-speech")]
    if PA2.lock(Cell::get).0 != source { super::speech::revoke(); }
    PA2.lock(|v| {
        let (old, generation) = v.get();
        if source != old {
            v.set((source, generation.wrapping_add(1)));
        }
    });
}

pub(super) fn source() -> (Route, u32) {
    PA2.lock(Cell::get)
}

/// Only the radio task changes PA2's route. A retune on the other chip leaves this audio continuous.
pub(super) fn retuning(chip: u8) {
    if source().0.is_some_and(|(n, _, _)| n == chip) {
        set_source(None);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tuning {
    Hf(HfDigital, Freq10, i16, bool),
    Slot(HfDigital, u8, Freq10, bool),
}

pub struct Receiver {
    tuning: Option<Tuning>,
    run: u16,
}

impl Receiver {
    pub const fn new() -> Self {
        Self { tuning: None, run: 0 }
    }

    #[inline(never)]
    pub fn poll(&mut self, app: &mut App, live: &LiveAll, #[cfg(any(feature = "c4fm-data", feature = "dstar-data"))] store: &crate::store::Store) {
        let want = match live.mode {
            _ if live.tx.keyed => None,
            ModeLive::Hf { freq, si4732: true, loading: 255, .. } =>
                app.hf_decoder_config().filter(|&(_, dial, _, _)| freq == dial)
                    .map(|(m, f, b, r)| Tuning::Hf(m, f, b, r)),
            ModeLive::Off => app.slot_digital_config().map(|(m, s, f, r)| Tuning::Slot(m, s, f, r)),
            _ => None,
        };
        if want != self.tuning {
            let run = self.run.wrapping_add(1);
            let (mode, reverse, source) = match want {
                None => (HfDigital::Off, false, 0),
                Some(Tuning::Hf(mode, _, _, reverse)) => (mode, reverse, 0),
                Some(Tuning::Slot(mode, slot, freq, reverse)) => (mode, reverse, slot_source(slot, freq)),
            };
            if DSP.try_send(DspCmd::HfDigital { mode, run, reverse, source }).is_ok() {
                self.tuning = want;
                self.run = run;
            }
        }
        while let Ok((run, byte)) = HF_TEXT.try_receive() {
            if want == self.tuning && run == self.run {
                match want {
                    Some(Tuning::Hf(..)) => app.hf_decoded_byte(byte),
                    Some(Tuning::Slot(..)) => app.slot_decoded_byte(byte),
                    None => {}
                }
            }
        }
        #[cfg(feature = "dv-metadata")]
        while let Ok(event) = super::dsp::DIGITAL_HEADERS.try_receive() {
            let (route, generation) = source();
            if let Some(Tuning::Slot(mode, slot, freq, _)) = want.filter(|_| want == self.tuning) {
                if route.is_some_and(|(_, actual, flat)| flat && actual == slot_source(slot, freq))
                    && event.belongs_to(self.run, generation, mode) {
                    #[cfg(not(any(feature = "c4fm-data", feature = "dstar-data")))]
                    app.slot_decoded_metadata(event.metadata);
                    #[cfg(any(feature = "c4fm-data", feature = "dstar-data"))]
                    app.slot_decoded_from(event.metadata, ferrite_app::data::Data::fix(store).map(|fix| fix.pos));
                }
            }
        }
    }
}
