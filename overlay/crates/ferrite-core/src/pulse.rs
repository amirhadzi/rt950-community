//! Aggregate timing of amplitude changes on one frequency, using sampled RSSI. The detector keeps width
//! groups and counts only. It discards interrupted captures and omits the quiet time between bursts.

/// Nominal RSSI sampling period and the shortest duration to report. The receiver may limit this further.
pub const SAMPLE_US: u32 = 1_000;
pub const MIN_WIDTH_US: u32 = 3 * SAMPLE_US;
const MAX_STEP_US: u32 = 2 * SAMPLE_US;
const QUIET_US: u32 = 30_000;
const MAX_WIDTH_US: u32 = 50_000;
const MAX_BURST_US: u32 = 500_000;
const SETTLE: u8 = 60;
const OPEN_DB: i16 = 10;
const CLOSE_DB: i16 = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pattern {
    #[default]
    Mixed,
    Width,
    Gap,
    Regular,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Summary {
    pub pulses: u16,
    pub on_us: [u16; 2],
    pub gap_us: [u16; 2],
    /// Intervals shorter than the nominal timing limit or outside the displayed groups.
    pub other: u16,
    pub pattern: Pattern,
}

#[derive(Clone, Copy, Default, Debug)]
struct Group {
    mean: u16,
    count: u16,
}

impl Group {
    // Keep the two calls scalar: the Radio task measures this in fast flash.
    #[inline(never)]
    fn record(&mut self, width: u16) -> bool {
        let tolerance = (SAMPLE_US as u16).max(self.mean / 5);
        if self.count != 0 && self.mean.abs_diff(width) > tolerance {
            return false;
        }
        self.count += 1;
        self.mean = (self.mean as i32 + (width as i32 - self.mean as i32) / self.count as i32) as u16;
        true
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Groups {
    first: Group,
    second: Group,
    other: u16,
}

impl Groups {
    fn add(&mut self, width: u32) {
        // Keep the limits immediate: an inclusive range can be emitted as a slow-flash constant.
        if MIN_WIDTH_US <= width && width <= MAX_WIDTH_US && (self.first.record(width as u16) || self.second.record(width as u16)) {
            return;
        }
        self.other += 1;
    }

    fn widths(&self) -> [u16; 2] {
        let (first, second) = (self.first.mean, self.second.mean);
        if second != 0 && second < first {
            [second, first]
        } else {
            [first, second]
        }
    }

    fn groups(&self) -> u8 {
        let [short, long] = self.widths();
        let (first, second) = (self.first.count, self.second.count);
        if first >= 2 && second >= 2
            && self.other * 5 <= first + second
            && long - short >= (2 * SAMPLE_US as u16).max(short / 2)
        {
            2
        } else if first >= 3 && (second + self.other) * 5 <= first {
            1
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Burst {
    start: u32,
    on: Groups,
    gap: Groups,
}

impl Burst {
    fn summary(self) -> Summary {
        let pattern = match (self.on.groups(), self.gap.groups()) {
            (2, 1) => Pattern::Width,
            (1, 2) => Pattern::Gap,
            (1, 1) => Pattern::Regular,
            _ => Pattern::Mixed,
        };
        Summary {
            pulses: self.on.first.count + self.on.second.count + self.on.other,
            on_us: self.on.widths(),
            gap_us: self.gap.widths(),
            other: self.on.other + self.gap.other,
            pattern,
        }
    }
}

#[derive(Default, Debug)]
pub struct Detector {
    seen: u8,
    floor: i16,
    last: u32,
    on: bool,
    need_idle: bool,
    edge: u32,
    candidate: Option<u32>,
    burst: Option<Burst>,
}

impl Detector {
    pub fn ready(&self) -> bool {
        self.seen >= SETTLE
    }

    /// Called in sample order. A gap or a continuous carrier invalidates the partial measurement.
    pub fn feed(&mut self, now: u32, dbm: i16) -> Option<Summary> {
        if self.seen != 0 && now.wrapping_sub(self.last) > MAX_STEP_US {
            self.burst = None;
            self.candidate = None;
            self.on = false;
            self.need_idle = true;
        }
        self.last = now;
        // Settle on the lowest reading, then follow the idle floor, with a slower response to a rise.
        let level = dbm * 16;
        if !self.ready() {
            self.floor = if self.seen == 0 { level } else { self.floor.min(level) };
            self.seen += 1;
            return None;
        }
        let over = level - self.floor;
        if self.need_idle {
            self.need_idle = over >= CLOSE_DB * 16;
            self.edge = now;
            return None;
        }
        let mut report = None;
        if self.burst.is_some_and(|b| now.wrapping_sub(b.start) >= MAX_BURST_US) {
            self.burst = None;
        }
        if !self.on && self.candidate.is_none() && now.wrapping_sub(self.edge) >= QUIET_US {
            report = self.finish();
        }
        let next = over >= if self.on { CLOSE_DB * 16 } else { OPEN_DB * 16 };
        if next == self.on {
            self.candidate = None;
            if !next && self.burst.is_none() {
                self.floor += if over < 0 { over / 4 } else { over / 128 };
            }
        } else if let Some(edge) = self.candidate.take() {
            if next {
                let gap = edge.wrapping_sub(self.edge);
                if gap >= QUIET_US && self.burst.is_some() {
                    report = self.finish();
                }
                if let Some(b) = &mut self.burst {
                    b.gap.add(gap);
                } else {
                    self.burst = Some(Burst { start: edge, ..Burst::default() });
                }
            } else if let Some(b) = &mut self.burst {
                b.on.add(edge.wrapping_sub(self.edge));
            }
            (self.edge, self.on) = (edge, next);
        } else {
            self.candidate = Some(now);
        }
        report
    }

    fn finish(&mut self) -> Option<Summary> {
        let s = self.burst.take()?.summary();
        (s.pulses != 0).then_some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Run {
        detector: Detector,
        now: u32,
        report: Option<Summary>,
    }

    impl Run {
        fn new(now: u32) -> Self {
            let mut r = Self { detector: Detector::default(), now, report: None };
            r.level(70, -108);
            r
        }

        fn level(&mut self, ms: u32, dbm: i16) {
            for _ in 0..ms {
                let noise = ((self.now >> 2) % 3) as i16 - 1;
                self.now = self.now.wrapping_add(SAMPLE_US);
                if let Some(s) = self.detector.feed(self.now, dbm + noise) {
                    assert!(self.report.replace(s).is_none());
                }
            }
        }
    }

    #[test]
    fn measures_width_patterns_across_timer_wrap() {
        let mut r = Run::new(u32::MAX - 85_000);
        for ms in [5, 10, 5, 10, 5, 10] {
            r.level(ms, -74);
            r.level(6, -108);
        }
        r.level(35, -108);
        assert_eq!(r.report, Some(Summary { pulses: 6, on_us: [5_000, 10_000], gap_us: [6_000, 0], other: 0, pattern: Pattern::Width }));
    }

    #[test]
    fn measures_gap_patterns_and_ignores_isolated_glitches() {
        let mut r = Run::new(0);
        r.level(1, -70);
        r.level(80, -108);
        for ms in [5, 11, 5, 11, 5, 11, 5] {
            r.level(7, -74);
            r.level(ms, -108);
        }
        r.level(35, -108);
        assert_eq!(r.report, Some(Summary { pulses: 7, on_us: [7_000, 0], gap_us: [5_000, 11_000], other: 0, pattern: Pattern::Gap }));
    }

    #[test]
    fn an_interrupted_capture_or_continuous_carrier_is_not_reported() {
        let mut r = Run::new(0);
        r.level(6, -74);
        r.now += 5 * SAMPLE_US;
        r.level(60, -108);
        r.level(800, -74);
        r.level(60, -108);
        assert!(r.report.is_none());
        r.level(8, -74);
        r.level(31, -108);
        assert_eq!(r.report.unwrap().on_us, [8_000, 0]);
    }

    #[test]
    fn reports_unresolved_intervals_and_does_not_guess_for_a_sparse_burst() {
        let mut r = Run::new(0);
        r.level(2, -74);
        r.level(5, -108);
        r.level(12, -74);
        r.level(31, -108);
        assert_eq!(r.report, Some(Summary { pulses: 2, on_us: [12_000, 0], gap_us: [5_000, 0], other: 1, pattern: Pattern::Mixed }));
    }
}
