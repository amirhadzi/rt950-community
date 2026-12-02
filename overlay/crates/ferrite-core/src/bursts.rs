//! Short transmissions on one frequency, from its level alone: a personal build's burst log (`hacker`). Receive only,
//! and nothing of what was sent is read or kept: when each burst came, how long it lasted and how strong it was, and
//! whether they come at a steady interval (a sensor's report, a beacon).

/// Bursts kept, newest first.
pub const KEEP: usize = 24;
/// A level this far over the floor opens a burst, and back within [`CLOSE_DB`] of it ends one.
pub const OPEN_DB: i16 = 10;
pub const CLOSE_DB: i16 = 5;
/// Two bursts closer than this are one (a remote's repeats, a fade).
const JOIN_MS: u32 = 250;
/// Readings before the floor is trusted.
const SETTLE: u16 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Burst {
    /// When it began (the app's ms), how long, and its strongest reading.
    pub at: u32,
    pub ms: u32,
    pub peak: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bursts {
    list: [Burst; KEEP],
    len: u8,
    /// Since it was started on this frequency.
    pub count: u16,
    /// The floor, dBm x 16, and how many readings made it.
    floor: i32,
    seen: u16,
    open: bool,
    last: u32,
}

impl Default for Bursts {
    fn default() -> Self {
        Self::new()
    }
}

impl Bursts {
    pub const fn new() -> Self {
        Bursts { list: [Burst { at: 0, ms: 0, peak: 0 }; KEEP], len: 0, count: 0, floor: 0, seen: 0, open: false, last: 0 }
    }

    pub fn list(&self) -> &[Burst] {
        &self.list[..self.len as usize]
    }

    /// Started again, with an empty list.
    pub fn clear(&mut self) {
        (self.len, self.count, self.floor) = (0, 0, 0);
        (self.seen, self.open, self.last) = (0, false, 0);
    }

    /// Listening again after a gap: a burst that was on ends as it was, and the floor is read anew.
    pub fn resume(&mut self) {
        (self.open, self.seen) = (false, 0);
    }

    /// The floor (dBm) once known.
    pub fn floor(&self) -> Option<i16> {
        (self.seen >= SETTLE).then_some((self.floor / 16) as i16)
    }

    /// A burst is on now.
    pub fn on(&self) -> bool {
        self.open
    }

    /// A reading of the level at `now`. True when the list changed enough to draw (a burst began or ended).
    pub fn feed(&mut self, now: u32, dbm: i16) -> bool {
        let v = dbm as i32 * 16;
        if self.seen < SETTLE {
            // the lowest of the first readings: a burst on at the start doesn't make the floor
            self.floor = if self.seen == 0 { v } else { self.floor.min(v) };
            self.seen += 1;
            return false;
        }
        let over = v - self.floor;
        if !self.open {
            if over >= OPEN_DB as i32 * 16 {
                self.open = true;
                let joins = self.len > 0 && now.wrapping_sub(self.last) < JOIN_MS;
                if !joins {
                    let n = (self.len as usize).min(KEEP - 1);
                    self.list.copy_within(0..n, 1);
                    self.list[0] = Burst { at: now, ms: 0, peak: dbm };
                    self.len = n as u8 + 1;
                    self.count = self.count.saturating_add(1);
                }
                self.grow(now, dbm);
                return true;
            }
            // down at once, up slowly
            self.floor += if over < 0 { over / 4 } else { (over / 64).max((over > 0) as i32) };
            return false;
        }
        if over >= CLOSE_DB as i32 * 16 {
            self.grow(now, dbm);
            // a carrier that stays is the new floor after a minute
            if self.list[0].ms > 60_000 {
                self.floor += (over / 256).max(1);
            }
            return false;
        }
        self.open = false;
        self.last = now;
        true
    }

    fn grow(&mut self, now: u32, dbm: i16) {
        let b = &mut self.list[0];
        b.ms = now.wrapping_sub(b.at);
        b.peak = b.peak.max(dbm);
    }

    /// The bursts' interval when they come steadily: the last three gaps or more within an eighth of each other.
    pub fn every_ms(&self) -> Option<u32> {
        let l = self.list();
        if l.len() < 4 {
            return None;
        }
        let gap = |i: usize| l[i].at.wrapping_sub(l[i + 1].at);
        let g = gap(0);
        (1..3).all(|i| gap(i).abs_diff(g) <= g / 8).then_some((gap(0) + gap(1) + gap(2)) / 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Run(Bursts, u32);
    impl Run {
        fn level(&mut self, ms: u32, dbm: i16) {
            for _ in 0..ms / 10 {
                let wobble = (self.1 / 10 % 3) as i16 - 1;
                self.0.feed(self.1, dbm + wobble);
                self.1 += 10;
            }
        }
    }

    fn quiet() -> Run {
        let mut r = Run(Bursts::new(), 1000);
        r.level(2000, -105);
        r
    }

    #[test]
    fn a_burst_is_timed_and_its_peak_kept() {
        let mut r = quiet();
        // the floor may read a dB or two under the mean: it falls faster than it rises
        assert!(r.0.list().is_empty() && r.0.floor().is_some_and(|f| (-107..=-104).contains(&f)), "{:?}", r.0.floor());
        r.level(300, -70);
        assert!(r.0.on());
        r.level(1000, -105);
        assert!(!r.0.on());
        let b = r.0.list()[0];
        assert!((280..=300).contains(&b.ms) && (-70..=-69).contains(&b.peak), "{b:?}");
        assert_eq!(r.0.count, 1);
    }

    #[test]
    fn repeats_join_and_separate_bursts_dont() {
        let mut r = quiet();
        for _ in 0..4 {
            r.level(60, -80);
            r.level(100, -105);
        }
        r.level(2000, -105);
        assert_eq!(r.0.count, 1, "a remote's four repeats are one burst");
        assert!((500..=700).contains(&r.0.list()[0].ms), "{:?}", r.0.list()[0]);
        r.level(60, -80);
        r.level(1000, -105);
        assert_eq!(r.0.count, 2);
    }

    #[test]
    fn a_steady_interval_is_found_and_an_uneven_one_isnt() {
        let mut r = quiet();
        for _ in 0..5 {
            r.level(120, -75);
            r.level(30_000, -105);
        }
        assert!(r.0.every_ms().is_some_and(|e| e.abs_diff(30_120) < 100), "{:?}", r.0.every_ms());
        r.level(120, -75);
        r.level(4_000, -105);
        r.level(120, -75);
        r.level(1_000, -105);
        assert_eq!(r.0.every_ms(), None);
    }

    #[test]
    fn noise_and_a_moving_floor_are_no_bursts() {
        let mut r = quiet();
        for k in 0..200 {
            r.level(200, -105 + (k / 20) as i16); // up 9 dB in 40 s
        }
        assert_eq!(r.0.count, 0);
        let mut s = 7u32;
        for _ in 0..60_000 {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            r.0.feed(r.1, -100 + (s >> 29) as i16 - 4);
            r.1 += 10;
        }
        assert_eq!(r.0.count, 0, "ten minutes of noise 8 dB wide");
    }

    #[test]
    fn a_carrier_that_stays_becomes_the_floor() {
        let mut r = quiet();
        r.level(120_000, -70);
        assert!(!r.0.on() && r.0.count == 1, "{:?}", r.0.floor());
        r.level(5_000, -105); // gone: the floor follows down at once
        r.level(200, -70);
        r.level(1_000, -105);
        assert_eq!(r.0.count, 2);
    }

    #[test]
    fn the_list_keeps_the_newest() {
        let mut r = quiet();
        for k in 0..40u32 {
            r.level(100, -80 + k as i16 / 4);
            r.level(1_000 + 400 * (k % 5), -105);
        }
        assert_eq!((r.0.list().len(), r.0.count), (KEEP, 40));
        assert!(r.0.list().windows(2).all(|w| w[0].at > w[1].at));
        assert!(size_of::<Bursts>() <= 320, "{}", size_of::<Bursts>());
    }
}
