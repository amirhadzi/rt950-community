//! Receive-only amplitude measurements. One RSSI read a sample, on the same executor as the regular receiver.

use super::{Radio, Rx as PathRx, Sel};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant};
use ferrite_core::freq::Freq10;
use ferrite_core::pulse::{Detector, Summary, SAMPLE_US};

/// The latest status and result for a capture session, taken by the UI task.
pub(crate) static RESULT: Signal<CriticalSectionRawMutex, Result> = Signal::new();

#[derive(Clone, Copy)]
pub(crate) struct Result {
    pub(crate) run: u8,
    pub(crate) ready: bool,
    pub(crate) summary: Option<Summary>,
}

#[derive(Default)]
pub(super) struct Rx {
    detector: Detector,
    target: Option<(u8, Freq10)>,
    run: u8,
    ready: bool,
    pub(super) due: Option<Instant>,
}

impl Rx {
    pub(super) fn start(&mut self, slot: u8, run: u8, freq: Freq10) {
        *self = Self::default();
        if freq != 0 && (slot as usize) < super::SLOTS {
            self.target = Some((slot, freq));
            self.run = run;
            self.due = Some(Instant::now());
        }
    }
}

impl Radio {
    #[inline(never)]
    pub(super) fn pulse_sample(&mut self) {
        let Some((s, f)) = self.pulse.target else { return };
        let at = Instant::now();
        #[cfg(feature = "tx")]
        let crossband = self.xb.is_some();
        #[cfg(not(feature = "tx"))]
        let crossband = false;
        let n = self.hop.chip().filter(|&n| {
            self.active == s
                && self.slots[s as usize].freq == f
                && !self.scans[s as usize].running()
                && self.tuned[n as usize] == Some((s, self.slots[s as usize].rx_freq()))
                && self.path.rx_now() == PathRx::Bk(Sel::rx(f))
                && self.path.keyed().is_none()
                && !crossband
                && self.hf.is_none()
                && self.sat.is_none()
                && self.acars.is_none()
                && self.scope.is_none()
                && self.counter.is_none()
                && self.tsearch.is_none()
                && !self.save.asleep()
        });
        self.pulse.due = Some(at + Duration::from_micros(if n.is_some() { SAMPLE_US as u64 } else { 10_000 }));
        let summary = if let Some(n) = n {
            let dbm = self.chip(n).rssi_dbm();
            self.pulse.detector.feed(at.as_micros() as u32, dbm)
        } else {
            self.pulse.detector = Detector::default();
            None
        };
        let ready = self.pulse.detector.ready();
        if ready != self.pulse.ready || summary.is_some() {
            self.pulse.ready = ready;
            RESULT.signal(Result { run: self.pulse.run, ready, summary });
        }
    }
}
