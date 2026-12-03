//! Bounded, receive-only channel surveys. The caller owns the RF path and validates its frequency plan.
//!
//! A tune request is acknowledged only after the receiver has actually changed frequency. Settling and
//! off-channel time never enter the occupancy denominator. Only adjacent valid samples, no further apart
//! than `max_gap_ms`, contribute time; the preceding sample's classification is held across that interval.
//! Consequently occupancy is a sampled estimate, not proof that short bursts were absent between samples.
//! Missing samples, tune changes and long gaps break continuity. A scan cannot measure unseen channels.
//!
//! Time arguments are wrapping monotonic milliseconds, with less than 2^31 ms between calls. Counters
//! saturate (u32 milliseconds: about 49.7 days). `snapshot().clock_discontinuities` records backward/ambiguous
//! clock steps; these restart acquisition without treating the step as observed or elapsed time.

use crate::freq::Freq10;

pub const MAX_CHANNELS: usize = 16;
pub const HISTORY_ROWS: usize = 32;
pub const TUNE_TIMEOUT_MS: u32 = 2_000;
const MAX_INTERVAL_MS: u32 = 86_400_000;

/// One row per sequential pass, newest first, including the unfinished pass. A cell is the strongest
/// accepted sample in that visit, not occupancy or simultaneous coverage of the whole channel plan.
/// Four bits distinguish unobserved (0), quiet (1), and fourteen busy peak-strength bins (2..=15).
/// Quiet means at least one valid sample was below the configured threshold and none was above it;
/// it does not prove that a burst was absent between samples. Row timestamps mark pass starts, not
/// per-channel acquisition times. Exact latest acquisition times remain in ChannelStats::last_ms.
pub struct History {
    cells: [[u8; MAX_CHANNELS / 2]; HISTORY_ROWS],
    started: [u32; HISTORY_ROWS],
    version: u32,
    head: u8,
    len: u8,
}

impl History {
    const fn new() -> Self {
        Self { cells: [[0; MAX_CHANNELS / 2]; HISTORY_ROWS], started: [0; HISTORY_ROWS], version: 0, head: 0, len: 0 }
    }

    fn clear(&mut self) {
        // Old cells are inaccessible and each new row is cleared before reuse. No large temporary.
        self.len = 0;
        self.version = self.version.wrapping_add(1);
    }

    fn begin(&mut self, now: u32) {
        self.head = (self.head + 1) % HISTORY_ROWS as u8;
        self.len = (self.len + 1).min(HISTORY_ROWS as u8);
        self.cells[self.head as usize].fill(0);
        self.started[self.head as usize] = now;
        self.version = self.version.wrapping_add(1);
    }

    fn sample(&mut self, channel: usize, now: u32, dbm: i16, busy: bool) {
        if self.len == 0 { self.begin(now); }
        let level = if busy { 2 + ((dbm + 120).clamp(0, 78) / 6) as u8 } else { 1 };
        let shift = (channel % 2) * 4;
        let cell = &mut self.cells[self.head as usize][channel / 2];
        if (*cell >> shift) & 15 < level {
            *cell = (*cell & !(15 << shift)) | (level << shift);
            self.version = self.version.wrapping_add(1);
        }
    }

    pub fn len(&self) -> usize { self.len as usize }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    /// Changes only when visible history changes; suitable for bounded incremental rendering.
    pub fn version(&self) -> u32 { self.version }

    fn index(&self, age: usize) -> Option<usize> {
        (age < self.len()).then(|| (self.head as usize + HISTORY_ROWS - age) % HISTORY_ROWS)
    }

    pub fn started_ms(&self, age: usize) -> Option<u32> { self.index(age).map(|i| self.started[i]) }

    /// None is unobserved (or outside the retained history); Some(0) is quiet. Busy levels 1..=14
    /// quantize peak RSSI in 6 dB bins anchored at -120 dBm, saturating outside -120..=-42 dBm.
    /// Thresholding is independent: these levels never represent an occupancy percentage.
    pub fn level(&self, age: usize, channel: usize) -> Option<u8> {
        if channel >= MAX_CHANNELS { return None; }
        let i = self.index(age)?;
        let value = self.cells[i][channel / 2] >> ((channel % 2) * 4) & 15;
        (value != 0).then(|| value - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Threshold {
    /// Fixed dBm threshold, inclusive. Preferred for reproducible comparisons.
    Absolute(i16),
    /// dB above a per-channel estimated idle floor. The first sample seeds that floor and is treated as
    /// idle: start on an idle channel, or use Absolute. This is not a calibrated noise measurement.
    AboveFloor(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub settle_ms: u32,
    /// Sampling window after settling; the next channel is requested at its end.
    pub dwell_ms: u32,
    pub sample_ms: u32,
    pub max_gap_ms: u32,
    /// Minimum cycle start-to-start time. Zero scans continuously; an overrun never triggers catch-up.
    pub revisit_ms: u32,
    pub threshold: Threshold,
}

impl Default for Config {
    fn default() -> Self {
        Self { settle_ms: 150, dwell_ms: 1000, sample_ms: 50, max_gap_ms: 250, revisit_ms: 0, threshold: Threshold::Absolute(-100) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Empty,
    TooMany,
    Frequency,
    Duplicate,
    Timing,
    Threshold,
}

impl Config {
    fn validate(self) -> Result<(), Error> {
        if self.sample_ms == 0 || self.sample_ms > 60_000 || self.settle_ms > 60_000
            || self.dwell_ms < self.sample_ms.saturating_mul(2) || self.dwell_ms > MAX_INTERVAL_MS
            || self.max_gap_ms < self.sample_ms || self.max_gap_ms > self.dwell_ms
            || self.revisit_ms > MAX_INTERVAL_MS
        {
            return Err(Error::Timing);
        }
        match self.threshold {
            Threshold::Absolute(dbm) if !(-160..=20).contains(&dbm) => Err(Error::Threshold),
            Threshold::AboveFloor(db) if !(1..=100).contains(&db) => Err(Error::Threshold),
            _ => Ok(()),
        }
    }
}

/// Compact scalar record suitable for a versioned transport schema. All durations are milliseconds;
/// frequency is in 10 Hz units. RSSI fields and last_ms are meaningful only when samples != 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelStats {
    pub freq: Freq10,
    pub observed_ms: u32,
    pub busy_ms: u32,
    /// Discarded intervals closed by a later valid sample. An unfinished gap and deliberate scan/settle
    /// time are not included: this is diagnostic missing time, not elapsed_ms minus observed_ms.
    pub gap_ms: u32,
    pub samples: u32,
    pub busy_samples: u32,
    pub last_ms: u32,
    pub min_dbm: i16,
    pub max_dbm: i16,
    pub last_dbm: i16,
    pub visits: u16,
    pub gaps: u16,
    pub invalid_samples: u16,
    floor_q8: i32,
}

impl ChannelStats {
    const EMPTY: Self = Self {
        freq: 0, observed_ms: 0, busy_ms: 0, gap_ms: 0, samples: 0, busy_samples: 0, last_ms: 0,
        min_dbm: 0, max_dbm: 0, last_dbm: 0, visits: 0, gaps: 0, invalid_samples: 0, floor_q8: 0,
    };

    /// Estimated idle floor, seeded by the first sample, following lower samples immediately and rising
    /// slowly on samples classified as idle. It carries across visits but resets with a new survey.
    pub fn noise_floor_dbm(&self) -> Option<i16> {
        (self.samples != 0).then_some((self.floor_q8 / 256) as i16)
    }

    /// Tenths of a percent; None means no measured exposure, not a silent channel.
    pub fn occupancy_permille(&self) -> Option<u16> {
        (self.observed_ms != 0).then(|| ((self.busy_ms as u64 * 1000) / self.observed_ms as u64).min(1000) as u16)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Wait,
    Tune { index: u8, freq: Freq10 },
    Sample { index: u8, freq: Freq10 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase { Stopped, NeedTune, Tuning, Settling, Sampling, Revisit }

#[derive(Clone, Copy)]
struct Previous { at: u32, busy: bool }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub running: bool,
    pub start_ms: u32,
    pub now_ms: u32,
    pub elapsed_ms: u32,
    pub index: Option<u8>,
    pub channels: u8,
    pub cycles: u32,
    pub clock_discontinuities: u32,
}

pub struct Survey {
    channels: [ChannelStats; MAX_CHANNELS],
    history: History,
    config: Config,
    phase: Phase,
    len: u8,
    index: u8,
    start_ms: u32,
    now_ms: u32,
    elapsed_ms: u32,
    cycle_at: u32,
    phase_at: u32,
    sample_at: u32,
    sample_due: bool,
    previous: Option<Previous>,
    capture_at: Option<u32>,
    /// Last rejected interval's start, carried only inside this dwell until valid reception returns.
    gap_at: Option<u32>,
    cycles: u32,
    clock_discontinuities: u32,
}

impl Default for Survey {
    fn default() -> Self { Self::new() }
}

impl Survey {
    pub const fn new() -> Self {
        Self {
            channels: [ChannelStats::EMPTY; MAX_CHANNELS],
            history: History::new(),
            config: Config { settle_ms: 150, dwell_ms: 1000, sample_ms: 50, max_gap_ms: 250, revisit_ms: 0, threshold: Threshold::Absolute(-100) },
            phase: Phase::Stopped, len: 0, index: 0, start_ms: 0, now_ms: 0, elapsed_ms: 0,
            cycle_at: 0, phase_at: 0, sample_at: 0, sample_due: false, previous: None, capture_at: None, gap_at: None,
            cycles: 0, clock_discontinuities: 0,
        }
    }

    /// Starts a fresh survey; a rejected configuration leaves the previous survey unchanged. The caller
    /// must reject unsupported frequencies, mixed RF paths and plans that would move a mechanical relay.
    pub fn start(&mut self, freqs: &[Freq10], config: Config, now: u32) -> Result<(), Error> {
        config.validate()?;
        if freqs.is_empty() { return Err(Error::Empty); }
        if freqs.len() > MAX_CHANNELS { return Err(Error::TooMany); }
        for (i, &freq) in freqs.iter().enumerate() {
            if freq == 0 { return Err(Error::Frequency); }
            if freqs[..i].contains(&freq) { return Err(Error::Duplicate); }
        }
        // Reset in place: constructing another Survey here can cost nearly 1 KiB of task stack.
        self.channels.fill(ChannelStats::EMPTY);
        self.history.clear();
        self.index = 0;
        self.elapsed_ms = 0;
        self.phase_at = 0;
        self.sample_at = 0;
        self.sample_due = false;
        self.previous = None;
        self.capture_at = None;
        self.gap_at = None;
        self.cycles = 0;
        self.clock_discontinuities = 0;
        for (row, &freq) in self.channels.iter_mut().zip(freqs) { row.freq = freq; }
        self.config = config;
        self.len = freqs.len() as u8;
        self.phase = Phase::NeedTune;
        self.start_ms = now;
        self.now_ms = now;
        self.cycle_at = now;
        Ok(())
    }

    /// Keeps the final records available. Stop at the last observed clock time; no implied tail is counted.
    pub fn stop(&mut self) {
        self.phase = Phase::Stopped;
        self.previous = None;
        self.capture_at = None;
        self.gap_at = None;
        self.sample_due = false;
    }

    pub fn config(&self) -> Config { self.config }
    pub fn running(&self) -> bool { self.phase != Phase::Stopped }
    pub fn len(&self) -> usize { self.len as usize }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn stats(&self, index: usize) -> Option<&ChannelStats> { self.channels[..self.len()].get(index) }
    pub fn history(&self) -> &History { &self.history }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            running: self.running(), start_ms: self.start_ms, now_ms: self.now_ms, elapsed_ms: self.elapsed_ms,
            index: self.running().then_some(self.index), channels: self.len, cycles: self.cycles,
            clock_discontinuities: self.clock_discontinuities,
        }
    }

    fn clock(&mut self, now: u32) -> bool {
        let delta = now.wrapping_sub(self.now_ms);
        self.now_ms = now;
        // Keep a long scheduler outage from merging distant observations into the same pass.
        // Ordinary missing RF readings leave their cells unseen; no catch-up rows are invented.
        if delta > self.config.max_gap_ms.max(TUNE_TIMEOUT_MS) { self.history.clear(); }
        if delta >= 1 << 31 {
            self.clock_discontinuities = self.clock_discontinuities.saturating_add(1);
            self.previous = None;
            self.capture_at = None;
            self.gap_at = None;
            self.sample_due = false;
            self.phase = Phase::NeedTune;
            self.cycle_at = now;
            false
        } else {
            self.elapsed_ms = self.elapsed_ms.saturating_add(delta);
            true
        }
    }

    fn advance(&mut self, now: u32) {
        self.previous = None;
        self.capture_at = None;
        self.gap_at = None;
        self.sample_due = false;
        self.index += 1;
        if self.index == self.len {
            self.index = 0;
            self.cycles = self.cycles.saturating_add(1);
            self.phase = Phase::Revisit;
        } else {
            self.phase = Phase::NeedTune;
        }
        self.phase_at = now;
    }

    /// At most one bounded scheduling decision per call. No allocations, waiting, or catch-up loops.
    /// Answer Sample with sample(), including None for an unavailable reading; answer Tune with tuned()
    /// only when the actual receiver is on the requested frequency. An unacknowledged tune times out.
    pub fn tick(&mut self, now: u32) -> Action {
        if !self.running() || !self.clock(now) { return Action::Wait; }
        match self.phase {
            Phase::Stopped => return Action::Wait,
            Phase::Tuning => {
                if now.wrapping_sub(self.phase_at) >= TUNE_TIMEOUT_MS {
                    let row = &mut self.channels[self.index as usize];
                    row.gaps = row.gaps.saturating_add(1);
                    self.advance(now);
                }
                return Action::Wait;
            }
            Phase::Settling => {
                if now.wrapping_sub(self.phase_at) < self.config.settle_ms { return Action::Wait; }
                self.phase = Phase::Sampling;
                // Timestamped RF samples may precede this UI/scheduler tick. The window begins at the
                // actual settle deadline; late task wakes never extend it or invent observed time.
                self.phase_at = self.phase_at.wrapping_add(self.config.settle_ms);
                if now.wrapping_sub(self.phase_at) >= self.config.dwell_ms {
                    self.advance(now);
                    return Action::Wait;
                }
                self.sample_at = now.wrapping_sub(self.config.sample_ms);
            }
            Phase::Sampling => {
                if now.wrapping_sub(self.phase_at) >= self.config.dwell_ms {
                    self.advance(now);
                    return Action::Wait;
                }
            }
            Phase::Revisit => {
                if now.wrapping_sub(self.cycle_at) < self.config.revisit_ms { return Action::Wait; }
                self.cycle_at = now;
                self.phase = Phase::NeedTune;
            }
            Phase::NeedTune => {}
        }
        let freq = self.channels[self.index as usize].freq;
        if self.phase == Phase::NeedTune {
            if self.index == 0 { self.cycle_at = now; }
            if self.index == 0 || self.history.is_empty() { self.history.begin(now); }
            self.phase = Phase::Tuning;
            self.phase_at = now;
            return Action::Tune { index: self.index, freq };
        }
        if self.phase == Phase::Sampling && now.wrapping_sub(self.sample_at) >= self.config.sample_ms {
            if self.sample_due { self.missing(self.sample_at); }
            self.sample_due = true;
            self.sample_at = now;
            return Action::Sample { index: self.index, freq };
        }
        Action::Wait
    }

    /// `now` is the receiver's acquisition timestamp, possibly slightly earlier than the last UI tick.
    /// It must be at/after the request: a stale pre-tune RSSI read cannot acknowledge a new tune.
    pub fn tuned(&mut self, now: u32, freq: Freq10) -> bool {
        if self.phase != Phase::Tuning || now.wrapping_sub(self.phase_at) >= TUNE_TIMEOUT_MS
            || self.channels[self.index as usize].freq != freq { return false; }
        self.phase = Phase::Settling;
        self.phase_at = now;
        let row = &mut self.channels[self.index as usize];
        row.visits = row.visits.saturating_add(1);
        true
    }

    fn missing(&mut self, now: u32) {
        let row = &mut self.channels[self.index as usize];
        row.invalid_samples = row.invalid_samples.saturating_add(1);
        if self.gap_at.is_none() {
            self.gap_at = Some(self.previous.map_or(now, |p| p.at));
            row.gaps = row.gaps.saturating_add(1);
        }
        self.previous = None;
    }

    /// Returns true for an accepted RSSI sample. `now` is its actual acquisition timestamp, not the UI
    /// delivery time, and may precede the last tick. Call only for the correctly tuned active receive
    /// path. None, wrong-frequency or out-of-range RSSI readings invalidate continuity. Values are dBm.
    pub fn sample(&mut self, now: u32, freq: Freq10, dbm: Option<i16>) -> bool {
        if self.phase != Phase::Sampling || !self.sample_due { return false; }
        // Out-of-window/stale/duplicate records are not a response to the pending fresh-read request.
        // Leave it pending so the caller can retry; never let delayed delivery rewind an interval.
        if now.wrapping_sub(self.phase_at) >= self.config.dwell_ms
            || self.capture_at.is_some_and(|at| now.wrapping_sub(at) == 0 || now.wrapping_sub(at) >= 1 << 31)
        { return false; }
        self.sample_due = false;
        self.capture_at = Some(now);
        let Some(dbm) = dbm.filter(|&x| (-160..=20).contains(&x)) else { self.missing(now); return false; };
        if self.channels[self.index as usize].freq != freq { self.missing(now); return false; }
        let row = &mut self.channels[self.index as usize];
        let first = row.samples == 0;
        let busy = match self.config.threshold {
            Threshold::Absolute(threshold) => dbm >= threshold,
            Threshold::AboveFloor(margin) => !first && dbm as i32 * 256 >= row.floor_q8 + margin as i32 * 256,
        };
        if let Some(gap) = self.gap_at.take() {
            let delta = now.wrapping_sub(gap);
            // An initial delayed record can precede an unanswered request. There was no earlier valid
            // endpoint: retain the gap counter, but do not turn delivery latency into a wrapping duration.
            if delta < 1 << 31 { row.gap_ms = row.gap_ms.saturating_add(delta); }
        } else if let Some(previous) = self.previous {
            let delta = now.wrapping_sub(previous.at);
            if delta <= self.config.max_gap_ms {
                // Once the denominator saturates, preserve busy <= observed and stop accumulating time.
                let accepted = delta.min(u32::MAX - row.observed_ms);
                row.observed_ms += accepted;
                if previous.busy { row.busy_ms = row.busy_ms.saturating_add(accepted); }
            } else {
                row.gap_ms = row.gap_ms.saturating_add(delta);
                row.gaps = row.gaps.saturating_add(1);
            }
        }
        if first {
            row.min_dbm = dbm;
            row.max_dbm = dbm;
            row.floor_q8 = dbm as i32 * 256;
        } else {
            row.min_dbm = row.min_dbm.min(dbm);
            row.max_dbm = row.max_dbm.max(dbm);
            let level = dbm as i32 * 256;
            if level < row.floor_q8 { row.floor_q8 = level; }
            else if !busy { row.floor_q8 += (level - row.floor_q8) / 32; }
        }
        row.samples = row.samples.saturating_add(1);
        row.busy_samples = row.busy_samples.saturating_add(busy as u32);
        row.last_ms = now;
        row.last_dbm = dbm;
        self.history.sample(self.index as usize, now, dbm, busy);
        self.previous = Some(Previous { at: now, busy });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Freq10 = 14_500_000;
    const B: Freq10 = 14_550_000;

    fn config() -> Config {
        Config { settle_ms: 10, dwell_ms: 100, sample_ms: 10, max_gap_ms: 20, revisit_ms: 0, threshold: Threshold::Absolute(-100) }
    }

    fn started(freqs: &[Freq10], now: u32) -> Survey {
        let mut s = Survey::new();
        s.start(freqs, config(), now).unwrap();
        assert_eq!(s.tick(now), Action::Tune { index: 0, freq: freqs[0] });
        assert!(s.tuned(now, freqs[0]));
        s
    }

    fn feed(s: &mut Survey, now: u32, freq: Freq10, dbm: Option<i16>) {
        assert!(matches!(s.tick(now), Action::Sample { .. }));
        assert_eq!(s.sample(now, freq, dbm), dbm.is_some());
    }

    #[test]
    fn exposure_excludes_settle_off_channel_and_unmeasured_tail() {
        let mut s = started(&[A, B], 0);
        assert_eq!(s.tick(9), Action::Wait);
        assert!(!s.sample(9, A, Some(-70)));
        feed(&mut s, 10, A, Some(-110));
        feed(&mut s, 20, A, Some(-80));
        feed(&mut s, 30, A, Some(-110));
        assert_eq!(s.stats(0).unwrap().observed_ms, 20);
        assert_eq!(s.stats(0).unwrap().busy_ms, 10);
        assert_eq!(s.stats(0).unwrap().occupancy_permille(), Some(500));
        assert_eq!(s.tick(110), Action::Wait);
        assert_eq!(s.tick(111), Action::Tune { index: 1, freq: B });
        assert!(s.tuned(115, B));
        feed(&mut s, 125, B, Some(-70));
        feed(&mut s, 135, B, Some(-70));
        assert_eq!(s.stats(0).unwrap().observed_ms, 20);
        assert_eq!(s.stats(1).unwrap().observed_ms, 10);
        assert_eq!(s.snapshot().elapsed_ms, 135);
    }

    #[test]
    fn missing_and_late_samples_never_become_observation_time() {
        let mut s = started(&[A], 0);
        feed(&mut s, 10, A, Some(-80));
        feed(&mut s, 20, A, None);
        feed(&mut s, 30, A, Some(-80));
        feed(&mut s, 40, A, Some(-80));
        feed(&mut s, 80, A, Some(-80));
        feed(&mut s, 90, A, Some(-80));
        let row = s.stats(0).unwrap();
        assert_eq!((row.observed_ms, row.busy_ms, row.gap_ms), (20, 20, 60));
        assert_eq!((row.gaps, row.invalid_samples), (2, 1));
    }

    #[test]
    fn unanswered_requests_and_wrong_frequency_break_continuity() {
        let mut s = started(&[A], 0);
        feed(&mut s, 10, A, Some(-80));
        assert!(matches!(s.tick(20), Action::Sample { .. }));
        feed(&mut s, 30, A, Some(-80));
        assert!(matches!(s.tick(40), Action::Sample { .. }));
        assert!(!s.sample(40, B, Some(-80)));
        feed(&mut s, 50, A, Some(-80));
        feed(&mut s, 60, A, Some(-80));
        let row = s.stats(0).unwrap();
        assert_eq!((row.observed_ms, row.gap_ms, row.invalid_samples), (10, 40, 2));
    }

    #[test]
    fn wrapping_clock_is_continuous_but_backward_clock_restarts_acquisition() {
        let start = u32::MAX - 15;
        let mut s = started(&[A], start);
        feed(&mut s, start.wrapping_add(10), A, Some(-80));
        feed(&mut s, start.wrapping_add(20), A, Some(-80));
        assert_eq!(s.stats(0).unwrap().observed_ms, 10);
        assert_eq!(s.snapshot().elapsed_ms, 20);
        assert_eq!(s.tick(3), Action::Wait);
        assert_eq!(s.snapshot().clock_discontinuities, 1);
        assert_eq!(s.snapshot().elapsed_ms, 20);
        assert_eq!(s.tick(4), Action::Tune { index: 0, freq: A });
        assert!(s.tuned(4, A));
        feed(&mut s, 14, A, Some(-80));
        assert_eq!(s.stats(0).unwrap().observed_ms, 10);
    }

    #[test]
    fn revisit_waits_and_never_catches_up_missed_cycles() {
        let mut s = Survey::new();
        s.start(&[A], Config { revisit_ms: 1_000, ..config() }, 0).unwrap();
        assert!(matches!(s.tick(0), Action::Tune { .. }));
        assert!(s.tuned(0, A));
        feed(&mut s, 10, A, Some(-110));
        assert_eq!(s.tick(110), Action::Wait);
        assert_eq!(s.tick(999), Action::Wait);
        assert_eq!(s.tick(5_000), Action::Tune { index: 0, freq: A });
        assert_eq!(s.snapshot().cycles, 1);
        assert_eq!(s.tick(5_000), Action::Wait);
    }

    #[test]
    fn tune_must_be_acknowledged_and_times_out_without_false_exposure() {
        let mut s = Survey::new();
        s.start(&[A, B], config(), 0).unwrap();
        assert!(matches!(s.tick(0), Action::Tune { .. }));
        assert!(!s.tuned(10, B));
        assert_eq!(s.tick(TUNE_TIMEOUT_MS), Action::Wait);
        assert_eq!(s.tick(TUNE_TIMEOUT_MS + 1), Action::Tune { index: 1, freq: B });
        assert_eq!(s.stats(0).unwrap().gaps, 1);
        assert_eq!(s.stats(0).unwrap().occupancy_permille(), None);
    }

    #[test]
    fn dynamic_floor_has_explicit_seed_and_does_not_follow_busy_signal_up() {
        let mut s = Survey::new();
        s.start(&[A], Config { threshold: Threshold::AboveFloor(10), ..config() }, 0).unwrap();
        s.tick(0);
        s.tuned(0, A);
        feed(&mut s, 10, A, Some(-110));
        feed(&mut s, 20, A, Some(-100));
        feed(&mut s, 30, A, Some(-80));
        feed(&mut s, 40, A, Some(-120));
        let row = s.stats(0).unwrap();
        assert_eq!((row.samples, row.busy_samples, row.busy_ms), (4, 2, 20));
        assert_eq!(row.noise_floor_dbm(), Some(-120));
        assert_eq!((row.min_dbm, row.max_dbm), (-120, -80));
    }

    #[test]
    fn time_counters_saturate_together_and_stop_retains_records() {
        let mut s = started(&[A], 0);
        feed(&mut s, 10, A, Some(-80));
        s.channels[0].observed_ms = u32::MAX - 5;
        s.channels[0].busy_ms = u32::MAX - 5;
        feed(&mut s, 20, A, Some(-80));
        feed(&mut s, 30, A, Some(-80));
        assert_eq!(s.channels[0].observed_ms, u32::MAX);
        assert_eq!(s.channels[0].busy_ms, u32::MAX);
        assert_eq!(s.channels[0].occupancy_permille(), Some(1000));
        s.stop();
        assert_eq!(s.tick(100_000), Action::Wait);
        assert!(!s.sample(100_000, A, Some(-80)));
        assert_eq!(s.snapshot().elapsed_ms, 30);
        assert_eq!(s.stats(0).unwrap().samples, 3);
    }

    #[test]
    fn invalid_configuration_does_not_destroy_an_active_survey() {
        let mut s = started(&[A], 0);
        for (freqs, cfg, error) in [
            (&[][..], config(), Error::Empty),
            (&[0][..], config(), Error::Frequency),
            (&[A, A][..], config(), Error::Duplicate),
            (&[A][..], Config { sample_ms: 0, ..config() }, Error::Timing),
            (&[A][..], Config { max_gap_ms: 1, ..config() }, Error::Timing),
            (&[A][..], Config { threshold: Threshold::AboveFloor(0), ..config() }, Error::Threshold),
        ] {
            assert_eq!(s.start(freqs, cfg, 500), Err(error));
            assert!(s.running());
            assert_eq!(s.stats(0).unwrap().freq, A);
            assert_eq!(s.snapshot().now_ms, 0);
        }
        assert_eq!(s.start(&[A; MAX_CHANNELS + 1], config(), 0), Err(Error::TooMany));
    }

    #[test]
    fn history_adds_at_most_400_bytes_and_empty_state_is_safe() {
        assert!(core::mem::size_of::<History>() <= 400);
        assert!(core::mem::size_of::<Survey>() <= 788 + 400);
        let mut s = Survey::new();
        assert_eq!(s.tick(0), Action::Wait);
        assert!(!s.tuned(0, A));
        assert!(s.stats(0).is_none());
        assert_eq!(s.snapshot().index, None);
    }

    #[test]
    fn timestamped_delivery_may_precede_scheduler_without_rewinding_exposure() {
        let mut s = Survey::new();
        s.start(&[A], config(), 0).unwrap();
        s.tick(0);
        assert_eq!(s.tick(5), Action::Wait);
        assert!(s.tuned(2, A));
        assert!(matches!(s.tick(20), Action::Sample { .. }));
        assert!(s.sample(15, A, Some(-80)));
        assert!(matches!(s.tick(30), Action::Sample { .. }));
        assert!(!s.sample(14, A, Some(-80)));
        assert!(!s.sample(15, A, Some(-80)));
        assert!(s.sample(25, A, Some(-80)));
        assert_eq!(s.stats(0).unwrap().observed_ms, 10);
        assert_eq!(s.snapshot().elapsed_ms, 30);
        assert_eq!(s.snapshot().clock_discontinuities, 0);
    }

    #[test]
    fn initial_late_delivery_cannot_wrap_the_missing_time_counter() {
        let mut s = started(&[A], 0);
        assert!(matches!(s.tick(20), Action::Sample { .. }));
        assert!(matches!(s.tick(30), Action::Sample { .. }));
        assert!(s.sample(15, A, Some(-80)));
        assert_eq!(s.stats(0).unwrap().gap_ms, 0);
        assert!(matches!(s.tick(40), Action::Sample { .. }));
        assert!(s.sample(25, A, Some(-80)));
        assert_eq!(s.stats(0).unwrap().observed_ms, 10);
    }

    #[test]
    fn invalid_capture_also_prevents_out_of_order_delivery() {
        let mut s = started(&[A], 0);
        feed(&mut s, 10, A, Some(-80));
        feed(&mut s, 20, A, None);
        assert!(matches!(s.tick(30), Action::Sample { .. }));
        assert!(!s.sample(15, A, Some(-80)));
        assert!(s.sample(25, A, Some(-80)));
        assert_eq!(s.stats(0).unwrap().observed_ms, 0);
        assert_eq!(s.stats(0).unwrap().gap_ms, 15);
    }

    #[test]
    fn late_settle_wake_skips_expired_window_instead_of_extending_it() {
        let mut s = started(&[A, B], 0);
        assert_eq!(s.tick(500), Action::Wait);
        assert_eq!(s.tick(501), Action::Tune { index: 1, freq: B });
        assert_eq!(s.stats(0).unwrap().samples, 0);
        assert_eq!(s.stats(0).unwrap().observed_ms, 0);
    }

    #[test]
    fn every_configured_channel_gets_a_visit_and_restart_clears_old_rows() {
        let freqs = core::array::from_fn::<_, MAX_CHANNELS, _>(|i| A + i as u32 * 1_000);
        let mut s = Survey::new();
        s.start(&freqs, config(), 0).unwrap();
        let mut now = 0;
        for (index, &freq) in freqs.iter().enumerate() {
            assert_eq!(s.tick(now), Action::Tune { index: index as u8, freq });
            assert!(s.tuned(now, freq));
            feed(&mut s, now + 10, freq, Some(-110));
            feed(&mut s, now + 20, freq, Some(-80));
            assert_eq!(s.tick(now + 110), Action::Wait);
            now += 111;
        }
        assert_eq!(s.snapshot().cycles, 1);
        assert_eq!(s.len(), MAX_CHANNELS);
        for index in 0..MAX_CHANNELS {
            let row = s.stats(index).unwrap();
            assert_eq!((row.visits, row.samples, row.observed_ms), (1, 2, 10));
        }
        s.start(&[B], config(), now).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s.stats(0).unwrap().samples, 0);
        assert!(s.stats(1).is_none());
        assert_eq!(s.snapshot().cycles, 0);
    }

    #[test]
    fn history_distinguishes_partial_unobserved_quiet_and_busy_without_inventing_time() {
        let mut s = started(&[A, B], 0);
        assert_eq!(s.history().len(), 1);
        assert_eq!(s.history().started_ms(0), Some(0));
        assert_eq!(s.history().level(0, 0), None);
        feed(&mut s, 10, A, None);
        assert_eq!(s.history().level(0, 0), None);
        feed(&mut s, 20, A, Some(-110));
        assert_eq!(s.stats(0).unwrap().observed_ms, 0);
        assert_eq!(s.history().level(0, 0), Some(0), "a valid sample is evidence, even before time can be measured");
        let version = s.history().version();
        assert!(!s.sample(20, A, Some(20)), "replayed UI delivery is not another acquisition");
        assert_eq!(s.history().version(), version);
        feed(&mut s, 30, A, Some(-80));
        let peak = s.history().level(0, 0).unwrap();
        assert!(peak > 0);
        feed(&mut s, 40, A, Some(-110));
        assert_eq!(s.history().level(0, 0), Some(peak), "retain the visit's peak");
        assert_eq!(s.history().level(0, 1), None, "second channel has not been visited");
        assert_eq!(s.tick(110), Action::Wait);
        assert_eq!(s.tick(111), Action::Tune { index: 1, freq: B });
        assert!(s.tuned(111, B));
        assert!(matches!(s.tick(121), Action::Sample { .. }));
        assert!(!s.sample(121, A, Some(-40)), "wrong-frequency evidence cannot color B");
        assert_eq!(s.history().level(0, 1), None);
        feed(&mut s, 131, B, Some(-110));
        assert_eq!(s.history().level(0, 1), Some(0));
        assert_eq!(s.history().len(), 1, "channel advances share one sequential-pass row");
    }

    #[test]
    fn history_wraps_32_passes_and_clears_every_packed_channel_on_reuse() {
        let freqs = core::array::from_fn::<_, MAX_CHANNELS, _>(|i| A + i as u32 * 1_000);
        let mut s = Survey::new();
        s.start(&freqs, config(), 0).unwrap();
        let mut now = 0;
        for pass in 0..40 {
            for (index, &freq) in freqs.iter().enumerate() {
                assert_eq!(s.tick(now), Action::Tune { index: index as u8, freq });
                assert!(s.tuned(now, freq));
                let dbm = if (pass + index) % 3 == 0 { None }
                    else if (pass + index) % 3 == 1 { Some(-160) } else { Some(20) };
                feed(&mut s, now + 10, freq, dbm);
                assert_eq!(s.tick(now + 110), Action::Wait);
                now += 111;
            }
        }
        assert_eq!(s.history().len(), HISTORY_ROWS);
        for age in 0..HISTORY_ROWS {
            let pass = 39 - age;
            assert_eq!(s.history().started_ms(age), Some((pass * MAX_CHANNELS * 111) as u32));
            for channel in 0..MAX_CHANNELS {
                let expected = match (pass + channel) % 3 { 0 => None, 1 => Some(0), _ => Some(14) };
                assert_eq!(s.history().level(age, channel), expected, "pass {pass}, channel {channel}");
            }
        }
        assert_eq!(s.history().started_ms(HISTORY_ROWS), None);
        assert_eq!(s.history().level(0, MAX_CHANNELS), None);
        s.stop();
        s.tick(now + 10_000);
        assert_eq!(s.history().len(), HISTORY_ROWS, "stop preserves final evidence");
        s.start(&[B], config(), now + 10_000).unwrap();
        assert!(s.history().is_empty(), "a new run never inherits old frequencies or cells");
    }

    #[test]
    fn history_clock_wrap_is_safe_and_discontinuities_never_create_catchup_rows() {
        let start = u32::MAX - 15;
        let mut s = started(&[A, B], start);
        feed(&mut s, start.wrapping_add(10), A, Some(-110));
        feed(&mut s, start.wrapping_add(20), A, Some(-80));
        assert_eq!(s.history().started_ms(0), Some(start));
        assert!(s.history().level(0, 0).unwrap() > 0);
        assert_eq!(s.tick(3), Action::Wait, "backward clock");
        assert!(s.history().is_empty());
        assert!(matches!(s.tick(4), Action::Tune { .. }));
        assert!(s.tuned(4, A));
        feed(&mut s, 14, A, Some(-80));
        assert_eq!(s.tick(10_000), Action::Wait, "a long scheduler outage expires the dwell");
        assert!(s.history().is_empty());
        assert_eq!(s.tick(10_001), Action::Tune { index: 1, freq: B });
        assert_eq!(s.history().len(), 1, "only the actual resumed partial pass exists");
        assert_eq!(s.history().level(0, 0), None, "previous channel's old sample cannot leak into this partial pass");
        assert_eq!(s.history().started_ms(0), Some(10_001));
    }
}
