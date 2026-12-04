//! Radio-owned receive speech permission and the bounded private USB test source.
use super::*;
use crate::tasks::speech as playback;
use core::sync::atomic::Ordering::Relaxed;

fn ptt() -> bool {
    use crate::board::{KEY_PTT, KEY_SIDE1, KEY_SIDE2};
    !KEY_PTT.read() || !KEY_SIDE1.read() || !KEY_SIDE2.read()
}

impl Radio {
    pub(super) fn speech_route(&mut self) -> bool {
        if self.path.keyed().is_some() || self.muted || ptt() || crate::hal::tone::playing()
            || self.hf.is_some() || self.sat.is_some() || self.acars.is_some()
            || self.scope.is_some() || self.counter.is_some() || self.tsearch.is_some()
            || self.si.mode().is_some() || self.scans.iter().any(|s| s.running())
            || crate::hal::audio::MIC_INJECT.out_level()
            || !crate::hal::audio::CAPTURING.load(Relaxed)
        { return false; }
        #[cfg(feature = "tx")]
        if self.xb.is_some() { return false; }
        #[cfg(feature = "rx-audio-probe")]
        if self.rx_probe.active() { return false; }
        let slot = self.active;
        let s = &self.slots[slot as usize];
        if s.am || (self.user_off | self.user_mute) & 1 << slot != 0 { return false; }
        let source = ferrite_core::audioout::slot_source(slot, s.rx_freq());
        if self.digital_mode != ferrite_core::digital::RxMode::C4fm
            || source == 0 || source != self.digital_rx || source != playback::source() { return false; }
        let Some((chip, actual, flat)) = crate::tasks::hf_digital::source().0 else { return false };
        if !flat || actual != source || chip >= 2 || self.tuned[chip as usize] != Some((slot, s.rx_freq()))
            || !self.rx_set[chip as usize].is_some_and(|rx| rx.data)
            || self.path.rx_now() != Rx::Bk(Sel::rx(s.rx_freq())) { return false; }
        self.chip(chip).read(0x47) >> 8 & 15 == 9
    }

    pub(super) fn speech_cancel(&mut self, ptt_stop: bool) {
        #[cfg(feature = "rx-audio-probe")]
        if self.voice_test_until != 0 {
            self.voice_test_until = 0;
            self.voice_test_block |= ptt_stop;
        }
        #[cfg(feature = "rx-audio-probe")]
        if ptt_stop { ferrite_core::digital::af::session(false); }
        let _ = ptt_stop;
        let owned = playback::speaker() || crate::hal::audio::rx_playing();
        playback::revoke();
        if owned { speaker(false); }
    }

    pub(super) fn speech_tick(&mut self) {
        #[cfg(feature = "rx-audio-probe")]
        if self.voice_test_until != 0 {
            let now = now_ms() as u32;
            if ptt() || now.wrapping_sub(self.voice_test_until) < u32::MAX / 2 || playback::test_source() == 0 {
                self.speech_cancel(ptt());
            }
        }
        let requested = playback::requested();
        if requested != 0 {
            if self.speech_route() { playback::permit(requested); }
            else { self.speech_cancel(ptt()); }
        } else { playback::permit(0); }
    }

    pub(super) fn speech_before_command(&mut self, c: &RadioCmd) {
        use RadioCmd as C;
        #[cfg(feature = "rx-audio-probe")]
        if matches!(c, C::Transmit { on: true, .. } | C::TransmitData { on: true, .. }) {
            ferrite_core::digital::af::session(false);
        }
        let compatible = match c {
            C::Activity | C::Awake(_) | C::Lease | C::TxPlan { .. } | C::Transmit { .. } | C::TransmitData { .. } => true,
            // Tone methods retain their usual play/skip checks before taking DAC ownership.
            C::Beep { .. } | C::Chime { .. } | C::BootSound { .. } => true,
            C::DigitalRx { source, mode } => *source == self.digital_rx && *mode == self.digital_mode,
            #[cfg(feature = "rx-audio-probe")]
            C::VoiceTest(_) | C::VoiceBits(_) | C::RxAudioProbe(_) | C::C4fmAf { .. } => true,
            _ => false,
        };
        if !compatible {
            #[cfg(feature = "rx-audio-probe")]
            ferrite_core::digital::af::session(false);
            self.speech_cancel(ptt());
        }
    }

    #[cfg(feature = "rx-audio-probe")]
    pub(super) fn voice_test(&mut self, on: bool) {
        if !on { return self.speech_cancel(false); }
        let allowed = self.voice_test_until == 0 && !self.voice_test_block && self.slots[self.active as usize].rx_only
            && self.speech_route() && !cfg!(feature = "bench") && crate::chan::ACCESSORY.load(Relaxed) & ferrite_core::acc::ON == 0;
        if !allowed {
            self.rx_probe.status.stop = ferrite_core::rxprobe::Stop::Refused;
            self.live.rx_probe = self.rx_probe.status;
            return;
        }
        self.speech_cancel(false);
        #[cfg(feature = "tx")]
        { self.tx.plan = None; }
        playback::arm_test(self.digital_rx);
        if crate::chan::DSP.try_send(ferrite_core::msg::DspCmd::VoiceTest(true)).is_err() {
            self.speech_cancel(false);
            self.rx_probe.status.stop = ferrite_core::rxprobe::Stop::Refused;
            self.live.rx_probe = self.rx_probe.status;
            return;
        }
        self.voice_test_until = (now_ms() as u32).wrapping_add(10_000);
    }

    #[cfg(feature = "rx-audio-probe")]
    pub(super) fn voice_bits(&mut self, bits: [u8; 7]) {
        if self.voice_test_until != 0 && !ptt() && playback::test_source() == self.digital_rx {
            let _ = crate::chan::DSP.try_send(ferrite_core::msg::DspCmd::VoiceBits(bits));
        }
    }

    #[cfg(all(feature = "rx-audio-probe", feature = "tx"))]
    pub(super) fn voice_refuse_tx(&mut self) -> bool {
        let blocked = self.voice_test_until != 0 || self.voice_test_block;
        if blocked { self.speech_cancel(true); }
        blocked
    }

    #[cfg(feature = "rx-audio-probe")]
    pub(super) fn voice_key(&mut self, command: ferrite_core::rxprobe::Command) {
        use ferrite_core::rxprobe::Command;
        match command {
            Command::PttDown => self.speech_cancel(true),
            Command::PttUp => { if !ptt() { self.voice_test_block = false; } }
            Command::Start | Command::Stop | Command::Key => self.speech_cancel(ptt()),
        }
    }
}
