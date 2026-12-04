//! Optional receive audio isolation experiment. No RF or GPIO access lives here.
//! A run lasts 800 ms; cancellation never starts a new tone or clears a PTT latch.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command { Start, Stop, Key, PttDown, PttUp }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase { #[default] Off, Baseline, Dac, Speaker }

impl Phase {
    pub fn tone(self) -> bool { matches!(self, Self::Dac | Self::Speaker) }
    pub fn speaker(self) -> bool { self == Self::Speaker }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Stop { #[default] None, Complete, Requested, Key, Ptt, Route, Refused, Command }

/// Retained after completion for aligning the USB recording. Times are MCU uptime ms.
/// Zero phase times mean that phase was never reached (apart from a start at boot).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub source: u32,
    pub started: u32,
    pub dac_at: u32,
    pub speaker_at: u32,
    pub ended: u32,
    pub phase: Phase,
    pub stop: Stop,
    pub tx_blocked: bool,
}

#[derive(Default)]
pub struct Probe { pub status: Status }

impl Probe {
    pub fn active(&self) -> bool { self.status.phase != Phase::Off }

    /// `allowed` is the radio owner's route, RX-only, capture and resource check.
    pub fn start(&mut self, now: u32, source: u32, allowed: bool, ptt: bool) -> bool {
        // A repeated start cannot extend the deadline or erase evidence from a run.
        if self.active() { return false; }
        if !allowed || source == 0 || ptt || self.status.tx_blocked {
            self.status.stop = Stop::Refused;
            return false;
        }
        self.status = Status { source, started: now, phase: Phase::Baseline, ..Status::default() };
        true
    }

    pub fn stop(&mut self, now: u32, why: Stop) {
        if self.active() {
            self.status.phase = Phase::Off;
            self.status.ended = now;
            self.status.stop = why;
            if why == Stop::Ptt { self.status.tx_blocked = true; }
        }
    }

    /// Release is explicit, so queued key-up commands cannot key after a fast PTT tap.
    pub fn release(&mut self, physically_pressed: bool) {
        if !physically_pressed { self.status.tx_blocked = false; }
    }

    pub fn refuse_tx(&mut self, now: u32) -> bool {
        let refuse = self.active() || self.status.tx_blocked;
        self.stop(now, Stop::Ptt);
        refuse
    }

    pub fn tick(&mut self, now: u32, source_ok: bool, ptt: bool) {
        if !self.active() { return; }
        if ptt { return self.stop(now, Stop::Ptt); }
        if !source_ok { return self.stop(now, Stop::Route); }
        let elapsed = now.wrapping_sub(self.status.started);
        if elapsed >= 800 { return self.stop(now, Stop::Complete); }
        if elapsed >= 500 {
            if self.status.phase != Phase::Speaker { self.status.speaker_at = now; }
            // A late wake may skip the muted DAC phase; record when DAC really starts.
            if !self.status.phase.tone() { self.status.dac_at = now; }
            self.status.phase = Phase::Speaker;
        } else if elapsed >= 200 {
            if self.status.phase != Phase::Dac { self.status.dac_at = now; }
            self.status.phase = Phase::Dac;
        }
    }

    pub fn deadline(&self) -> Option<u32> {
        let offset = match self.status.phase { Phase::Off => return None, Phase::Baseline => 200, Phase::Dac => 500, Phase::Speaker => 800 };
        Some(self.status.started.wrapping_add(offset))
    }
}

/// Commands that may run while the probe owns DAC1. All others stop it first,
/// including tuning, mode changes, beeps, shutdown and changes to slot settings.
pub fn compatible(command: &crate::msg::RadioCmd, source: u32, mode: crate::digital::RxMode) -> bool {
    use crate::msg::RadioCmd as C;
    match command {
        C::RxAudioProbe(_) | C::Activity | C::Lease | C::Awake(_) => true,
        C::DigitalRx { source: s, mode: m } => *s == source && *m == mode,
        #[cfg(feature = "c4fm-speech")]
        C::C4fmAf { .. } => true, // The Radio owner validates before cancelling or changing anything.
        // These reach the explicit TX refusal before any hardware change.
        C::TxPlan { .. } | C::Transmit { .. } | C::TransmitData { .. } => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::RadioCmd;

    fn running(at: u32) -> Probe {
        let mut p = Probe::default();
        assert!(p.start(at, 1234, true, false));
        p
    }

    #[test]
    fn phases_have_fixed_deadline_and_retained_actual_times() {
        let mut p = running(1000);
        assert_eq!(p.deadline(), Some(1200));
        p.tick(1199, true, false);
        assert_eq!(p.status.phase, Phase::Baseline);
        p.tick(1203, true, false);
        assert_eq!((p.status.phase, p.status.dac_at), (Phase::Dac, 1203));
        assert!(!p.status.phase.speaker());
        p.tick(1501, true, false);
        assert_eq!((p.status.phase, p.status.speaker_at), (Phase::Speaker, 1501));
        p.tick(1800, true, false);
        assert_eq!((p.status.phase, p.status.stop, p.status.ended), (Phase::Off, Stop::Complete, 1800));
        assert_eq!((p.status.dac_at, p.status.speaker_at), (1203, 1501));
        assert_eq!(p.deadline(), None);
    }

    #[test]
    fn missed_deadlines_and_uptime_wrap_never_extend_tone() {
        let mut p = running(u32::MAX - 99);
        p.tick(100, true, false);
        assert_eq!(p.status.phase, Phase::Dac);
        assert_eq!(p.deadline(), Some(400));
        p.tick(700, true, false);
        assert_eq!(p.status.stop, Stop::Complete);
        let mut p = running(10);
        p.tick(900, true, false);
        assert_eq!((p.status.dac_at, p.status.speaker_at), (0, 0));
        assert!(!p.active());
    }

    #[test]
    fn route_loss_key_and_command_cancel_without_a_later_tone() {
        for why in [Stop::Key, Stop::Requested, Stop::Command] {
            let mut p = running(100);
            p.stop(200, why);
            p.tick(700, true, false);
            assert_eq!((p.status.phase, p.status.stop), (Phase::Off, why));
        }
        let mut p = running(100);
        p.tick(700, false, false);
        assert_eq!((p.status.phase, p.status.stop), (Phase::Off, Stop::Route));
    }

    #[test]
    fn ptt_aborts_and_only_release_clears_tx_refusal() {
        let mut p = running(100);
        p.tick(600, true, true);
        assert_eq!((p.status.phase, p.status.stop), (Phase::Off, Stop::Ptt));
        p.stop(610, Stop::Requested);
        p.tick(620, true, false);
        assert!(p.refuse_tx(630));
        p.release(true);
        assert!(p.refuse_tx(640));
        assert!(!p.start(650, 1234, true, false));
        p.release(false);
        assert!(!p.refuse_tx(660));
    }

    #[test]
    fn queued_or_automatic_tx_is_refused_before_keying() {
        let mut p = running(100);
        assert!(p.refuse_tx(150));
        assert_eq!(p.status.stop, Stop::Ptt);
        assert!(!p.active());
        assert!(p.refuse_tx(160));
    }

    #[test]
    fn start_guards_and_repeat_do_not_extend_run() {
        for (source, allowed, ptt) in [(0, true, false), (1234, false, false), (1234, true, true)] {
            let mut p = Probe::default();
            assert!(!p.start(1, source, allowed, ptt));
            assert!(!p.active());
        }
        let mut p = running(100);
        assert!(!p.start(700, 1234, true, false));
        assert_eq!(p.status.started, 100);
        p.tick(900, true, false);
        assert!(!p.active());
    }

    #[test]
    fn only_non_mutating_route_commands_and_guarded_tx_are_compatible() {
        assert!(compatible(&RadioCmd::DigitalRx { source: 1234, mode: crate::digital::RxMode::Dstar }, 1234, crate::digital::RxMode::Dstar));
        assert!(!compatible(&RadioCmd::DigitalRx { source: 0, mode: crate::digital::RxMode::Dstar }, 1234, crate::digital::RxMode::Dstar));
        for c in [RadioCmd::Tune(1234), RadioCmd::Active(0), RadioCmd::Shutdown,
                  RadioCmd::Beep { hz: 1000, ms: 100 }, RadioCmd::Watch(7)] {
            assert!(!compatible(&c, 1234, crate::digital::RxMode::Dstar), "{c:?}");
        }
        assert!(compatible(&RadioCmd::Transmit { slot: 0, on: true }, 1234, crate::digital::RxMode::Dstar));
        assert!(compatible(&RadioCmd::Lease, 1234, crate::digital::RxMode::Dstar));
        assert!(!compatible(&RadioCmd::DigitalRx { source: 1234, mode: crate::digital::RxMode::C4fm }, 1234, crate::digital::RxMode::Dstar));
    }
}
