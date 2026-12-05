//! Bounded C4FM DN speech, owned entirely by the DSP task's decoder slot.
//! A FICH CRC does not validate voice bits. Missing/rejected units produce silence.

use core::mem::MaybeUninit;
use umvoice::{DecodeStatus, State};

// Speech alone selects the experimental modem. Metadata-only builds and the
// public uc4fm::Receiver retain their existing implementation.
type Receiver = uc4fm::AdaptiveReceiver;
const _: () = assert!(core::mem::size_of::<Receiver>() <= 2016);
const _: () = assert!(core::mem::align_of::<Receiver>() <= 8);
const _: () = assert!(!core::mem::needs_drop::<Receiver>());

#[cfg(feature = "rx-audio-probe")]
#[path = "c4voice/probe.rs"]
pub mod probe;

pub mod echo;

#[cfg(test)]
#[path = "../../../digimodes/uc4fm/tests/common/mod.rs"]
mod receive_fixtures;

#[cfg(test)]
mod gap_tests;

const UNITS: usize = 12; // two bursts plus phase margin, stored as seven-byte units
const SAMPLES: usize = 160;
const START_RESERVE: u8 = 7; // three decoded plus seven encoded units: two full bursts
const START_QUIET: u32 = 24_000 * 160 / 1_000;
const HISTORY_BOUNDARY: u8 = 0x80; // internal packed-unit flag, never host input
const _: () = assert!(UNITS <= 15); // probe snapshot reserves four bits for queue length

// A named modem template stays in fast flash. Codec state and speech queues are
// initialized in their final slot; no whole-Voice template or stack copy exists.
static INITIAL_RECEIVER: Receiver = Receiver::new();

/// A safe, lazily initialized field for the decoder enum. Even a caller-created
/// fresh Slot cannot expose uninitialized Voice state through its public API.
pub struct Slot { value: MaybeUninit<Voice>, initialized: bool }

impl Slot {
    pub const fn new() -> Self { Self { value: MaybeUninit::uninit(), initialized: false } }
    #[cfg(feature = "rx-audio-probe")]
    pub fn probe_cancel(&self) {
        if self.initialized {
            // SAFETY: get_mut sets this marker only after initializing Voice.
            unsafe { self.value.assume_init_ref() }.probe_cancel();
        }
    }
    #[inline(never)]
    pub fn get_mut(&mut self) -> &mut Voice {
        if !self.initialized {
            let ptr = self.value.as_mut_ptr();
            // SAFETY: no reference to Voice is formed until every field is valid.
            // The modem is copied from its immutable, pointer-free initial value.
            // Every other field is an integer, bool, array of those, or MaybeUninit;
            // zero is valid for each. The destination is aligned exclusive storage.
            unsafe {
                core::ptr::write_bytes(ptr, 0, 1);
                core::ptr::addr_of_mut!((*ptr).receiver).copy_from_nonoverlapping(&INITIAL_RECEIVER, 1);
            }
            self.initialized = true;
            // SAFETY: the fields were initialized above. reset initializes the
            // vocoder in place before any synthesis is permitted.
            unsafe { self.value.assume_init_mut() }.reset();
        }
        // SAFETY: this method is the only access to the private storage and sets
        // initialized only after constructing a valid Voice in its final location.
        unsafe { self.value.assume_init_mut() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub rf_units: u32,
    pub test_units: u32,
    pub decoded: u32,
    pub rejected: u32,
    pub overflow: u32,
    pub underflow: u32,
}

/// Fixed queues, separate from the codec so the scheduling contract is host-tested.
struct Buffers {
    units: [[u8; 7]; UNITS],
    pcm: [[i16; SAMPLES]; 2],
    unit_read: u8,
    unit_len: u8,
    pcm_read: u8,
    pcm_len: u8,
    pcm_at: u8,
}

impl Buffers {
    #[cfg(feature = "rx-audio-probe")]
    fn snapshot(&self, pending: bool, held: bool, ended: bool, test: bool) -> u32 {
        u32::from(self.unit_len) | (u32::from(pending) << 4)
            | (u32::from(held) << 5) | (u32::from(ended) << 6)
            | (u32::from(test) << 7)
            | ((u32::from(self.pcm_len) * SAMPLES as u32 - u32::from(self.pcm_at)) << 8)
    }

    const fn new() -> Self {
        Self { units: [[0; 7]; UNITS], pcm: [[0; SAMPLES]; 2], unit_read: 0,
            unit_len: 0, pcm_read: 0, pcm_len: 0, pcm_at: 0 }
    }

    fn clear(&mut self) {
        self.unit_read = 0;
        self.unit_len = 0;
        self.pcm_read = 0;
        self.pcm_len = 0;
        self.pcm_at = 0;
    }

    fn startup_ready(&self, held: bool, pending: bool, ended: bool, quiet: u32) -> bool {
        let release = ended || quiet >= START_QUIET;
        let full = self.pcm_len == 2 && self.pcm_at == 0 && held;
        // A short stream must not wait forever for a second burst. Start only
        // complete PCM frames, after all its encoded/working input is finished.
        let tail = release && self.pcm_len != 0 && self.pcm_at == 0
            && self.unit_len == 0 && !pending;
        (full && (self.unit_len >= START_RESERVE || release)) || tail
    }

    fn enqueue(&mut self, bits: &[u8; 49], boundary: bool) -> bool {
        let mut packed = [0; 7];
        if bits.iter().any(|b| *b > 1) {
            packed.fill(255);
            packed[6] &= !HISTORY_BOUNDARY;
        }
        else { for (i, bit) in bits.iter().enumerate() { packed[i / 8] |= bit << (i % 8); } }
        if boundary { packed[6] |= HISTORY_BOUNDARY; }
        self.enqueue_packed(&packed)
    }

    fn enqueue_packed(&mut self, bits: &[u8; 7]) -> bool {
        if usize::from(self.unit_len) == UNITS { return false; }
        let at = (usize::from(self.unit_read) + usize::from(self.unit_len)) % UNITS;
        self.units[at] = *bits;
        self.unit_len += 1;
        true
    }

    fn front(&self) -> [u8; 49] {
        let packed = &self.units[usize::from(self.unit_read)];
        if packed[6] & 0x7e != 0 { return [255; 49]; }
        let mut bits = [0; 49];
        for (i, bit) in bits.iter_mut().enumerate() { *bit = (packed[i / 8] >> (i % 8)) & 1; }
        bits
    }

    fn front_boundary(&self) -> bool {
        self.units[usize::from(self.unit_read)][6] & HISTORY_BOUNDARY != 0
    }

    fn consumed(&mut self) {
        self.unit_read = ((usize::from(self.unit_read) + 1) % UNITS) as u8;
        self.unit_len -= 1;
    }

    fn take(&mut self) -> Option<i16> {
        if self.pcm_len == 0 { return None; }
        let value = self.pcm[usize::from(self.pcm_read)][usize::from(self.pcm_at)];
        self.pcm_at += 1;
        if usize::from(self.pcm_at) == SAMPLES {
            self.pcm_at = 0;
            self.pcm_read ^= 1;
            self.pcm_len -= 1;
        }
        Some(value)
    }
}

pub struct Voice {
    receiver: Receiver,
    codec: MaybeUninit<State>,
    buffers: Buffers,
    stats: Stats,
    initialized: bool,
    test: bool,
    test_left: u32,
    quiet_samples: u32,
    discontinuity: bool,
    ended: bool,
    pending: bool,
    held: bool, // one completed frame remains in the codec float workspace
}

impl Voice {
    /// Must be followed by init/reset in final storage before synthesis.
    pub const fn new() -> Self {
        Self { receiver: Receiver::new(), codec: MaybeUninit::uninit(), buffers: Buffers::new(),
            stats: Stats { rf_units: 0, test_units: 0, decoded: 0, rejected: 0, overflow: 0, underflow: 0 },
            initialized: false, test: false, test_left: 0, quiet_samples: 0, discontinuity: false, ended: false, pending: false, held: false }
    }

    pub fn reset(&mut self) {
        #[cfg(feature = "rx-audio-probe")]
        if self.test { self.probe_cancel(); }
        else { probe::RT950_C4FM_PROBE.discard(self.probe_snapshot(), 6); }
        self.receiver.reset();
        self.buffers.clear();
        State::init_in_place(&mut self.codec, 1);
        self.initialized = true;
        self.test = false;
        self.test_left = 0;
        self.quiet_samples = 0;
        self.discontinuity = true;
        self.ended = false;
        self.pending = false;
        self.held = false;
    }

    pub fn stats(&self) -> Stats { self.stats }
    pub fn test_source(&self) -> bool { self.test }
    pub fn prefilled(&self) -> bool {
        self.buffers.startup_ready(self.held, self.pending, self.ended, self.quiet_samples)
    }
    pub fn ready(&self) -> bool { self.initialized && !self.held && (self.pending || self.buffers.unit_len != 0) }
    /// Parameter preparation has completed; the next stage is harmonic work.
    pub fn in_progress(&self) -> bool { self.pending }
    /// Already published samples. A working frame cannot also be held ready.
    pub fn pcm_available(&self) -> usize {
        usize::from(self.buffers.pcm_len) * SAMPLES - usize::from(self.buffers.pcm_at)
    }
    pub fn take_discontinuity(&mut self) -> bool { core::mem::take(&mut self.discontinuity) }

    pub fn push(&mut self, samples: &[i16], mut header: impl FnMut(uc4fm::Header)) {
        #[cfg(feature = "rx-audio-probe")]
        probe::RT950_C4FM_PROBE.rf_samples(samples.len() as u32);
        self.quiet_samples = self.quiet_samples.saturating_add(samples.len() as u32);
        if self.test {
            self.test_left = self.test_left.saturating_sub(samples.len() as u32);
            if self.test_left == 0 { self.reset(); return; }
        }
        // Keep receive processing active during injected playback so its work
        // shares the ADC wake's time budget with synthesis. Test audio remains
        // the sole output source: discard RF headers and payloads below.
        let testing = self.test;
        let (buffers, stats, quiet, codec, discontinuity, ended, pending, held) = (&mut self.buffers, &mut self.stats,
            &mut self.quiet_samples, &mut self.codec, &mut self.discontinuity, &mut self.ended, &mut self.pending, &mut self.held);
        self.receiver.push_frames(samples, |frame| {
            if testing { return; }
            header(frame.header);
            // The terminator follows the last complete payload on air, but the
            // speaker has a prefill delay. Let that payload and both DMA halves drain.
            if frame.header.frame_type == 2 { *ended = true; return; }
            let voice = frame.header.frame_type == 1 && frame.header.data_type == 2;
            let congested = usize::from(buffers.unit_len) + 5 > UNITS;
            let boundary = *quiet > 3_600 && !congested;
            // A gap ends interpolation history at the first new unit, after
            // preceding queued/working/ready audio has finished. Hard route,
            // mode and congestion cancellations still discard their old audio.
            if !voice || congested {
                #[cfg(feature = "rx-audio-probe")]
                probe::RT950_C4FM_PROBE.discard(
                    buffers.snapshot(*pending, *held, *ended, false),
                    if !voice { 4 } else { 5 });
                if voice && congested {
                    stats.overflow = stats.overflow.saturating_add(1);
                }
                buffers.clear();
                State::init_in_place(codec, 1);
                *pending = false;
                *held = false;
                *discontinuity = true;
            }
            if !voice { return; }
            *ended = false;
            *quiet = 0;
            #[cfg(feature = "rx-audio-probe")]
            probe::RT950_C4FM_PROBE.rf_arrival();
            for index in 0..5 {
                let unit = frame.vd2_voice(index).unwrap();
                // Fixed padding detects some corruption; the remaining payload has no CRC.
                // Retain the missing unit's duration. Invalid bits make the codec
                // emit one silent 20 ms frame and clear its parameter history.
                let bits = if unit.pad_ok { unit.bits } else { [255; 49] };
                if buffers.enqueue(&bits, boundary && index == 0) {
                    stats.rf_units = stats.rf_units.saturating_add(1);
                    #[cfg(feature = "rx-audio-probe")]
                    probe::RT950_C4FM_PROBE.rf_input(!unit.pad_ok);
                }
                else { stats.overflow = stats.overflow.saturating_add(1); }
            }
        });
    }

    /// One bounded codec stage. True completes one unit in the existing float
    /// workspace; publication waits for a free PCM slot. The codec owns its input
    /// after begin, so that redundant packed queue entry can be released at once.
    #[inline(never)]
    pub fn synthesize_step(&mut self) -> bool {
        if !self.ready() { return false; }
        // SAFETY: reset initializes the codec in its final storage before use.
        let codec = unsafe { self.codec.assume_init_mut() };
        let completed = if self.pending {
            codec.advance().is_some()
        } else {
            if self.buffers.front_boundary() {
                // ready() excludes held output, so earlier PCM is already in
                // its separate queue. Reset only history, not that audio.
                #[cfg(feature = "rx-audio-probe")]
                probe::RT950_C4FM_PROBE.discard(0, 3);
                codec.reset(1);
            }
            // Preparation is incremental too: the scheduler admits this cheap
            // setup with the same reserve as each following codec stage.
            let started = codec.begin_staged(&self.buffers.front()).is_ok();
            self.buffers.consumed();
            self.pending = started;
            !started
        };
        if !completed { return false; }
        self.pending = false;
        self.held = true;
        self.publish();
        true
    }

    /// Move one completed frame into a free PCM slot. No parameter decoding or
    /// harmonic synthesis occurs here. The caller charges this bounded conversion
    /// to the same ADC wake's codec budget, including when called around DAC fill.
    pub fn publish(&mut self) {
        if !self.held || self.buffers.pcm_len == 2 { return; }
        let output = (usize::from(self.buffers.pcm_read) + usize::from(self.buffers.pcm_len)) % 2;
        // SAFETY: held is set only by a terminal begin/advance of initialized state.
        let status = unsafe { self.codec.assume_init_mut() }.publish_pcm(&mut self.buffers.pcm[output]);
        #[cfg(feature = "rx-audio-probe")]
        if self.test { probe::output::RT950_C4FM_OUTPUT.pcm(&self.buffers.pcm[output]); }
        // Playback gain is applied once, after raw-codec diagnostics. Saturation
        // keeps loud units in the signed PCM range; rejected silence stays zero.
        for sample in &mut self.buffers.pcm[output] { *sample = playback_sample(*sample); }
        self.held = false;
        self.buffers.pcm_len += 1;
        #[cfg(feature = "rx-audio-probe")]
        probe::RT950_C4FM_PROBE.rf_publish(status == DecodeStatus::Decoded);
        if status == DecodeStatus::Decoded { self.stats.decoded = self.stats.decoded.saturating_add(1); }
        else { self.stats.rejected = self.stats.rejected.saturating_add(1); }
    }

    /// The DAC owner copies these into its fixed DMA buffer. None means midscale, never stale speech.
    pub fn sample(&mut self) -> Option<i16> { self.buffers.take() }
    pub fn underflow(&mut self) {
        #[cfg(feature = "rx-audio-probe")]
        probe::RT950_C4FM_PROBE.discard(self.probe_snapshot(), 1);
        // A terminator excuses only an exhausted tail, not unfinished speech
        // discarded while the final queued units are still being synthesized.
        if !self.ended || self.buffers.unit_len != 0 || self.pending || self.held {
            self.stats.underflow = self.stats.underflow.saturating_add(1);
        }
        self.buffers.clear();
        State::init_in_place(&mut self.codec, 1);
        self.pending = false;
        self.held = false;
        self.initialized = true;
        // The HAL still owns valid samples in the current and just-filled DMA
        // halves. It drains those before stopping; do not cut them on the next tick.
    }
    pub fn idle(&self) -> bool { !self.test && self.quiet_samples >= 24_000 / 2 && self.buffers.unit_len == 0 && self.buffers.pcm_len == 0 && !self.pending && !self.held }

    /// Observe a decoder-slot replacement without changing decoder behavior.
    #[cfg(feature = "rx-audio-probe")]
    pub fn probe_cancel(&self) {
        probe::RT950_C4FM_PROBE.discard(self.probe_snapshot(), 2);
    }

    #[cfg(feature = "rx-audio-probe")]
    fn probe_snapshot(&self) -> u32 {
        self.buffers.snapshot(self.pending, self.held, self.ended, self.test)
    }

    #[cfg(feature = "rx-audio-probe")]
    pub(crate) fn rf_probe_start(&self) { probe::RT950_C4FM_PROBE.rf_start(); }

    /// Only the explicitly gated firmware test command can enter this source.
    #[cfg(feature = "rx-audio-probe")]
    pub fn test_start(&mut self) {
        self.reset();
        probe::RT950_C4FM_PROBE.start();
        self.test = true;
        self.test_left = 24_000 * 10;
    }

    #[cfg(feature = "rx-audio-probe")]
    pub fn test_unit(&mut self, packed: [u8; 7]) -> bool {
        if !self.test || packed[6] & 0xfe != 0 { return false; }
        if self.buffers.enqueue_packed(&packed) {
            self.quiet_samples = 0;
            self.stats.test_units = self.stats.test_units.saturating_add(1); true
        }
        else { self.stats.overflow = self.stats.overflow.saturating_add(1); false }
    }
}

#[inline]
fn playback_sample(sample: i16) -> i16 { sample.saturating_mul(4) }

#[cfg(test)]
mod tests {
    use super::*;

    fn finish_unit(voice: &mut Voice) {
        for _ in 0..49 { if voice.synthesize_step() { return; } }
        panic!("one staged begin, 34 preparation and 14 harmonic steps must finish a ready unit");
    }
    fn speech_unit() -> [u8; 7] {
        let mut unit = [0; 7];
        unit[0] = 0x11; // b0=64, V/UV index16, remaining parameters zero
        unit
    }
    fn voice() -> std::boxed::Box<Voice> {
        let mut voice = std::boxed::Box::new(Voice::new()); voice.reset(); voice
    }
    fn fill(voice: &mut Voice, out: &mut [i16]) {
        voice.publish();
        for value in out { *value = voice.sample().expect("completed PCM must be available"); }
        voice.publish();
    }

    #[test]
    fn voice_storage_is_bounded() {
        assert!(core::mem::size_of::<Voice>() < 7400);
        assert!(core::mem::size_of::<Slot>() < 7400);
        assert!(core::mem::size_of::<Buffers>() <= 730);
        let mut slot = std::boxed::Box::new(Slot::new());
        assert_eq!(slot.get_mut().stats(), Stats::default());
        assert!(!slot.get_mut().ready());
        slot.get_mut().stats.decoded = 7;
        assert_eq!(slot.get_mut().stats().decoded, 7);
    }

    #[test]
    fn packed_queue_retains_all_bits_and_invalid_duration_marker() {
        let mut b = Buffers::new();
        let mut bits = [0; 49];
        for i in [0, 7, 8, 32, 48] { bits[i] = 1; }
        assert!(b.enqueue(&bits, false));
        assert_eq!(b.units[0], [0x81, 1, 0, 0, 1, 0, 1]);
        assert_eq!(b.front(), bits);
        b.clear();
        assert!(b.enqueue(&[255; 49], false));
        assert_eq!(b.front(), [255; 49]);
    }

    #[test]
    fn playback_gain_saturates_every_signed_pcm_value_without_wrap() {
        for sample in i16::MIN..=i16::MAX {
            let wide = i32::from(sample) * 4;
            let expected = wide.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            assert_eq!(playback_sample(sample), expected);
        }
        for (sample, expected) in [
            (i16::MIN, i16::MIN), (-8193, i16::MIN), (-8192, i16::MIN),
            (-8191, -32764), (-1, -4), (0, 0), (1, 4), (8191, 32764),
            (8192, i16::MAX), (i16::MAX, i16::MAX),
        ] { assert_eq!(playback_sample(sample), expected); }
    }

    #[test]
    fn completed_lookahead_never_overwrites_pcm_and_counts_only_at_publication() {
        let mut v = voice();
        for _ in 0..3 { assert!(v.buffers.enqueue_packed(&speech_unit())); finish_unit(&mut v); }
        v.quiet_samples = START_QUIET;
        assert!(v.prefilled() && v.held && !v.ready());
        assert_eq!(v.stats.decoded, 2);
        assert_eq!(v.buffers.unit_len, 0);
        let pcm = v.buffers.pcm;
        for _ in 0..3 { assert!(!v.synthesize_step()); v.publish(); }
        assert_eq!(pcm, v.buffers.pcm);
        let mut first = [0; 128]; fill(&mut v, &mut first);
        assert!(v.held); assert_eq!(v.stats.decoded, 2);
        let mut second = [0; 128]; fill(&mut v, &mut second);
        assert!(!v.held); assert_eq!(v.stats.decoded, 3);
        assert_eq!(usize::from(v.buffers.pcm_len) * SAMPLES - usize::from(v.buffers.pcm_at), 224);
        let mut tail = [0; 224]; fill(&mut v, &mut tail);
        assert_eq!(v.sample(), None);
        assert_eq!(v.stats.decoded, 3);
        // Compare with the untouched codec, not a second Voice pipeline. This
        // catches missing or repeated gain across full buffers and lookahead.
        let mut storage = std::boxed::Box::<State>::new_uninit();
        let sequential = State::init_in_place(&mut storage, 1);
        let mut bits = [0; 49]; bits[0] = 1; bits[4] = 1;
        let mut expected = [0; 480];
        let mut changed = false;
        for frame in expected.chunks_mut(SAMPLES) {
            let frame: &mut [i16; SAMPLES] = frame.try_into().unwrap();
            assert_eq!(sequential.decode_pcm(&bits, frame), DecodeStatus::Decoded);
            for sample in frame {
                let gained = (i32::from(*sample) * 4).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                changed |= gained != *sample;
                *sample = gained;
            }
        }
        assert!(changed, "exercise nonzero gain, not only silent output");
        let actual: std::vec::Vec<_> = first.into_iter().chain(second).chain(tail).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn available_pcm_excludes_working_and_held_frames_and_counts_rejected_silence() {
        let mut v = voice();
        v.buffers.enqueue_packed(&speech_unit());
        assert!(!v.synthesize_step());
        assert_eq!(v.pcm_available(), 0);
        finish_unit(&mut v);
        assert_eq!(v.pcm_available(), SAMPLES);
        for _ in 0..2 { v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v); }
        assert!(v.held);
        assert_eq!(v.pcm_available(), 320); // held float frame is not counted twice
        for _ in 0..128 { v.sample().unwrap(); }
        v.publish();
        assert_eq!(v.pcm_available(), 192);
        for _ in 0..32 { v.sample().unwrap(); }
        assert_eq!(v.pcm_available(), 160);
        v.publish();
        assert_eq!(v.pcm_available(), 320);
        for _ in 0..320 { v.sample().unwrap(); }
        assert_eq!(v.pcm_available(), 0);
        v.buffers.enqueue(&[255; 49], false);
        assert!(v.synthesize_step());
        assert_eq!(v.stats.rejected, 1);
        assert_eq!(v.pcm_available(), SAMPLES);
        for _ in 0..128 { assert_eq!(v.sample(), Some(0)); }
        assert_eq!(v.pcm_available(), 32);
        v.reset();
        assert_eq!(v.pcm_available(), 0);
    }

    #[test]
    fn partial_stages_and_ready_rejection_keep_order_and_twenty_ms_duration() {
        let mut v = voice();
        v.buffers.enqueue_packed(&speech_unit());
        assert!(!v.synthesize_step());
        assert!(v.pending);
        assert_eq!(v.buffers.unit_len, 0); // codec now owns this input
        for _ in 0..4 { v.push(&[0; 192], |_| panic!("silence produced RF header")); }
        assert_eq!(v.sample(), None); assert_eq!(v.stats.decoded, 0);
        finish_unit(&mut v);
        v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v);
        v.buffers.enqueue(&[255; 49], false); assert!(v.synthesize_step());
        v.quiet_samples = START_QUIET;
        assert!(v.held && v.prefilled()); assert_eq!(v.stats.rejected, 0);
        let mut prior = [0; 320]; fill(&mut v, &mut prior);
        assert_eq!(v.stats.rejected, 1);
        let mut silence = [1; SAMPLES]; fill(&mut v, &mut silence);
        assert_eq!(silence, [0; SAMPLES]); assert_eq!(v.sample(), None);
    }

    #[test]
    fn ended_tail_keeps_ready_audio_until_publication_then_drains_without_loss_count() {
        let mut v = voice();
        for _ in 0..3 { v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v); }
        v.ended = true; v.quiet_samples = 24_000;
        for _ in 0..320 { assert!(v.sample().is_some()); }
        assert!(v.held && !v.idle());
        v.publish();
        let mut tail = [0; SAMPLES]; fill(&mut v, &mut tail);
        assert!(v.idle()); assert_eq!(v.stats.decoded, 3);
        v.underflow(); assert_eq!(v.stats.underflow, 0);
        assert!(!v.held && !v.pending); assert_eq!(v.sample(), None);
    }

    #[test]
    fn reset_and_underflow_cancel_working_and_ready_frames() {
        let mut fresh = voice(); fresh.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut fresh);
        let mut expected = [0; SAMPLES]; fill(&mut fresh, &mut expected);
        for held in [false, true] { for underrun in [false, true] {
            let mut v = voice();
            for _ in 0..2 { v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v); }
            v.buffers.enqueue_packed(&speech_unit());
            if held { finish_unit(&mut v); assert!(v.held); }
            else { assert!(!v.synthesize_step()); assert!(v.pending); }
            v.quiet_samples = 24_000; assert!(!v.idle());
            if underrun { v.underflow(); } else { v.reset(); }
            assert!(!v.pending && !v.held && !v.ready()); assert_eq!(v.sample(), None);
            assert_eq!(v.stats.decoded, 2); assert_eq!(v.stats.underflow, u32::from(underrun));
            v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v);
            let mut actual = [0; SAMPLES]; fill(&mut v, &mut actual); assert_eq!(actual, expected);
        } }
    }

    // Scheduling model uses production queue operations, with labelled PCM and
    // an injected count of ADC wakes per codec unit. Hardware timings are tested
    // separately. The float workspace is one frame, not a third PCM allocation.
    struct Cadence {
        b: Buffers, working: Option<(usize, u8)>, held: Option<usize>, made: usize,
        accepted: usize, overflow: usize, underflow: usize, played: std::vec::Vec<i16>,
        quiet: u32, ended: bool, first_start: Option<usize>, last_stop: Option<usize>,
    }
    impl Cadence {
        fn publish(&mut self) {
            if self.b.pcm_len == 2 { return; }
            if let Some(id) = self.held.take() {
                let at = (usize::from(self.b.pcm_read) + usize::from(self.b.pcm_len)) % 2;
                self.b.pcm[at].fill(id as i16); self.b.pcm_len += 1; self.made += 1;
            }
        }
        fn fill(&mut self, samples: usize) -> bool {
            self.publish(); let mut missing = false;
            for _ in 0..samples {
                if let Some(value) = self.b.take() { self.played.push(value); } else { missing = true; }
            }
            if missing {
                if !self.ended || self.b.unit_len != 0 || self.working.is_some() || self.held.is_some() {
                    self.underflow += 1;
                }
                self.b.clear(); self.working = None; self.held = None;
            } else { self.publish(); }
            !missing
        }
        fn work(&mut self, wakes: &[u8]) {
            self.publish(); if self.held.is_some() { return; }
            let (id, left) = if let Some(work) = self.working { work } else {
                if self.b.unit_len == 0 { return; }
                let bits = self.b.units[usize::from(self.b.unit_read)];
                let id = usize::from(bits[0]) + usize::from(bits[1]) * 256;
                self.b.consumed(); (id, wakes[id % wakes.len()])
            };
            if left > 1 { self.working = Some((id, left - 1)); return; }
            self.working = None; self.held = Some(id); self.publish();
        }
    }
    fn cadence(wakes: &[u8], phase: usize, offset: i32, jitter: &[i32]) -> Cadence {
        cadence_for(wakes, phase, offset, jitter, 420, false, 1)
    }
    fn cadence_for(wakes: &[u8], phase: usize, offset: i32, jitter: &[i32], units: usize, terminated: bool, grant: usize) -> Cadence {
        let mut m = Cadence { b: Buffers::new(), working: None, held: None, made: 0,
            accepted: 0, overflow: 0, underflow: 0, played: std::vec::Vec::new(),
            quiet: 0, ended: false, first_start: None, last_stop: None };
        let batches = units.div_ceil(5);
        let end_at = offset + (batches - 1) as i32 * 100 + jitter[(batches - 1) % jitter.len()] + 100;
        let (mut batch, mut running, mut request, mut next_dac, mut drain) = (0, false, None, 0, 0);
        for tick in 0..1125 {
            while batch < batches && tick as i32 * 8 >= offset + batch as i32 * 100 + jitter[batch % jitter.len()] {
                for id in batch * 5..(batch * 5 + 5).min(units) {
                    let mut bits = [0; 7]; bits[0] = id as u8; bits[1] = (id >> 8) as u8;
                    if m.b.enqueue_packed(&bits) { m.accepted += 1; m.quiet = 0; } else { m.overflow += 1; }
                }
                batch += 1;
            }
            if terminated && tick as i32 * 8 >= end_at { m.ended = true; }
            if running && tick == next_dac {
                next_dac += 2;
                if drain != 0 { drain -= 1; if drain == 0 { running = false; request = None; m.last_stop = Some(tick); } }
                else if !m.fill(128) { drain = 2; }
            } else if !running && m.b.startup_ready(m.held.is_some(), m.working.is_some(), m.ended, m.quiet) {
                if request.is_some_and(|at| tick >= at + grant) {
                    let first = m.fill(128);
                    let second = first && m.fill(128); // missing half is zero-filled by HAL, not counted as speech
                    if !second { drain = 2; }
                    m.first_start.get_or_insert(tick);
                    running = true; next_dac = tick + 2 + phase;
                } else if request.is_none() { request = Some(tick); }
            }
            m.quiet = m.quiet.saturating_add(192);
            m.work(wakes);
        }
        m
    }

    #[test]
    fn mixed_two_three_wake_units_preserve_every_sample_across_burst_and_dma_phases() {
        for mask in 0u32..16 {
            let wakes: std::vec::Vec<_> = (0..4).map(|i| 2 + ((mask >> i) & 1) as u8).collect();
            if wakes.iter().map(|x| u32::from(*x)).sum::<u32>() > 10 { continue; }
            for phase in 0..=1 { for offset in 0..8 {
                for jitter in [&[0][..], &[0, 1, -1, 1][..], &[0, 8, -8, 4][..], &[8, -8][..], &[0, 50, 0, 25][..]] {
                    let m = cadence(&wakes, phase, offset, jitter);
                    assert_eq!((m.accepted, m.made, m.overflow), (420, 420, 0), "{wakes:?}/{phase}/{offset}/{jitter:?}");
                    assert_eq!(m.underflow, 1); // finite fixture ends without an RF terminator
                    assert_eq!(m.played.len(), 420 * SAMPLES);
                    for (index, sample) in m.played.iter().enumerate() { assert_eq!(*sample, (index / SAMPLES) as i16); }
                }
            } }
        }
    }

    #[test]
    fn sustained_three_wake_units_exceed_fifty_per_second_and_are_not_hidden() {
        let m = cadence(&[3], 0, 0, &[0]);
        assert!(m.overflow != 0 || m.underflow > 1);
        assert!(m.made < 420);
    }

    #[test]
    fn startup_waits_for_encoded_reserve_and_short_tails_have_a_bounded_escape() {
        let full = cadence(&[2], 0, 0, &[0, 50]);
        assert_eq!(full.first_start, Some(20)); // second burst at152ms, grant at160ms
        for units in [1, 2, 5] { for terminated in [false, true] { for grant in [1, 4] {
            let m = cadence_for(&[2, 3, 1], 0, 0, &[0], units, terminated, grant);
            assert_eq!((m.accepted, m.made, m.overflow), (units, units, 0));
            assert_eq!(m.underflow, usize::from(!terminated));
            let started = m.first_start.unwrap();
            assert!(started * 8 >= if terminated { 100 } else { 160 });
            assert!(started * 8 <= if terminated { 136 } else { 192 });
            assert!(m.last_stop.unwrap() * 8 <= 336);
            assert_eq!(m.played.len(), units * SAMPLES);
            for (index, sample) in m.played.iter().enumerate() { assert_eq!(*sample, (index / SAMPLES) as i16); }
        } } }
    }

    #[test]
    fn reserve_timeout_and_termination_do_not_hide_unfinished_work() {
        let mut v = voice();
        assert!(!v.prefilled()); // neither timeout nor a terminator starts blank DAC
        v.ended = true; v.quiet_samples = START_QUIET;
        assert!(!v.prefilled());
        v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v);
        assert!(v.prefilled());
        v.buffers.pcm_at = 100;
        assert!(!v.prefilled()); // startup requires complete PCM, never an abandoned fragment
        v.reset();
        for _ in 0..3 { v.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut v); }
        assert!(!v.prefilled());
        for _ in 0..START_RESERVE { v.buffers.enqueue_packed(&speech_unit()); }
        assert!(v.prefilled());
        v.reset(); assert!(!v.prefilled() && !v.ready()); // cancellation erases the reserve
        for pending in [false, true] {
            v.reset(); v.ended = true;
            v.buffers.enqueue_packed(&speech_unit());
            if pending { assert!(!v.synthesize_step()); }
            let before = v.stats.underflow;
            v.underflow(); assert_eq!(v.stats.underflow, before + 1);
        }
        v.reset(); v.ended = true;
        let before = v.stats.underflow;
        v.underflow(); assert_eq!(v.stats.underflow, before);
    }

    #[cfg(feature = "rx-audio-probe")]
    #[test]
    fn only_accepted_test_input_refreshes_quiet_timeout_and_overflow_stays_visible() {
        let mut v = voice(); v.test_start();
        for _ in 0..UNITS { assert!(v.test_unit(speech_unit())); }
        v.quiet_samples = 1234;
        assert!(!v.test_unit(speech_unit())); assert_eq!(v.quiet_samples, 1234);
        assert!(!v.test_unit([255; 7])); assert_eq!(v.quiet_samples, 1234);
        assert_eq!(v.stats.overflow, 1); assert_eq!(v.stats.test_units, UNITS as u32);
        v.buffers.consumed(); assert!(v.test_unit(speech_unit())); assert_eq!(v.quiet_samples, 0);
        // Continuous ADC input advances the fallback even while full PCM holds synthesis.
        v.reset(); v.test_start();
        for _ in 0..5 { assert!(v.test_unit(speech_unit())); }
        for _ in 0..3 { finish_unit(&mut v); }
        for _ in 0..19 { v.push(&[0; 192], |_| {}); }
        assert!(!v.prefilled()); v.push(&[0; 192], |_| {}); assert!(v.prefilled());
        v.reset(); assert_eq!(v.quiet_samples, 0); assert!(!v.prefilled());
    }

    #[cfg(feature = "rx-audio-probe")]
    #[test]
    fn test_playback_runs_receiver_without_accepting_rf_output() {
        use receive_fixtures::{frame, shaped};
        let pairs: std::vec::Vec<_> = [[0x60, 0, 2, 0], [0x60, 0, 1, 0], [0xa0, 0, 2, 0]]
            .into_iter().flat_map(|raw| frame(raw, false)).collect();
        let mut pcm = shaped(&pairs, 3500., 1200., false, 0.2, 0., 0.);
        pcm.extend([1200; 160]);
        let mut actual = voice(); let mut control = voice();
        for v in [&mut actual, &mut control] {
            v.test_start();
            for _ in 0..5 { assert!(v.test_unit(speech_unit())); }
        }
        let mut played = [std::vec::Vec::new(), std::vec::Vec::new()];
        for samples in pcm.chunks(192) {
            actual.push(samples, |_| panic!("test source emitted RF header"));
            control.push(&[0; 192][..samples.len()], |_| panic!("zero control emitted header"));
            for (index, v) in [&mut actual, &mut control].into_iter().enumerate() {
                if v.ready() { finish_unit(v); }
                v.publish();
                for _ in 0..64 { if let Some(s) = v.sample() { played[index].push(s); } }
                v.publish();
            }
        }
        assert_eq!(actual.receiver.stats().samples, pcm.len() as u32);
        assert_eq!(actual.receiver.stats().fich_valid, 3);
        assert_eq!(control.receiver.stats().fich_valid, 0);
        assert_eq!(actual.stats(), control.stats());
        assert_eq!((actual.stats.rf_units, actual.stats.test_units, actual.stats.decoded), (0, 5, 5));
        assert_eq!(played[0], played[1]);
        assert_eq!(played[0].len(), 5 * SAMPLES);
        assert!(played[0].iter().any(|&sample| sample != 0));
        assert_eq!(actual.test_left, 240_000 - pcm.len() as u32);
        assert_eq!(actual.quiet_samples, pcm.len() as u32);
        assert!(!actual.ended && actual.test_source());
    }

    #[cfg(feature = "rx-audio-probe")]
    #[test]
    fn test_stop_and_expiry_reset_partial_receive_state() {
        use receive_fixtures::{frame, shaped};
        let mut pcm = shaped(&frame([0x60, 0, 2, 0], false), 3500., 0., false, 0.2, 0., 0.);
        pcm.extend([0; 160]);
        for expire in [false, true] {
            let mut v = voice(); v.test_start();
            v.push(&pcm[..300], |_| panic!("partial test source emitted header"));
            assert_eq!(v.receiver.stats().samples, 300);
            assert!(v.receiver.stats().sync_candidates > 0);
            if expire {
                v.test_left = 49;
                v.push(&pcm[300..348], |_| panic!("test source emitted header"));
                assert_eq!(v.test_left, 1);
                v.push(&pcm[348..349], |_| panic!("expired source emitted header"));
            } else { v.reset(); }
            assert!(!v.test_source());
            assert_eq!(v.receiver.stats().samples, 0);
            assert_eq!(v.receiver.stats().sync_candidates, 0);
            v.push(&pcm[349..], |_| panic!("partial pre-reset frame survived"));
            assert_eq!(v.receiver.stats().fich_valid, 0);
            assert_eq!(v.stats.rf_units, 0);
            assert!(!v.ready());
        }
    }

    #[cfg(feature = "rx-audio-probe")]
    #[test]
    fn test_input_is_distinct_bounded_and_reset_erases_queued_pcm() {
        let mut v = voice(); assert!(!v.test_unit([0; 7])); v.test_start();
        for _ in 0..5 { assert!(v.test_unit(speech_unit())); }
        assert!(!v.test_unit([255; 7]));
        for _ in 0..20 {
            v.push(&[0; 192], |_| panic!("test source emitted RF header"));
            if v.ready() { finish_unit(&mut v); }
            v.publish(); for _ in 0..64 { v.sample(); } v.publish();
        }
        assert_eq!((v.stats.rf_units, v.stats.test_units, v.stats.decoded), (0, 5, 5));
        v.reset(); assert!(!v.test_source()); assert_eq!(v.sample(), None); assert!(!v.ready());
        v.test_start(); for _ in 0..1250 { v.push(&[0; 192], |_| {}); }
        assert!(!v.test_source()); assert!(!v.test_unit(speech_unit()));
    }
}
