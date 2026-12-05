use crate::{
    fec::{Decoder, Failure},
    Header, Stats,
};

// Root raised cosine, alpha .2, five samples/symbol, +/- three symbols.
// Q14, DC gain one. Symmetric tap magnitudes total 24980, so i16 PCM cannot
// overflow the i32 convolution accumulator. Generation formula is in tests.
// Named statics keep these interrupt-path tables eligible for fast flash.
pub(crate) static FILTER: [i16; 31] = [
    -120, 24, 198, 320, 315, 148, -147, -466, -661, -588, -167, 579, 1520, 2442, 3114, 3362, 3114,
    2442, 1520, 579, -167, -588, -661, -466, -147, 148, 315, 320, 198, 24, -120,
];

// D4 71 C9 63 4D, high dibit first; Table 3-1 maps 00,01,10,11 to +1,+3,-1,-3.
pub(crate) static SYNC: [i8; 20] = [
    -3, 3, 3, 1, 3, -3, 1, 3, -3, 1, -1, 3, 3, -1, 1, -3, 3, 1, -3, 3,
];
const SUM: i32 = 12;
const ENERGY: i32 = 124;
const VARIANCE: i64 = (20 * ENERGY - SUM * SUM) as i64;

struct Lane {
    history: [i16; 20],
    at: usize,
    filled: u8,
    sum: i32,
    energy: i64,
    levels: [i8; 100],
    used: u8,
    active: bool,
    ready: bool,
    offset: i32,
    unit: i32,
    errors: u8,
    quality: i32,
    #[cfg(feature = "payload")]
    wire: crate::payload::Wire,
}

impl Lane {
    const fn new() -> Self {
        Self {
            history: [0; 20],
            at: 0,
            filled: 0,
            sum: 0,
            energy: 0,
            levels: [0; 100],
            used: 0,
            active: false,
            ready: false,
            offset: 0,
            unit: 0,
            errors: 0,
            quality: 0,
            #[cfg(feature = "payload")]
            wire: crate::payload::Wire::new(),
        }
    }

    fn reset(&mut self) {
        self.history.fill(0);
        self.at = 0;
        self.filled = 0;
        self.sum = 0;
        self.energy = 0;
        self.active = false;
        self.ready = false;
        #[cfg(feature = "payload")]
        self.wire.reset();
        // Acquisition replaces scale/offset, and all 100 levels must arrive
        // before the candidate is read. No large temporary is needed.
    }

    /// Called at 4800 Hz for each of five possible sample phases.
    fn symbol(&mut self, sample: i16, search: bool) -> bool {
        let x = i32::from(sample);
        let old = i32::from(self.history[self.at]);
        self.sum += x - old;
        self.energy += i64::from(x) * i64::from(x) - i64::from(old) * i64::from(old);
        self.history[self.at] = sample;
        self.at = (self.at + 1) % 20;
        self.filled = self.filled.saturating_add(1).min(20);

        #[cfg(feature = "payload")]
        let was_collecting = self.wire.collecting();
        #[cfg(feature = "payload")]
        if was_collecting {
            self.wire.push(sample, self.offset, self.unit);
        }

        if self.active {
            // Sync regression supplies both DC offset and signed level scale.
            self.levels[usize::from(self.used)] =
                (((x - self.offset) * 32) / self.unit).clamp(-127, 127) as i8;
            self.used += 1;
            if self.used == 100 {
                self.active = false;
                self.ready = true;
            }
            return false;
        }
        if self.ready || !search || self.filled < 20 {
            return false;
        }

        let mut dot = 0i32;
        for (i, &expected) in SYNC.iter().enumerate() {
            dot += i32::from(expected) * i32::from(self.history[(self.at + i) % 20]);
        }
        let correlation = i64::from(20 * dot - SUM * self.sum);
        let variance = 20 * self.energy - i64::from(self.sum) * i64::from(self.sum);
        // Ignore near silence. Correlation gate before division/slicing. All
        // quantities fit i64 because the FIR output was divided by eight.
        if variance < VARIANCE * 16 * 16
            || correlation * correlation < variance * VARIANCE * 85 / 100
        {
            return false;
        }
        let unit = (correlation / VARIANCE) as i32;
        if unit.abs() < 16 {
            return false;
        }
        let offset = (self.sum - unit * SUM) / 20;
        let mut errors = 0u8;
        let mut residual = 0;
        for (i, &expected) in SYNC.iter().enumerate() {
            let expected = i32::from(expected);
            let value = i32::from(self.history[(self.at + i) % 20]) - offset;
            let normal = value * unit.signum();
            let sliced = if normal >= 0 {
                if normal >= 2 * unit.abs() {
                    3
                } else {
                    1
                }
            } else if normal <= -2 * unit.abs() {
                -3
            } else {
                -1
            };
            if sliced != expected {
                errors += 1;
            }
            residual += (value - expected * unit).abs();
        }
        if errors > 2 || residual > 20 * unit.abs() {
            return false;
        }
        self.offset = offset;
        self.unit = unit;
        self.errors = errors;
        self.quality = residual * 32 / unit.abs();
        self.used = 0;
        self.active = true;
        #[cfg(feature = "payload")]
        self.wire.start(&self.history, self.at, offset, unit);
        true
    }
}

/// Streaming receiver for signed 24 kHz FM discriminator samples. Do not feed
/// speaker audio with de-emphasis, voice processing or a closed squelch.
///
/// Five timing phases are searched independently. Timing and signal level are
/// reacquired at each sync; no long-term frame clock lock is claimed. FEC work
/// is spread over subsequent PCM samples, with about 5 ms reporting latency.
pub struct Receiver {
    filter: [i16; 31],
    filter_at: usize,
    phase: usize,
    lanes: [Lane; 5],
    decoder: Decoder,
    holdoff: u8,
    stats: Stats,
    #[cfg(feature = "payload")]
    decoder_lane: usize,
    #[cfg(feature = "payload")]
    pending_frame: Option<(usize, Header)>,
    #[cfg(feature = "payload")]
    candidate_wait: u8,
    #[cfg(feature = "payload")]
    payload_mask: u8,
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl Receiver {
    pub const fn new() -> Self {
        Self {
            filter: [0; 31],
            filter_at: 0,
            phase: 0,
            lanes: [
                Lane::new(),
                Lane::new(),
                Lane::new(),
                Lane::new(),
                Lane::new(),
            ],
            decoder: Decoder::new(),
            holdoff: 0,
            stats: Stats {
                samples: 0,
                sync_candidates: 0,
                fec_attempts: 0,
                fec_failures: 0,
                crc_failures: 0,
                fich_valid: 0,
            },
            #[cfg(feature = "payload")]
            decoder_lane: 0,
            #[cfg(feature = "payload")]
            pending_frame: None,
            #[cfg(feature = "payload")]
            candidate_wait: 0,
            #[cfg(feature = "payload")]
            payload_mask: 0,
        }
    }

    /// Clear acquisition, partial frames and counters, for a retune or gap.
    pub fn reset(&mut self) {
        self.filter.fill(0);
        self.filter_at = 0;
        self.phase = 0;
        for lane in &mut self.lanes {
            lane.reset();
        }
        self.decoder.reset();
        self.holdoff = 0;
        self.stats = Stats::default();
        #[cfg(feature = "payload")]
        {
            self.decoder_lane = 0;
            self.pending_frame = None;
            self.candidate_wait = 0;
            self.payload_mask = 0;
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Chunks may have any length. Continuous samples must retain their order.
    /// Call reset after a discontinuity. A final truncated FICH is not emitted.
    pub fn push(&mut self, pcm: &[i16], emit: impl FnMut(Header)) {
        self.push_inner(
            pcm,
            emit,
            #[cfg(feature = "payload")]
            |_| {},
        );
    }

    /// Emit complete 100 ms frames with a CRC-valid FICH. Payload bits have
    /// no CRC guarantee. A truncated payload emits nothing; reset discards
    /// all partial state. The five V/D2 units are available in time order
    /// through Frame::vd2_voice. FICH counts remain available in stats().
    #[cfg(feature = "payload")]
    pub fn push_frames(&mut self, pcm: &[i16], emit: impl FnMut(crate::Frame)) {
        self.push_inner(pcm, |_| {}, emit);
    }

    fn push_inner(
        &mut self,
        pcm: &[i16],
        mut emit: impl FnMut(Header),
        #[cfg(feature = "payload")] mut emit_frame: impl FnMut(crate::Frame),
    ) {
        for &sample in pcm {
            self.stats.samples = self.stats.samples.saturating_add(1);
            self.filter[self.filter_at] = sample;
            self.filter_at = (self.filter_at + 1) % 31;
            let mut filtered = 0i32;
            for (i, &coefficient) in FILTER.iter().enumerate() {
                filtered +=
                    i32::from(self.filter[(self.filter_at + i) % 31]) * i32::from(coefficient);
            }
            // Scale before sync statistics to leave ample i64 headroom, even
            // with full-scale input, offset and filter overshoot.
            let x = (filtered / (16384 * 8)) as i16;
            let search = self.holdoff == 0;
            self.holdoff = self.holdoff.saturating_sub(1);
            if self.lanes[self.phase].symbol(x, search) {
                self.stats.sync_candidates = self.stats.sync_candidates.saturating_add(1);
                #[cfg(feature = "payload")]
                {
                    // A new qualified sync can arrive before the preceding
                    // frame's payload is complete. Do not hold acquisition
                    // until the nominal 100 ms boundary or emit that partial
                    // payload with bytes from the new frame. New metadata
                    // still needs to pass its own FICH CRC.
                    self.pending_frame = None;
                    self.payload_mask = 0;
                }
            }
            self.phase = (self.phase + 1) % 5;

            if self.decoder.idle() {
                #[cfg(feature = "payload")]
                let settled = {
                    // The earliest ready lane can be off-centre. FICH FEC
                    // tolerates that better than uncoded voice tail bits.
                    // Wait at most four samples so all phases compete on
                    // measured sync quality before choosing a payload clock.
                    if self.candidate_wait == 0 && self.lanes.iter().any(|lane| lane.ready) {
                        self.candidate_wait = 5;
                    }
                    self.candidate_wait = self.candidate_wait.saturating_sub(1);
                    self.candidate_wait == 0
                };
                #[cfg(not(feature = "payload"))]
                let settled = true;
                let best = self
                    .lanes
                    .iter()
                    .enumerate()
                    .filter(|(_, lane)| settled && lane.ready)
                    .min_by_key(|(_, lane)| lane.quality)
                    .map(|(index, _)| index);
                if let Some(index) = best {
                    let lane = &mut self.lanes[index];
                    self.decoder.start(&lane.levels, lane.unit < 0, lane.errors);
                    #[cfg(feature = "payload")]
                    {
                        self.decoder_lane = index;
                    }
                    lane.ready = false;
                    self.stats.fec_attempts = self.stats.fec_attempts.saturating_add(1);
                }
            }
            if let Some(result) = self.decoder.step() {
                match result {
                    Ok(header) => {
                        self.stats.fich_valid = self.stats.fich_valid.saturating_add(1);
                        // Nearby phase candidates describe the same RF frame.
                        for lane in &mut self.lanes {
                            lane.active = false;
                            lane.ready = false;
                        }
                        #[cfg(feature = "payload")]
                        {
                            self.pending_frame = Some((self.decoder_lane, header));
                            let symbols = self.lanes[self.decoder_lane].wire.symbols;
                            let sign = self.lanes[self.decoder_lane].unit.signum();
                            self.payload_mask = 0;
                            for (index, lane) in self.lanes.iter_mut().enumerate() {
                                // Keep the sync-correlated phases of this same
                                // frame. Their full-frame slicing residual
                                // chooses the payload phase, since a small
                                // clock error can move the optimum after FICH.
                                if lane.wire.symbols.abs_diff(symbols) <= 1
                                    && lane.unit.signum() == sign
                                {
                                    self.payload_mask |= 1 << index;
                                } else {
                                    lane.wire.reset();
                                }
                            }
                        }
                        self.holdoff = 100;
                        emit(header);
                    }
                    Err(Failure::Golay) => {
                        self.stats.fec_failures = self.stats.fec_failures.saturating_add(1)
                    }
                    Err(Failure::Crc) => {
                        self.stats.crc_failures = self.stats.crc_failures.saturating_add(1)
                    }
                }
            }
            #[cfg(feature = "payload")]
            if let Some((_, header)) = self.pending_frame {
                let complete =
                    self.lanes.iter().enumerate().all(|(i, lane)| {
                        self.payload_mask & (1 << i) == 0 || lane.wire.symbols == 480
                    });
                if complete {
                    let index = self
                        .lanes
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| self.payload_mask & (1 << i) != 0)
                        .min_by_key(|(_, lane)| {
                            // Same-sync candidates only. With a CRC-valid
                            // V/D2 communication header, prefer fewer voice
                            // repetition/padding inconsistencies. Residual
                            // breaks ties and handles every other frame type.
                            // No additional FICH FEC attempt is performed.
                            (
                                crate::Frame::selection_distance(&header, &lane.wire.bytes),
                                lane.wire.residual,
                            )
                        })
                        .map(|(i, _)| i)
                        .unwrap_or(self.decoder_lane);
                    let frame = crate::Frame {
                        header,
                        raw: self.lanes[index].wire.bytes,
                    };
                    for lane in &mut self.lanes {
                        lane.wire.reset();
                    }
                    self.pending_frame = None;
                    self.payload_mask = 0;
                    emit_frame(frame);
                }
            }
        }
    }
}

#[cfg(not(feature = "payload"))]
const _: () = assert!(core::mem::size_of::<Receiver>() <= 2048);
#[cfg(feature = "payload")]
const _: () = assert!(core::mem::size_of::<Receiver>() <= 2304);
