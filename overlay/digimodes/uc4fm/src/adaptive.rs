//! Experimental shared-storage receiver. Not selected by firmware by default.
use crate::{
    adaptive_fit::{self, Fit},
    fec::{Decoder as Fec, Failure},
    mlse::OwnedDecoder,
    payload::Wire,
    receive::{FILTER, SYNC},
    Frame, Header, Stats,
};

const SCALAR_VARIANCE: i64 = 2336;
const ACTIVE: u8 = 1;
const READY: u8 = 2;
const HALF_CLOCK: u32 = 1 << 31;
const COMMIT_DELAY: u32 = 99;
// The first distinct exact sync may overlap by two symbols (90 samples).
// Coalesce the broad correlation peak for 80 samples, leaving room for the
// relative displacement of two five-phase cohorts (at most eight samples).
const SYNC_COALESCE: u8 = 80;
static SYNC_BYTES: [u8; 5] = [0xd4, 0x71, 0xc9, 0x63, 0x4d];
const EMPTY_HEADER: Header = Header {
    raw: [0; 4],
    frame_type: 0,
    data_type: 0,
    frame_number: 0,
    frame_total: 0,
    block_number: 0,
    block_total: 0,
    callsign_type: 0,
    call_mode: 0,
    narrow: false,
    routing: 0,
    internet: false,
    squelch_enabled: false,
    squelch_code: 0,
    inverted: false,
    sync_errors: 0,
    convolution_cost: 0,
    golay_corrected: 0,
};

fn scalar_candidate(correlation: i64, variance: i64) -> bool {
    // Preserve the original integer floor exactly:
    // c² < floor(v * 2336 * 85 / 100) iff 5 * (c² + 1) <= v * 9928.
    // This avoids a software wide division in every high-variance window.
    variance >= SCALAR_VARIANCE * 16 * 16 && 5 * (correlation * correlation + 1) > variance * 9928
}

fn due(now: u32, then: u32) -> bool {
    now.wrapping_sub(then) < HALF_CLOCK
}

/// Additional saturating counters for the experimental path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdaptiveStats {
    pub admitted: u16,
    pub range_rejected: u16,
    pub interrupted: u16,
    pub overlap_withheld: u16,
}

/// Complete frame with the receiver's separate wrapping sample timestamp.
/// The timestamp is a one-based filtered-input sample count, not UTC: the
/// first observed sample is 1. It wraps at u32::MAX and resets to 0 on reset.
/// Phase is maintained separately and does not change at timestamp wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedFrame {
    pub frame: Frame,
    pub sync_sample: u32,
    pub adaptive: bool,
}

struct Search {
    samples: [i16; 100],
    sums: [i32; 5],
    energies: [i64; 5],
    filled: [u8; 5],
    next: u8,
    time: u32,
}

impl Search {
    const fn new() -> Self {
        Self {
            samples: [0; 100],
            sums: [0; 5],
            energies: [0; 5],
            filled: [0; 5],
            next: 0,
            time: 0,
        }
    }
    fn reset(&mut self) {
        self.samples.fill(0);
        self.sums.fill(0);
        self.energies.fill(0);
        self.filled.fill(0);
        self.next = 0;
        self.time = 0;
    }
    #[optimize(speed)]
    fn push(&mut self, sample: i16) -> usize {
        let at = usize::from(self.next);
        // Phase belongs to the ring, not time % 5: u32 wrap is not a multiple
        // of five samples. The 100-entry ring preserves this independent phase.
        let phase = at % 5;
        let old = i32::from(self.samples[at]);
        let value = i32::from(sample);
        self.samples[at] = sample;
        self.sums[phase] += value - old;
        self.energies[phase] +=
            i64::from(value) * i64::from(value) - i64::from(old) * i64::from(old);
        self.filled[phase] = self.filled[phase].saturating_add(1).min(20);
        self.next = ((at + 1) % 100) as u8;
        self.time = self.time.wrapping_add(1);
        phase
    }
    #[optimize(speed)]
    fn history(&self, phase: usize) -> [i16; 20] {
        let at = usize::from(self.next);
        let first = (at + (phase + 5 - at % 5) % 5) % 100;
        let mut index = first;
        core::array::from_fn(|_| {
            let sample = self.samples[index];
            index += 5;
            if index >= 100 {
                index -= 100;
            }
            sample
        })
    }
    fn current_pair(&self) -> [i16; 2] {
        // Called after push: the oldest sample of the just-updated phase is
        // four positions after next, regardless of the wrapping clock.
        let mut first = usize::from(self.next) + 4;
        if first >= 100 {
            first -= 100;
        }
        let mut second = first + 5;
        if second >= 100 {
            second -= 100;
        }
        [self.samples[first], self.samples[second]]
    }
    #[optimize(speed)]
    fn current_dot(&self) -> i32 {
        let mut index = usize::from(self.next) + 4;
        if index >= 100 {
            index -= 100;
        }
        let mut dot = 0;
        for &expected in &SYNC {
            dot += i32::from(expected) * i32::from(self.samples[index]);
            index += 5;
            if index >= 100 {
                index -= 100;
            }
        }
        dot
    }
    fn scalar_possible(&self, phase: usize, dot: i32) -> bool {
        let sum = self.sums[phase];
        scalar_candidate(
            i64::from(20 * dot - 12 * sum),
            20 * self.energies[phase] - i64::from(sum) * i64::from(sum),
        )
    }
    fn end_time(&self, phase: usize) -> u32 {
        let current = (usize::from(self.next) + 99) % 100 % 5;
        self.time.wrapping_sub(((current + 5 - phase) % 5) as u32)
    }
    fn scalar(&self, phase: usize, history: &[i16; 20]) -> Option<Scalar> {
        self.scalar_with_dot(phase, history, Self::dot(history))
    }
    #[optimize(speed)]
    fn dot(history: &[i16; 20]) -> i32 {
        SYNC.iter()
            .zip(history)
            .map(|(&s, &y)| i32::from(s) * i32::from(y))
            .sum()
    }
    fn coarse_statistics(&self, phase: usize, history: &[i16; 2], dot: i32) -> (i64, i64) {
        // Both gates use the same observed window. Remove its first two
        // samples to obtain the fit's 18-symbol statistics without rescanning.
        let first = i32::from(history[0]);
        let second = i32::from(history[1]);
        let sum = self.sums[phase] - first - second;
        let energy = self.energies[phase]
            - i64::from(first) * i64::from(first)
            - i64::from(second) * i64::from(second);
        let dot = dot - i32::from(SYNC[0]) * first - i32::from(SYNC[1]) * second;
        (
            18 * energy - i64::from(sum) * i64::from(sum),
            i64::from(18 * dot - 12 * sum),
        )
    }
    fn scalar_with_dot(&self, phase: usize, history: &[i16; 20], dot: i32) -> Option<Scalar> {
        if self.filled[phase] < 20 {
            return None;
        }
        let sum = self.sums[phase];
        let correlation = i64::from(20 * dot - 12 * sum);
        let variance = 20 * self.energies[phase] - i64::from(sum) * i64::from(sum);
        if !scalar_candidate(correlation, variance) {
            return None;
        }
        let unit = (correlation / SCALAR_VARIANCE) as i32;
        if unit.abs() < 16 {
            return None;
        }
        let offset = (sum - unit * 12) / 20;
        let mut errors = 0u8;
        let mut residual = 0;
        for (&expected, &sample) in SYNC.iter().zip(history) {
            let value = i32::from(sample) - offset;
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
            errors += u8::from(sliced != i32::from(expected));
            residual += (value - i32::from(expected) * unit).abs();
        }
        if errors > 2 || residual > 20 * unit.abs() {
            return None;
        }
        Some(Scalar {
            offset,
            unit,
            errors,
            quality: residual * 32 / unit.abs(),
        })
    }
}

struct Scalar {
    offset: i32,
    unit: i32,
    errors: u8,
    quality: i32,
}

struct LegacyLane {
    levels: [i8; 100],
    wire: Wire,
    offset: i32,
    unit: i32,
    quality: i32,
    used: u8,
    flags: u8,
    errors: u8,
    finished_at: u8,
}
impl LegacyLane {
    const fn new() -> Self {
        Self {
            levels: [0; 100],
            wire: Wire::new(),
            offset: 0,
            unit: 0,
            quality: 0,
            used: 0,
            flags: 0,
            errors: 0,
            finished_at: 0,
        }
    }
    fn active(&self) -> bool {
        self.flags & ACTIVE != 0
    }
    fn ready(&self) -> bool {
        self.flags & READY != 0
    }
    fn consume(&mut self, sample: i16, time: u32) {
        if self.wire.collecting() {
            self.wire.push(sample, self.offset, self.unit);
            if self.wire.symbols == 480 {
                self.finished_at = time as u8;
            }
        }
        if self.active() {
            self.levels[usize::from(self.used)] =
                (((i32::from(sample) - self.offset) * 32) / self.unit).clamp(-127, 127) as i8;
            self.used += 1;
            if self.used == 100 {
                self.flags = (self.flags & !ACTIVE) | READY;
            }
        }
    }
    fn start(&mut self, setup: Scalar, history: &[i16; 20]) {
        self.offset = setup.offset;
        self.unit = setup.unit;
        self.errors = setup.errors;
        self.quality = setup.quality;
        self.used = 0;
        self.flags = ACTIVE;
        self.wire.start(history, 0, self.offset, self.unit);
    }
}

struct Legacy {
    lanes: [LegacyLane; 5],
    header: Header,
    header_valid: bool,
    decoder_lane: u8,
    candidate_wait: u8,
    payload_mask: u8,
}
impl Legacy {
    const fn new() -> Self {
        Self {
            lanes: [
                LegacyLane::new(),
                LegacyLane::new(),
                LegacyLane::new(),
                LegacyLane::new(),
                LegacyLane::new(),
            ],
            header: EMPTY_HEADER,
            header_valid: false,
            decoder_lane: 0,
            candidate_wait: 0,
            payload_mask: 0,
        }
    }
    fn complete_lane(&mut self) -> Option<usize> {
        if !self.header_valid || self.payload_mask == 0 {
            return None;
        }
        // Once complete, the high bit marks a frozen selected lane. This
        // reuses the phase mask byte and avoids rescoring held payloads.
        if self.payload_mask & 0x80 != 0 {
            return Some(usize::from(self.payload_mask & 7));
        }
        if !self
            .lanes
            .iter()
            .enumerate()
            .all(|(i, lane)| self.payload_mask & (1 << i) == 0 || lane.wire.symbols == 480)
        {
            return None;
        }
        let index = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(i, _)| self.payload_mask & (1 << i) != 0)
            .min_by_key(|(_, lane)| {
                (
                    Frame::selection_distance(&self.header, &lane.wire.bytes),
                    lane.wire.residual,
                )
            })
            .map(|(i, _)| i)?;
        self.payload_mask = 0x80 | index as u8;
        Some(index)
    }
}

struct Mlse {
    decoder: OwnedDecoder,
    fit: Fit,
    raw: [u8; 120],
    levels: [i8; 100],
    header: Header,
    start: u32,
    received: u16,
    produced: u16,
    phase: u8,
    fec_started: bool,
    header_valid: bool,
    complete: bool,
}
impl Mlse {
    const fn new() -> Self {
        Self {
            decoder: OwnedDecoder::new(),
            fit: Fit::empty(),
            raw: [0; 120],
            levels: [0; 100],
            header: EMPTY_HEADER,
            start: 0,
            received: 0,
            produced: 0,
            phase: 0,
            fec_started: false,
            header_valid: false,
            complete: false,
        }
    }
    fn append(raw: &mut [u8; 120], levels: &mut [i8; 100], produced: &mut u16, symbol: u8) {
        let at = 20 + usize::from(*produced);
        if at % 4 == 0 {
            raw[at / 4] = 0;
        }
        raw[at / 4] |= symbol << (6 - 2 * (at % 4));
        if *produced < 100 {
            levels[usize::from(*produced)] = match symbol {
                0 => 32,
                1 => 96,
                2 => -32,
                _ => -96,
            };
        }
        *produced += 1;
    }
    fn consume(&mut self, sample: i16) -> bool {
        let Ok(observation) = self.fit.normalize(sample) else {
            return false;
        };
        let Ok(symbol) = self.decoder.push(observation) else {
            return false;
        };
        self.received += 1;
        if let Some(symbol) = symbol {
            Self::append(&mut self.raw, &mut self.levels, &mut self.produced, symbol);
        }
        if self.received == 460 {
            let Self {
                decoder,
                raw,
                levels,
                produced,
                ..
            } = self;
            if decoder
                .finish(|symbol| Self::append(raw, levels, produced, symbol))
                .is_err()
            {
                return false;
            }
            self.complete = self.produced == 460;
        }
        true
    }
}

// Fixed, mutually exclusive inline storage is intentional: this no-heap
// receiver reuses the larger scalar workspace for the adaptive path.
#[allow(clippy::large_enum_variant)]
enum Capture {
    Legacy(Legacy),
    Mlse(Mlse),
}

struct Cohort {
    seed: u32,
    deadline: u32,
    last_scalar: u32,
    active: bool,
    legacy: bool,
    scalar_valid: bool,
}
impl Cohort {
    const fn new() -> Self {
        Self {
            seed: 0,
            deadline: 0,
            last_scalar: 0,
            active: false,
            legacy: false,
            scalar_valid: false,
        }
    }
    fn scalar(&mut self, now: u32) {
        self.last_scalar = now;
        self.scalar_valid = true;
        if self.active {
            self.legacy = true;
        }
    }
    fn expire_scalar(&mut self, now: u32) {
        if self.scalar_valid && now.wrapping_sub(self.last_scalar) > 4 {
            self.scalar_valid = false;
        }
    }
    fn seed(&mut self, now: u32) {
        if !self.active {
            self.seed = now;
            self.deadline = now.wrapping_add(4);
            self.legacy = self.scalar_valid && now.wrapping_sub(self.last_scalar) <= 4;
            self.active = true;
        }
    }
}

/// Experimental integer adaptive receiver with the original scalar path first.
///
/// This is opt-in and is not selected by the firmware. Reset after every sample
/// discontinuity or retune. Payloads normally wait for 99 additional observed
/// samples, allowing a successor sync to invalidate an overlapping predecessor.
/// A recognized nonoverlapping successor can release a held frame earlier.
/// End-of-input does not generate these samples or flush a held payload.
pub struct AdaptiveReceiver {
    filter: [i16; 31],
    filter_at: u8,
    search: Search,
    fec: Fec,
    stats: Stats,
    diagnostics: AdaptiveStats,
    cohort: Cohort,
    capture: Capture,
    holdoff: u8,
}

impl Default for AdaptiveReceiver {
    fn default() -> Self {
        Self::new()
    }
}
impl AdaptiveReceiver {
    pub const fn new() -> Self {
        Self {
            filter: [0; 31],
            filter_at: 0,
            search: Search::new(),
            fec: Fec::new(),
            stats: Stats {
                samples: 0,
                sync_candidates: 0,
                fec_attempts: 0,
                fec_failures: 0,
                crc_failures: 0,
                fich_valid: 0,
            },
            diagnostics: AdaptiveStats {
                admitted: 0,
                range_rejected: 0,
                interrupted: 0,
                overlap_withheld: 0,
            },
            cohort: Cohort::new(),
            capture: Capture::Legacy(Legacy::new()),
            holdoff: 0,
        }
    }
    pub fn reset(&mut self) {
        self.filter.fill(0);
        self.filter_at = 0;
        self.search.reset();
        self.fec.reset();
        self.stats = Stats::default();
        self.diagnostics = AdaptiveStats::default();
        self.cohort = Cohort::new();
        self.capture = Capture::Legacy(const { Legacy::new() });
        self.holdoff = 0;
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn adaptive_stats(&self) -> AdaptiveStats {
        self.diagnostics
    }
    pub fn push(&mut self, pcm: &[i16], emit: impl FnMut(Header)) {
        self.push_inner(pcm, emit, |_| {});
    }
    pub fn push_frames(&mut self, pcm: &[i16], mut emit: impl FnMut(Frame)) {
        self.push_inner(pcm, |_| {}, |received| emit(received.frame));
    }
    pub fn push_timed_frames(&mut self, pcm: &[i16], emit: impl FnMut(TimedFrame)) {
        self.push_inner(pcm, |_| {}, emit);
    }

    #[optimize(speed)]
    fn filter_sample(&mut self, sample: i16) -> i16 {
        let at = usize::from(self.filter_at);
        self.filter[at] = sample;
        let mut left = if at == 30 { 0 } else { at + 1 };
        self.filter_at = left as u8;
        let mut right = at;
        let mut filtered = 0i32;
        // The taps are symmetric. Pair samples before multiplying, with i32
        // widening before addition. Sum of absolute products is bounded by
        // 24980 * 32768, so regrouping is exact without intermediate overflow.
        for &coefficient in &FILTER[..15] {
            filtered += (i32::from(self.filter[left]) + i32::from(self.filter[right]))
                * i32::from(coefficient);
            left = if left == 30 { 0 } else { left + 1 };
            right = if right == 0 { 30 } else { right - 1 };
        }
        filtered += i32::from(self.filter[left]) * i32::from(FILTER[15]);
        (filtered / (16384 * 8)) as i16
    }

    fn release_for_sync(&mut self, start: u32, emit: &mut impl FnMut(TimedFrame)) {
        if let Capture::Legacy(legacy) = &mut self.capture {
            if let Some(index) = legacy.complete_lane() {
                let lane = &legacy.lanes[index];
                let age = (self.search.time as u8).wrapping_sub(lane.finished_at);
                let last = self.search.time.wrapping_sub(u32::from(age));
                if start != last && due(start, last) {
                    emit(TimedFrame {
                        frame: Frame {
                            header: legacy.header,
                            raw: lane.wire.bytes,
                        },
                        sync_sample: last.wrapping_sub(2395),
                        adaptive: false,
                    });
                } else {
                    self.diagnostics.overlap_withheld =
                        self.diagnostics.overlap_withheld.saturating_add(1);
                }
            }
        }
        if let Capture::Mlse(frame) = &self.capture {
            if frame.complete && frame.header_valid {
                let last = frame.start.wrapping_add(2395);
                if start != last && due(start, last) {
                    emit(TimedFrame {
                        frame: Frame {
                            header: frame.header,
                            raw: frame.raw,
                        },
                        sync_sample: frame.start,
                        adaptive: true,
                    });
                } else {
                    self.diagnostics.overlap_withheld =
                        self.diagnostics.overlap_withheld.saturating_add(1);
                }
            } else {
                self.diagnostics.interrupted = self.diagnostics.interrupted.saturating_add(1);
            }
        }
        self.fec.reset();
    }

    fn scalar_start(
        &mut self,
        phase: usize,
        setup: Scalar,
        history: &[i16; 20],
        emit: &mut impl FnMut(TimedFrame),
    ) {
        let new_cohort = !self.cohort.scalar_valid;
        if matches!(self.capture, Capture::Mlse(_)) {
            let start = self.search.end_time(phase).wrapping_sub(95);
            self.release_for_sync(start, emit);
            self.capture = Capture::Legacy(const { Legacy::new() });
        } else if !self.cohort.scalar_valid {
            // A later sync is a new physical frame, even if its predecessor
            // stopped inside FICH. Never attach an in-flight old FEC result
            // to newly collected payload. Other phases in the same cohort
            // retain their original independent scalar candidates.
            self.release_for_sync(self.search.end_time(phase).wrapping_sub(95), emit);
            self.capture = Capture::Legacy(const { Legacy::new() });
        }
        let Capture::Legacy(legacy) = &mut self.capture else {
            return;
        };
        legacy.lanes[phase].start(setup, history);
        legacy.header_valid = false;
        legacy.payload_mask = 0;
        self.stats.sync_candidates = self.stats.sync_candidates.saturating_add(1);
        self.cohort.scalar(self.search.time);
        if new_cohort {
            self.holdoff = SYNC_COALESCE;
        }
    }

    fn select_adaptive(&mut self, emit: &mut impl FnMut(TimedFrame)) {
        let seed = self.cohort.seed;
        let mut best: Option<(usize, u32, Fit)> = None;
        for phase in 0..5 {
            let end = self.search.end_time(phase);
            if self.search.filled[phase] < 20 || end.wrapping_sub(seed) > 4 {
                continue;
            }
            let history = self.search.history(phase);
            if self.search.scalar(phase, &history).is_some() {
                return;
            }
            if let Some(fit) = Fit::from_sync(&history) {
                if best.as_ref().is_none_or(|(_, _, old)| fit.better_than(old)) {
                    best = Some((phase, end, fit));
                }
            }
        }
        let Some((phase, end, fit)) = best else {
            return;
        };
        if self.search.time.wrapping_sub(end) >= 5 {
            return;
        }
        let Some(model) = fit.model() else {
            return;
        };
        let start = end.wrapping_sub(95);
        self.release_for_sync(start, emit);
        self.capture = Capture::Mlse(const { Mlse::new() });
        let Capture::Mlse(frame) = &mut self.capture else {
            return;
        };
        if frame.decoder.begin(&model, 7).is_err() {
            self.capture = Capture::Legacy(const { Legacy::new() });
            return;
        }
        frame.fit = fit;
        frame.start = start;
        frame.phase = phase as u8;
        // The known sync is canonical; FICH/payload bits remain detector output.
        frame.raw[..5].copy_from_slice(&SYNC_BYTES);
        self.stats.sync_candidates = self.stats.sync_candidates.saturating_add(1);
        self.diagnostics.admitted = self.diagnostics.admitted.saturating_add(1);
        self.holdoff = SYNC_COALESCE;
    }

    fn service_fec(&mut self, emit_header: &mut impl FnMut(Header)) {
        if self.fec.idle() {
            match &mut self.capture {
                Capture::Legacy(legacy) => {
                    if legacy.candidate_wait == 0 {
                        if !legacy.lanes.iter().any(LegacyLane::ready) {
                            return;
                        }
                        legacy.candidate_wait = 5;
                    }
                    legacy.candidate_wait = legacy.candidate_wait.saturating_sub(1);
                    if legacy.candidate_wait == 0 {
                        if let Some(index) = legacy
                            .lanes
                            .iter()
                            .enumerate()
                            .filter(|(_, lane)| lane.ready())
                            .min_by_key(|(_, lane)| lane.quality)
                            .map(|(index, _)| index)
                        {
                            let lane = &mut legacy.lanes[index];
                            self.fec.start(&lane.levels, lane.unit < 0, lane.errors);
                            legacy.decoder_lane = index as u8;
                            lane.flags &= !READY;
                            self.stats.fec_attempts = self.stats.fec_attempts.saturating_add(1);
                        }
                    }
                }
                Capture::Mlse(frame) if frame.produced >= 100 && !frame.fec_started => {
                    self.fec.start(
                        &frame.levels,
                        frame.fit.inverted(),
                        frame.fit.residual_errors(),
                    );
                    frame.fec_started = true;
                    self.stats.fec_attempts = self.stats.fec_attempts.saturating_add(1);
                }
                _ => {}
            }
        }
        if let Some(result) = self.fec.step() {
            match result {
                Ok(header) => {
                    self.stats.fich_valid = self.stats.fich_valid.saturating_add(1);
                    match &mut self.capture {
                        Capture::Legacy(legacy) => {
                            for lane in &mut legacy.lanes {
                                lane.flags = 0;
                            }
                            legacy.header = header;
                            legacy.header_valid = true;
                            let selected = &legacy.lanes[usize::from(legacy.decoder_lane)];
                            let (symbols, sign) = (selected.wire.symbols, selected.unit.signum());
                            legacy.payload_mask = 0;
                            for (index, lane) in legacy.lanes.iter_mut().enumerate() {
                                if lane.wire.symbols.abs_diff(symbols) <= 1
                                    && lane.unit.signum() == sign
                                {
                                    legacy.payload_mask |= 1 << index;
                                } else {
                                    lane.wire.reset();
                                }
                            }
                        }
                        Capture::Mlse(frame) => {
                            frame.header = header;
                            frame.header_valid = true;
                        }
                    }
                    emit_header(header);
                }
                Err(failure) => {
                    match failure {
                        Failure::Golay => {
                            self.stats.fec_failures = self.stats.fec_failures.saturating_add(1)
                        }
                        Failure::Crc => {
                            self.stats.crc_failures = self.stats.crc_failures.saturating_add(1)
                        }
                    }
                    if matches!(self.capture, Capture::Mlse(_)) {
                        self.capture = Capture::Legacy(const { Legacy::new() });
                    }
                }
            }
        }
    }

    fn publish_complete(&mut self, emit: &mut impl FnMut(TimedFrame)) {
        match &mut self.capture {
            Capture::Legacy(legacy) if legacy.header_valid => {
                if let Some(index) = legacy.complete_lane() {
                    let lane = &legacy.lanes[index];
                    let age = (self.search.time as u8).wrapping_sub(lane.finished_at);
                    if u32::from(age) < COMMIT_DELAY {
                        return;
                    }
                    emit(TimedFrame {
                        frame: Frame {
                            header: legacy.header,
                            raw: lane.wire.bytes,
                        },
                        sync_sample: self
                            .search
                            .time
                            .wrapping_sub(u32::from(age))
                            .wrapping_sub(2395),
                        adaptive: false,
                    });
                    for lane in &mut legacy.lanes {
                        lane.wire.reset();
                    }
                    legacy.header_valid = false;
                    legacy.payload_mask = 0;
                }
            }
            Capture::Mlse(frame)
                if frame.complete
                    && frame.header_valid
                    && due(
                        self.search.time,
                        frame.start.wrapping_add(2395 + COMMIT_DELAY),
                    ) =>
            {
                emit(TimedFrame {
                    frame: Frame {
                        header: frame.header,
                        raw: frame.raw,
                    },
                    sync_sample: frame.start,
                    adaptive: true,
                });
                self.capture = Capture::Legacy(const { Legacy::new() });
            }
            _ => {}
        }
    }

    fn push_inner(
        &mut self,
        pcm: &[i16],
        mut emit_header: impl FnMut(Header),
        mut emit: impl FnMut(TimedFrame),
    ) {
        for &sample in pcm {
            self.stats.samples = self.stats.samples.saturating_add(1);
            let value = self.filter_sample(sample);
            let phase = self.search.push(value);
            self.cohort.expire_scalar(self.search.time);
            let search = self.holdoff == 0;
            self.holdoff = self.holdoff.saturating_sub(1);
            let mut invalid = false;
            let scalar_allowed = match &mut self.capture {
                Capture::Legacy(legacy) => {
                    let lane = &mut legacy.lanes[phase];
                    let was_active = lane.active();
                    lane.consume(value, self.search.time);
                    !was_active && !lane.ready()
                }
                Capture::Mlse(frame) => {
                    if !frame.complete && usize::from(frame.phase) == phase {
                        invalid = !frame.consume(value);
                    }
                    true
                }
            };
            if invalid {
                self.diagnostics.range_rejected = self.diagnostics.range_rejected.saturating_add(1);
                self.capture = Capture::Legacy(const { Legacy::new() });
                self.fec.reset();
            }
            if self.search.filled[phase] == 20 && (search || self.cohort.scalar_valid) {
                let dot = self.search.current_dot();
                let mut qualified = false;
                if self.search.scalar_possible(phase, dot) {
                    let history = self.search.history(phase);
                    if let Some(setup) = self.search.scalar_with_dot(phase, &history, dot) {
                        qualified = true;
                        // Preserve scalar residual failure followed by coarse
                        // evaluation and the original admission ordering.
                        if (self.cohort.scalar_valid && scalar_allowed)
                            || (!self.cohort.scalar_valid && search)
                        {
                            self.scalar_start(phase, setup, &history, &mut emit);
                        }
                    }
                }
                if !qualified && search {
                    let pair = self.search.current_pair();
                    let (variance, correlation) = self.search.coarse_statistics(phase, &pair, dot);
                    if adaptive_fit::coarse(variance, correlation) {
                        // The successor may need the adaptive path even while
                        // its truncated scalar predecessor still owns FEC.
                        self.cohort.seed(self.search.time);
                    }
                }
            }
            if self.cohort.active && self.search.time == self.cohort.deadline {
                self.cohort.active = false;
                if !self.cohort.legacy {
                    self.select_adaptive(&mut emit);
                }
            }
            self.service_fec(&mut emit_header);
            // Sync admission/cancellation must precede this commitment check,
            // including a successor recognized on the exact final+99 tick.
            self.publish_complete(&mut emit);
        }
    }
}

const _: () = assert!(core::mem::size_of::<AdaptiveReceiver>() <= 2016);

#[cfg(test)]
#[path = "adaptive_tests.rs"]
mod tests;
