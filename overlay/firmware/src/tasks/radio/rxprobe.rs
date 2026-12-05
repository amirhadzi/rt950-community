//! Private RX audio isolation probe. Radio owns DAC1, the speaker and all cancellation.
//! Never calls audio::play_start (that enables PC12), mute_for_notes, or an RF write.

use super::*;
use core::sync::atomic::Ordering::Relaxed;
use ferrite_core::rxprobe::{Command, Phase, Stop};

fn ptt() -> bool {
    use crate::board::{KEY_PTT, KEY_SIDE1, KEY_SIDE2};
    !KEY_PTT.read() || !KEY_SIDE1.read() || !KEY_SIDE2.read()
}

impl Radio {
    /// Require the exact live RX-only FM source, with the actual AF output still Raw9.
    /// A connected speaker accessory prevents an unambiguous amplifier-off baseline.
    fn rxprobe_allowed(&mut self) -> bool {
        if cfg!(feature = "bench") || self.path.keyed().is_some() || self.muted
            || self.hf.is_some() || self.sat.is_some() || self.acars.is_some()
            || self.scope.is_some() || self.counter.is_some() || self.tsearch.is_some()
            || self.si.mode().is_some() || self.seek.is_some()
            || self.scans.iter().any(|s| s.running())
            || crate::chan::ACCESSORY.load(Relaxed) & ferrite_core::acc::ON != 0
            || !crate::hal::audio::CAPTURING.load(Relaxed)
            || crate::hal::audio::MIC_INJECT.out_level()
        { return false; }
        #[cfg(feature = "tx")]
        if self.xb.is_some() { return false; }
        let slot = self.active;
        let s = &self.slots[slot as usize];
        if !s.rx_only || s.am || self.user_off & 1 << slot != 0 { return false; }
        let source = ferrite_core::audioout::slot_source(slot, s.rx_freq());
        if source == 0 || source != self.digital_rx { return false; }
        let Some((chip, actual, flat)) = crate::tasks::hf_digital::source().0 else { return false };
        if !flat || actual != source || chip >= 2
            || self.tuned[chip as usize] != Some((slot, s.rx_freq()))
            || !self.rx_set[chip as usize].is_some_and(|rx| rx.data)
            || self.path.rx_now() != Rx::Bk(Sel::rx(s.rx_freq()))
        { return false; }
        self.chip(chip).read(0x47) >> 8 & 15 == 9
    }

    fn rxprobe_apply(&mut self, before: Phase) {
        let after = self.rx_probe.status.phase;
        if before == after { self.live.rx_probe = self.rx_probe.status; return; }
        // PC12 stays low throughout. This is the existing receive-safe GPIO state.
        crate::hal::audio::MIC_INJECT.write(false);
        if after.tone() && !before.tone() {
            crate::hal::tone::start(1000, 5); // 63 DAC counts peak to peak, about 1.5% of full scale
        } else if !after.tone() && before.tone() {
            crate::hal::tone::stop();
        }
        speaker(after.speaker());
        self.live.rx_probe = self.rx_probe.status;
    }

    pub(super) fn rxprobe_command(&mut self, command: Command) {
        #[cfg(feature = "c4fm-speech")]
        self.voice_key(command);
        let before = self.rx_probe.status.phase;
        let now = now_ms() as u32;
        match command {
            Command::Start => {
                let allowed = self.rxprobe_allowed() && !crate::hal::tone::playing()
                    && !SPEAKER_ON.load(Relaxed);
                if self.rx_probe.start(now, self.digital_rx, allowed, ptt()) {
                    #[cfg(feature = "tx")]
                    { self.tx.plan = None; }
                }
            }
            Command::Stop => self.rx_probe.stop(now, Stop::Requested),
            Command::Key => self.rx_probe.stop(now, if ptt() { Stop::Ptt } else { Stop::Key }),
            Command::PttDown => self.rx_probe.stop(now, Stop::Ptt),
            Command::PttUp => self.rx_probe.release(ptt()),
        }
        self.rxprobe_apply(before);
    }

    pub(super) fn rxprobe_tick(&mut self) {
        if !self.rx_probe.active() { return; }
        let before = self.rx_probe.status.phase;
        let valid = self.rxprobe_allowed();
        self.rx_probe.tick(now_ms() as u32, valid, ptt());
        self.rxprobe_apply(before);
    }

    pub(super) fn rxprobe_stop(&mut self, why: Stop) {
        let before = self.rx_probe.status.phase;
        self.rx_probe.stop(now_ms() as u32, if ptt() { Stop::Ptt } else { why });
        self.rxprobe_apply(before);
    }

    #[cfg(feature = "tx")]
    pub(super) fn rxprobe_refuse_tx(&mut self) -> bool {
        let before = self.rx_probe.status.phase;
        let refused = self.rx_probe.refuse_tx(now_ms() as u32);
        self.rxprobe_apply(before);
        refused
    }
}
