//! Optional receive speech. The decoder and its queues belong only to DSP.
//! Radio grants the amplifier; these atomics carry no sample buffers or pointers.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use ferrite_core::decoders::Decoder;
#[cfg(feature = "rx-audio-probe")]
use ferrite_core::c4voice::probe::RT950_C4FM_PROBE as PROBE;
use crate::hal::{audio, clock, time};

static SOURCE: AtomicU32 = AtomicU32::new(0);
static REQUEST: AtomicU32 = AtomicU32::new(0);
static PERMIT: AtomicU32 = AtomicU32::new(0);
static EPOCH: AtomicU32 = AtomicU32::new(0);
static FAULT: AtomicBool = AtomicBool::new(false);
static TEST: AtomicU32 = AtomicU32::new(0);
static COUNTS: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
/// The leak canceller's readback (DSP's, each wake): what it left of the decoder's sample power while speech
/// played, in parts per 10 000 (low 16 bits), and above that its tracker's counts (`dsp::cancel`).
static ECHO: AtomicU32 = AtomicU32::new(0);

pub(super) fn source() -> u32 { SOURCE.load(Relaxed) }
pub(super) fn epoch() -> u32 { EPOCH.load(Relaxed) }
pub(super) fn test_source() -> u32 { TEST.load(Relaxed) }
pub(super) fn requested() -> u32 { REQUEST.load(Relaxed) }
pub(super) fn speaker() -> bool { let p = PERMIT.load(Relaxed); p != 0 && p == REQUEST.load(Relaxed) && !FAULT.load(Relaxed) }

/// Called before a route/tone/TX takeover. The short critical section prevents
/// a preempted Radio grant from being stored after DSP has revoked the session.
pub(super) fn revoke() {
    critical_section::with(|_| {
        REQUEST.store(0, Relaxed);
        PERMIT.store(0, Relaxed);
        TEST.store(0, Relaxed);
        EPOCH.fetch_add(1, Relaxed);
        audio::rx_play_stop();
    });
}

pub(super) fn configure(source: u32) {
    critical_section::with(|_| {
        revoke();
        SOURCE.store(source, Relaxed);
        FAULT.store(false, Relaxed);
    });
}

/// Radio calls this after checking its own RF path, source, PTT and mute state.
pub(super) fn permit(source: u32) {
    critical_section::with(|_| {
        PERMIT.store(if source != 0 && source == SOURCE.load(Relaxed)
            && source == REQUEST.load(Relaxed) && !FAULT.load(Relaxed) { source } else { 0 }, Relaxed);
    });
}

#[cfg(feature = "rx-audio-probe")]
pub(super) fn arm_test(source: u32) {
    critical_section::with(|_| {
        revoke();
        TEST.store(source, Relaxed);
        FAULT.store(false, Relaxed);
    });
}

fn ptt() -> bool {
    use crate::board::{KEY_PTT, KEY_SIDE1, KEY_SIDE2};
    !KEY_PTT.read() || !KEY_SIDE1.read() || !KEY_SIDE2.read()
}

fn valid(source: u32) -> bool {
    source != 0 && source == SOURCE.load(Relaxed) && !ptt()
        && super::hf_digital::source().0.is_some_and(|(_, actual, flat)| flat && actual == source)
}

pub(super) struct Playback { epoch: u32, adc_late: u32, dac_late: u32, drain: u8, deferred: bool }

impl Playback {
    pub const fn new() -> Self { Self { epoch: 0, adc_late: 0, dac_late: 0, drain: 0, deferred: false } }
    pub fn synced(&mut self) {
        self.epoch = epoch();
        self.adc_late = audio::ADC_LATE.load(Relaxed);
        self.dac_late = audio::DAC_LATE.load(Relaxed);
    }
    pub fn sync(&mut self, slot: &mut Decoder) {
        if self.adc_late != audio::ADC_LATE.load(Relaxed) || self.dac_late != audio::DAC_LATE.load(Relaxed) { revoke(); }
        if self.epoch != epoch() {
            if let Decoder::C4fmVoice(voice, _) = slot { voice.get_mut().reset(); }
            self.drain = 0;
            self.deferred = false;
        }
        self.synced();
    }
}

// Only bounded integer work: no publication, codec reset or other C calls.
fn write_half(voice: &mut ferrite_core::c4voice::Voice, half: usize, masked: bool) -> bool {
    let mut missing = false;
    for chunk in audio::DAC_BUF[half * ferrite_core::audio::BLOCK_DAC..(half + 1) * ferrite_core::audio::BLOCK_DAC].chunks(8) {
        if masked { audio::rx_refill_poll(); }
        for sample in chunk {
            let value = voice.sample().unwrap_or_else(|| { missing = true; 0 });
            // Use the codec's signed PCM range. The volume knob sets listening level;
            // extra attenuation here made ordinary speech nearly inaudible.
            sample.store(ferrite_core::audio::to_dac(value), Relaxed);
        }
    }
    !missing
}

fn fill(voice: &mut ferrite_core::c4voice::Voice, half: usize) -> bool {
    voice.publish();
    let full = write_half(voice, half, false);
    if full { voice.publish(); } else { voice.underflow(); }
    full
}

/// Called before processing the next ADC half. 8 ms ADC wakes service a 16 ms DAC half.
pub(super) fn service_dac(playback: &mut Playback, slot: &mut Decoder, source: u32) -> u32 {
    let started = time::cycles();
    #[cfg(feature = "rx-audio-probe")]
    PROBE.wake();
    playback.deferred = false;
    if let Decoder::C4fmVoice(voice, _) = slot {
        service(playback, voice.get_mut(), source, true);
    } else { audio::rx_play_stop(); }
    #[cfg(feature = "rx-audio-probe")]
    audio::rx_output_observe(); // outside every masked refill, charged to service time
    time::cycles().wrapping_sub(started)
}

fn service(playback: &mut Playback, voice: &mut ferrite_core::c4voice::Voice, source: u32, may_defer: bool) {
    if !valid(source) || FAULT.load(Relaxed) {
        if requested() != 0 || audio::rx_playing() { revoke(); }
        return;
    }
    // Conversion is codec work too. Refuse a low-clock playback session before
    // publishing retained floats or touching the DAC, just as for synthesis.
    if clock::mhz() < 120 && (voice.ready() || voice.prefilled() || audio::rx_playing()) {
        COUNTS[8].fetch_add(1, Relaxed);
        FAULT.store(true, Relaxed);
        revoke();
        voice.reset();
        return;
    }
    if voice.take_discontinuity() {
        REQUEST.store(0, Relaxed);
        PERMIT.store(0, Relaxed);
        audio::rx_play_stop();
        playback.drain = 0;
    }
    if audio::rx_playing() {
        if PERMIT.load(Relaxed) != source { audio::rx_play_stop(); return; }
        // Do not discard a nearly finished unit just because this wake's codec
        // work follows DAC service. Leave the signal unread for a single retry
        // after synthesis; another DMA edge then still increments DAC_LATE.
        if may_defer && playback.drain == 0 && voice.in_progress()
            && voice.pcm_available() < ferrite_core::audio::BLOCK_DAC && audio::DAC_HALF.signaled() {
            playback.deferred = true;
            return;
        }
        if let Some(half) = audio::DAC_HALF.try_take() {
            if playback.deferred && (playback.epoch != epoch()
                || playback.adc_late != audio::ADC_LATE.load(Relaxed)
                || playback.dac_late != audio::DAC_LATE.load(Relaxed)
                || !audio::rx_refillable(half, 16)) {
                // A stale or almost active half must never be written. Retain
                // a visible failed-continuity counter, then cancel the session.
                audio::DAC_LATE.fetch_add(1, Relaxed);
                revoke(); voice.reset(); return;
            }
            if playback.drain != 0 {
                // A shortage was found in the inactive half. Preserve its valid
                // partial tail plus the then-active half before shutting down.
                for sample in &audio::DAC_BUF[usize::from(half) * ferrite_core::audio::BLOCK_DAC..(usize::from(half) + 1) * ferrite_core::audio::BLOCK_DAC] {
                    sample.store(ferrite_core::audio::to_dac(0), Relaxed);
                }
                playback.drain -= 1;
                if playback.drain == 0 {
                    REQUEST.store(0, Relaxed); PERMIT.store(0, Relaxed); audio::rx_play_stop();
                }
            } else {
                let full = if playback.deferred {
                    // Pending synthesis cannot also own a held float frame;
                    // any completed frame was published by synthesize_step.
                    // Keep all C work outside this bounded integer-only mask.
                    let at = time::cycles();
                    let copied = critical_section::with(|_| {
                        (valid(source) && PERMIT.load(Relaxed) == source && audio::rx_refillable(half, 16))
                            .then(|| write_half(voice, usize::from(half), true))
                    });
                    if time::cycles().wrapping_sub(at) / clock::mhz().max(1) > 1_000 {
                        COUNTS[8].fetch_add(1, Relaxed); FAULT.store(true, Relaxed);
                        revoke(); voice.reset(); return;
                    }
                    if !valid(source) || PERMIT.load(Relaxed) != source { revoke(); voice.reset(); return; }
                    if copied.is_none() || playback.epoch != epoch()
                        || playback.adc_late != audio::ADC_LATE.load(Relaxed)
                        || playback.dac_late != audio::DAC_LATE.load(Relaxed)
                        || !audio::rx_refillable(half, 1) {
                        audio::DAC_LATE.fetch_add(1, Relaxed); revoke(); voice.reset(); return;
                    }
                    let full = copied.unwrap();
                    if !full { voice.underflow(); }
                    full
                } else { fill(voice, usize::from(half)) };
                if !full { playback.drain = 2; }
            }
        }
    } else if voice.prefilled() {
        playback.drain = 0;
        REQUEST.store(source, Relaxed);
        if PERMIT.load(Relaxed) == source {
            let first = fill(voice, 0);
            let second = if first { fill(voice, 1) } else {
                // Even an unexpectedly short first half must not expose stale
                // DAC data or report the same exhausted tail twice.
                for sample in &audio::DAC_BUF[ferrite_core::audio::BLOCK_DAC..] {
                    sample.store(ferrite_core::audio::to_dac(0), Relaxed);
                }
                false
            };
            if !second { playback.drain = 2; }
            let _ = audio::rx_play_start();
        }
    }
    // Software PCM can become empty while its last samples are still in DMA,
    // including a short stream whose amplifier grant arrived after idle age.
    if voice.idle() && !audio::rx_playing() { REQUEST.store(0, Relaxed); PERMIT.store(0, Relaxed); }
}

/// Bounded synthesis work after ADC processing, including modem FEC and USB.
/// A unit may span wakes; at most one unit completes per wake. max_us measures
/// codec work plus conservative DAC service in one wake, not the entire unit.
/// The first over-budget slice disables speech until an explicit new session/test.
/// Below 120 MHz, refuse before entering the codec and count a budget failure.
/// DAC publication is charged even when no new codec stage is attempted.
pub(super) fn synthesize(playback: &mut Playback, slot: &mut Decoder, source: u32, half_started: u32, service_cycles: u32, accept: bool) {
    let Decoder::C4fmVoice(voice, _) = slot else { return };
    let voice = voice.get_mut();
    if !valid(source) || FAULT.load(Relaxed) {
        if playback.deferred { revoke(); voice.reset(); playback.deferred = false; }
        return;
    }
    // feed() may have replaced the pending RF unit or expired a test lease.
    // A deferred wake never starts a replacement BEGIN with a smaller reserve.
    let cancelled = playback.deferred && (voice.take_discontinuity() || !voice.in_progress());
    if cancelled {
        REQUEST.store(0, Relaxed); PERMIT.store(0, Relaxed); audio::rx_play_stop();
        playback.drain = 0; playback.deferred = false;
    }
    let mhz = clock::mhz();
    let divisor = mhz.max(1);
    let mut over_budget = service_cycles / divisor > 4_000
        || time::cycles().wrapping_sub(half_started) / divisor > 6_500;
    COUNTS[7].fetch_max(service_cycles / divisor, Relaxed);
    // A deferred refill needs its own 1 ms inside both unchanged hard limits.
    // No new unit begins here: only the unit already in progress was deferred.
    let reserve = if playback.deferred { 1_000 } else { 0 };
    let begin = time::cycles();
    if accept && !cancelled && voice.ready() {
        over_budget |= mhz < 120;
        if !over_budget {
            // Voice uses the cheap staged begin API. Preparation and harmonic
            // stages each reserve 1 ms inside both unchanged hard limits;
            // DAC service shares that budget. The call cap also bounds tiny
            // stages, and completion always ends this wake's codec work.
            for _ in 0..64 {
                let now = time::cycles();
                let total = now.wrapping_sub(half_started) / mhz;
                if total > 6_500 { over_budget = true; break; }
                let pending = voice.in_progress();
                if (playback.deferred && !pending)
                    || now.wrapping_sub(begin).saturating_add(service_cycles) / mhz >= 3_000 - reserve
                    || total >= 5_500 - reserve {
                    #[cfg(feature = "rx-audio-probe")]
                    PROBE.defer(pending);
                    break;
                }
                if !valid(source) { revoke(); voice.reset(); break; }
                #[cfg(feature = "rx-audio-probe")]
                let stage = (voice.in_progress(), time::cycles());
                let complete = voice.synthesize_step();
                #[cfg(feature = "rx-audio-probe")]
                PROBE.stage(stage.0, time::cycles().wrapping_sub(stage.1) / mhz, complete);
                let took = time::cycles().wrapping_sub(begin).saturating_add(service_cycles) / mhz;
                COUNTS[7].fetch_max(took, Relaxed);
                let total = time::cycles().wrapping_sub(half_started) / mhz;
                over_budget = took > 4_000 || total > 6_500;
                if over_budget || complete { break; }
            }
        }
    }
    if playback.deferred && !over_budget {
        let took = time::cycles().wrapping_sub(begin).saturating_add(service_cycles) / divisor;
        let total = time::cycles().wrapping_sub(half_started) / divisor;
        if took > 3_000 || total > 5_500 { over_budget = true; }
        else { service(playback, voice, source, false); }
        let took = time::cycles().wrapping_sub(begin).saturating_add(service_cycles) / divisor;
        COUNTS[7].fetch_max(took, Relaxed);
        over_budget |= took > 4_000 || time::cycles().wrapping_sub(half_started) / divisor > 6_500;
    }
    playback.deferred = false;
    if over_budget && !FAULT.load(Relaxed) {
        COUNTS[8].fetch_add(1, Relaxed);
        FAULT.store(true, Relaxed);
        revoke();
        voice.reset();
    }
    let s = voice.stats();
    let values = [if voice.test_source() { 2 } else { 1 }, s.rf_units, s.test_units,
        s.decoded, s.rejected, s.overflow, s.underflow];
    for (at, value) in values.into_iter().enumerate() { COUNTS[at].store(value, Relaxed); }
}

pub(super) fn echo_left(left: u32) {
    ECHO.store(left, Relaxed);
}

pub(super) fn stats() -> [u32; 12] {
    let mut out = [0; 12];
    for (at, count) in COUNTS.iter().enumerate() { out[at] = count.load(Relaxed); }
    out[9] = audio::DAC_LATE.load(Relaxed);
    out[10] = audio::ADC_LATE.load(Relaxed);
    out[11] = ECHO.load(Relaxed);
    out
}
