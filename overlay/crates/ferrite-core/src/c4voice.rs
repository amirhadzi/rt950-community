//! Bounded C4FM DN speech, owned entirely by the DSP task's decoder slot.
//! A FICH CRC does not validate voice bits. Missing/rejected units produce silence.

use core::mem::MaybeUninit;
use umvoice::{DecodeStatus, State};

const UNITS: usize = 6; // five units arrive together; one unit of scheduling margin
const SAMPLES: usize = 160;
const PERIOD: u32 = 480; // 20 ms at the native 24 kHz input rate

// A named modem template stays in fast flash. Codec state and speech queues are
// initialized in their final slot; no whole-Voice template or stack copy exists.
static INITIAL_RECEIVER: uc4fm::Receiver = uc4fm::Receiver::new();

/// A safe, lazily initialized field for the decoder enum. Even a caller-created
/// fresh Slot cannot expose uninitialized Voice state through its public API.
pub struct Slot { value: MaybeUninit<Voice>, initialized: bool }

impl Slot {
    pub const fn new() -> Self { Self { value: MaybeUninit::uninit(), initialized: false } }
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

/// Queues and cadence, separate from the codec so the scheduling contract is host-tested.
struct Buffers {
    units: [[u8; 7]; UNITS],
    pcm: [[i16; SAMPLES]; 2],
    unit_read: u8,
    unit_len: u8,
    pcm_read: u8,
    pcm_len: u8,
    pcm_at: u8,
    clock: u32,
    next: u32,
    scheduled: bool,
}

impl Buffers {
    const fn new() -> Self {
        Self { units: [[0; 7]; UNITS], pcm: [[0; SAMPLES]; 2], unit_read: 0,
            unit_len: 0, pcm_read: 0, pcm_len: 0, pcm_at: 0, clock: 0, next: 0, scheduled: false }
    }

    fn clear(&mut self) {
        self.unit_read = 0;
        self.unit_len = 0;
        self.pcm_read = 0;
        self.pcm_len = 0;
        self.pcm_at = 0;
        self.clock = 0;
        self.next = 0;
        self.scheduled = false;
    }

    fn enqueue(&mut self, bits: &[u8; 49]) -> bool {
        let mut packed = [0; 7];
        if bits.iter().any(|b| *b > 1) { packed.fill(255); }
        else { for (i, bit) in bits.iter().enumerate() { packed[i / 8] |= bit << (i % 8); } }
        self.enqueue_packed(&packed)
    }

    fn enqueue_packed(&mut self, bits: &[u8; 7]) -> bool {
        if usize::from(self.unit_len) == UNITS { return false; }
        let at = (usize::from(self.unit_read) + usize::from(self.unit_len)) % UNITS;
        self.units[at] = *bits;
        self.unit_len += 1;
        if !self.scheduled { self.next = self.clock; self.scheduled = true; }
        true
    }

    fn front(&self) -> [u8; 49] {
        let packed = &self.units[usize::from(self.unit_read)];
        if packed[6] & 0xfe != 0 { return [255; 49]; }
        let mut bits = [0; 49];
        for (i, bit) in bits.iter_mut().enumerate() { *bit = (packed[i / 8] >> (i % 8)) & 1; }
        bits
    }

    fn ready(&self) -> bool {
        self.unit_len != 0 && self.pcm_len < 2 && self.scheduled
            && self.clock.wrapping_sub(self.next) < u32::MAX / 2
    }

    fn filled(&mut self) {
        self.unit_read = ((usize::from(self.unit_read) + 1) % UNITS) as u8;
        self.unit_len -= 1;
        self.pcm_len += 1;
        self.next = self.next.wrapping_add(PERIOD);
        // Do not accumulate unlimited catch-up credit after a missing transmission.
        if self.clock.wrapping_sub(self.next) < u32::MAX / 2
            && self.clock.wrapping_sub(self.next) > PERIOD { self.next = self.clock; }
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
    receiver: uc4fm::Receiver,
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
}

impl Voice {
    /// Must be followed by init/reset in final storage before synthesis.
    pub const fn new() -> Self {
        Self { receiver: uc4fm::Receiver::new(), codec: MaybeUninit::uninit(), buffers: Buffers::new(),
            stats: Stats { rf_units: 0, test_units: 0, decoded: 0, rejected: 0, overflow: 0, underflow: 0 },
            initialized: false, test: false, test_left: 0, quiet_samples: 0, discontinuity: false, ended: false, pending: false }
    }

    pub fn reset(&mut self) {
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
    }

    pub fn stats(&self) -> Stats { self.stats }
    pub fn test_source(&self) -> bool { self.test }
    pub fn prefilled(&self) -> bool { self.buffers.pcm_len == 2 && self.buffers.pcm_at == 0 }
    pub fn ready(&self) -> bool { self.initialized && (self.pending || self.buffers.ready()) }
    /// Parameter preparation has completed; the next stage is harmonic work.
    pub fn in_progress(&self) -> bool { self.pending }
    pub fn take_discontinuity(&mut self) -> bool { core::mem::take(&mut self.discontinuity) }

    pub fn push(&mut self, samples: &[i16], mut header: impl FnMut(uc4fm::Header)) {
        self.buffers.clock = self.buffers.clock.wrapping_add(samples.len() as u32);
        self.quiet_samples = self.quiet_samples.saturating_add(samples.len() as u32);
        if self.test {
            self.test_left = self.test_left.saturating_sub(samples.len() as u32);
            if self.test_left == 0 { self.reset(); }
            return;
        }
        let (buffers, stats, quiet, codec, discontinuity, ended, pending) = (&mut self.buffers, &mut self.stats,
            &mut self.quiet_samples, &mut self.codec, &mut self.discontinuity, &mut self.ended, &mut self.pending);
        self.receiver.push_frames(samples, |frame| {
            header(frame.header);
            // The terminator follows the last complete payload on air, but the
            // speaker has a prefill delay. Let that payload and both DMA halves drain.
            if frame.header.frame_type == 2 { *ended = true; return; }
            let voice = frame.header.frame_type == 1 && frame.header.data_type == 2;
            // A missed 100 ms payload, new header/terminator, or queue congestion
            // ends interpolation history. Preserve the modem's current acquisition.
            if !voice || *quiet > 3_600 || usize::from(buffers.unit_len) + 5 > UNITS {
                if voice && usize::from(buffers.unit_len) + 5 > UNITS {
                    stats.overflow = stats.overflow.saturating_add(1);
                }
                buffers.clear();
                State::init_in_place(codec, 1);
                *pending = false;
                *discontinuity = true;
            }
            if !voice { return; }
            *ended = false;
            *quiet = 0;
            for index in 0..5 {
                let unit = frame.vd2_voice(index).unwrap();
                // Fixed padding detects some corruption; the remaining payload has no CRC.
                // Retain the missing unit's duration. Invalid bits make the codec
                // emit one silent 20 ms frame and clear its parameter history.
                let bits = if unit.pad_ok { unit.bits } else { [255; 49] };
                if buffers.enqueue(&bits) { stats.rf_units = stats.rf_units.saturating_add(1); }
                else { stats.overflow = stats.overflow.saturating_add(1); }
            }
        });
    }

    /// One bounded codec stage, never called from the PCM callback. A unit may
    /// span ADC halves. True publishes one complete 160-sample frame; false
    /// leaves its queue entry and PCM destination unpublished and unchanged.
    #[inline(never)]
    pub fn synthesize_step(&mut self) -> bool {
        if !self.ready() { return false; }
        // Consuming a completed PCM frame changes read and len oppositely, so
        // this reserved destination stays the same while a unit is pending.
        let output = (usize::from(self.buffers.pcm_read) + usize::from(self.buffers.pcm_len)) % 2;
        // SAFETY: initialized only in final storage; reset sets initialized after C returns.
        let codec = unsafe { self.codec.assume_init_mut() };
        let status = if self.pending {
            let Some(status) = codec.step_pcm(&mut self.buffers.pcm[output]) else { return false };
            status
        } else {
            match codec.begin(&self.buffers.front()) {
                Ok(()) => { self.pending = true; return false; }
                Err(status) => { self.buffers.pcm[output].fill(0); status }
            }
        };
        self.pending = false;
        if status == DecodeStatus::Decoded { self.stats.decoded = self.stats.decoded.saturating_add(1); }
        else { self.stats.rejected = self.stats.rejected.saturating_add(1); }
        self.buffers.filled();
        true
    }

    /// The DAC owner copies these into its fixed DMA buffer. None means midscale, never stale speech.
    pub fn sample(&mut self) -> Option<i16> { self.buffers.take() }
    pub fn underflow(&mut self) {
        if !self.ended { self.stats.underflow = self.stats.underflow.saturating_add(1); }
        self.buffers.clear();
        State::init_in_place(&mut self.codec, 1);
        self.pending = false;
        self.initialized = true;
        // The HAL still owns valid samples in the current and just-filled DMA
        // halves. It drains those before stopping; do not cut them on the next tick.
    }
    pub fn idle(&self) -> bool { !self.test && self.quiet_samples >= 24_000 / 2 && self.buffers.unit_len == 0 && self.buffers.pcm_len == 0 }

    /// Only the explicitly gated firmware test command can enter this source.
    #[cfg(feature = "rx-audio-probe")]
    pub fn test_start(&mut self) {
        self.reset();
        self.test = true;
        self.test_left = 24_000 * 10;
    }

    #[cfg(feature = "rx-audio-probe")]
    pub fn test_unit(&mut self, packed: [u8; 7]) -> bool {
        if !self.test || packed[6] & 0xfe != 0 { return false; }
        if self.buffers.enqueue_packed(&packed) { self.stats.test_units = self.stats.test_units.saturating_add(1); true }
        else { self.stats.overflow = self.stats.overflow.saturating_add(1); false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish_unit(voice: &mut Voice) {
        for _ in 0..15 { if voice.synthesize_step() { return; } }
        panic!("one begin and fourteen harmonic steps must finish a ready unit");
    }

    fn speech_unit() -> [u8; 7] {
        let mut unit = [0; 7];
        unit[0] = 0x11; // b0=64, V/UV index 16, remaining parameters zero
        unit
    }

    #[test]
    fn voice_storage_is_bounded() {
        assert!(core::mem::size_of::<Voice>() < 7400);
        assert!(core::mem::size_of::<Slot>() < 7400);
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
        assert!(b.enqueue(&bits));
        assert_eq!(b.units[0], [0x81, 1, 0, 0, 1, 0, 1]);
        assert_eq!(b.front(), bits);
        b.clear();
        assert!(b.enqueue(&[255; 49]));
        assert_eq!(b.front(), [255; 49]);
    }

    #[test]
    fn real_dac_halves_and_delayed_radio_permit_keep_fifty_units_per_second() {
        // RF bursts every 100 ms are observed on alternating 12/13 ADC ticks.
        // DAC service precedes ADC work, consumes 256 on start then 128/16 ms.
        // A request must reach Radio before a subsequent DSP poll gets its grant.
        for delay in 0..=1 { for offset in 0..13 {
            let mut b = Buffers::new();
            let mut made = 0;
            let mut frame = 0;
            let mut request = None;
            let mut started = None;
            let mut pending = false;
            for half in 0..375 + offset {
                if let Some(start) = started {
                    if (half - start) % 2 == 0 {
                        for _ in 0..128 { assert!(b.take().is_some(), "offset {offset}, half {half}"); }
                    }
                } else if request.is_some_and(|at| half > at) {
                    for _ in 0..256 { assert!(b.take().is_some()); }
                    started = Some(half);
                } else if b.pcm_len == 2 { request = Some(half); }
                b.clock += 192;
                if half >= offset && (half - offset) * 192 >= frame * 2_400 {
                    for _ in 0..5 { assert!(b.enqueue(&[0; 49])); }
                    frame += 1;
                }
                if pending || (delay == 0 && b.ready()) {
                    b.filled(); made += 1; pending = false;
                } else if b.ready() {
                    // A first bounded slice started the unit; the next ADC
                    // wake completes it without advancing cadence twice.
                    pending = true;
                }
            }
            assert_eq!(made, 150);
        } }
    }

    #[test]
    fn partial_stages_publish_once_and_leave_input_and_output_private() {
        let mut voice = std::boxed::Box::new(Voice::new());
        voice.reset();
        assert!(voice.buffers.enqueue_packed(&speech_unit()));
        assert!(!voice.synthesize_step()); // parameter preparation only
        assert!(voice.pending);
        let next = voice.buffers.next;
        let mut steps = 0;
        loop {
            assert_eq!(voice.sample(), None);
            assert_eq!(voice.buffers.unit_len, 1);
            assert_eq!(voice.buffers.next, next);
            assert_eq!(voice.stats.decoded, 0);
            steps += 1;
            if voice.synthesize_step() { break; }
            assert!(steps < 14);
        }
        assert!(steps > 1);
        assert!(!voice.pending);
        assert_eq!(voice.stats.decoded, 1);
        assert_eq!(voice.buffers.unit_len, 0);
        assert_eq!(voice.buffers.next, next.wrapping_add(PERIOD));
        for _ in 0..SAMPLES { assert!(voice.sample().is_some()); }
        assert_eq!(voice.sample(), None);
        assert!(!voice.synthesize_step());
    }

    #[test]
    fn cancellation_discards_partial_work_and_restarts_like_fresh_state() {
        let mut fresh = std::boxed::Box::new(Voice::new());
        fresh.reset(); fresh.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut fresh);
        let mut expected = [0; SAMPLES];
        for sample in &mut expected { *sample = fresh.sample().unwrap(); }
        for partial_steps in 1..=4 {
            for underrun in [false, true] {
                let mut voice = std::boxed::Box::new(Voice::new());
                voice.reset(); voice.buffers.enqueue_packed(&speech_unit());
                for _ in 0..partial_steps { assert!(!voice.synthesize_step()); }
                if underrun { voice.underflow(); } else { voice.reset(); }
                assert!(!voice.pending && !voice.ready());
                assert_eq!(voice.sample(), None);
                assert_eq!(voice.stats.decoded, 0);
                assert_eq!(voice.stats.underflow, u32::from(underrun));
                voice.buffers.enqueue_packed(&speech_unit()); finish_unit(&mut voice);
                assert_eq!(voice.stats.decoded, 1);
                for sample in expected { assert_eq!(voice.sample(), Some(sample)); }
            }
        }
    }

    #[test]
    fn starved_partial_unit_keeps_cadence_and_bad_bits_publish_one_silent_frame() {
        let mut voice = std::boxed::Box::new(Voice::new());
        voice.reset(); voice.buffers.enqueue_packed(&speech_unit());
        assert!(!voice.synthesize_step());
        for _ in 0..4 { voice.push(&[0; 192], |_| panic!("silence produced an RF header")); }
        assert!(voice.pending && voice.ready());
        assert_eq!(voice.buffers.unit_len, 1);
        assert_eq!(voice.stats.decoded, 0);
        assert_eq!(voice.sample(), None);
        finish_unit(&mut voice);
        assert_eq!(voice.stats.decoded, 1);
        voice.reset(); voice.buffers.enqueue(&[255; 49]);
        assert!(voice.synthesize_step());
        assert!(!voice.pending);
        assert_eq!(voice.stats.rejected, 1);
        assert_eq!(voice.buffers.next, PERIOD);
        for _ in 0..SAMPLES { assert_eq!(voice.sample(), Some(0)); }
    }

    #[test]
    fn queues_preserve_order_and_never_overwrite_unplayed_pcm() {
        let mut b = Buffers::new();
        for n in 0..UNITS { assert!(b.enqueue(&[n as u8; 49])); }
        assert!(!b.enqueue(&[99; 49]));
        b.pcm[0].fill(11); b.pcm[1].fill(22); b.pcm_len = 2;
        assert!(!b.ready());
        for _ in 0..159 { assert_eq!(b.take(), Some(11)); }
        assert!(!b.ready());
        assert_eq!(b.take(), Some(11));
        assert!(b.ready());
        for _ in 0..160 { assert_eq!(b.take(), Some(22)); }
        assert_eq!(b.take(), None);
    }

    #[test]
    fn reset_discards_old_speech_and_cadence_wrap_is_safe() {
        let mut b = Buffers::new();
        b.clock = u32::MAX - 100;
        b.enqueue(&[0; 49]);
        assert!(b.ready());
        b.filled();
        b.clock = 400;
        b.enqueue(&[1; 49]);
        assert!(b.ready());
        b.clear();
        assert!(!b.ready());
        assert_eq!(b.take(), None);
    }

    #[cfg(feature = "rx-audio-probe")]
    #[test]
    fn test_input_is_distinct_bounded_and_reset_erases_queued_pcm() {
        let mut voice = std::boxed::Box::new(Voice::new());
        voice.reset();
        assert!(!voice.test_unit([0; 7]));
        voice.test_start();
        let unit = speech_unit();
        for _ in 0..5 { assert!(voice.test_unit(unit)); }
        assert!(!voice.test_unit([255; 7]));
        for _ in 0..20 {
            voice.push(&[0; 192], |_| panic!("test source emitted an RF header"));
            if voice.ready() { finish_unit(&mut voice); }
            for _ in 0..64 { voice.sample(); }
        }
        assert_eq!(voice.stats().rf_units, 0);
        assert_eq!(voice.stats().test_units, 5);
        assert_eq!(voice.stats().decoded, 5);
        voice.reset();
        assert!(!voice.test_source());
        assert_eq!(voice.sample(), None);
        assert!(!voice.ready());
        voice.test_start();
        assert!(voice.test_unit(unit));
        finish_unit(&mut voice);
        voice.underflow();
        assert!(voice.test_source()); // queue loss does not change the input source
        assert_eq!(voice.sample(), None);
        assert_eq!(voice.stats().underflow, 1);
        voice.take_discontinuity();
        assert!(!voice.take_discontinuity());
        voice.test_start();
        for _ in 0..1250 { voice.push(&[0; 192], |_| {}); }
        assert!(!voice.test_source());
        assert!(!voice.test_unit(unit));
    }
}
