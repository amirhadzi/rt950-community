//! Morse in receive audio (a repeater's or a beacon's ident on FM): a personal build's decoder (`hacker`).
//!
//! 24 kHz samples in 10 ms blocks through eight tone filters (500 to 1200 Hz, 100 Hz apart). The clearest tone's level
//! is sliced between its recent highest and lowest into marks and spaces, kept until the sender has been quiet for
//! [`QUIET`] blocks or the store is full, then read in one go: the marks fall into two groups about three to one
//! (dots and dashes), which gives the speed. Reading whole overs rather than letters as they come costs a second's
//! wait and gets the first letters of a short ident right. Integers only, about 400 bytes, nothing allocated.

/// Samples a block: 10 ms at 24 kHz.
pub const BLOCK: usize = 240;
const TONES: usize = 8;
/// 2 cos(2 pi f / 24000) in Q14, for 500, 600 ... 1200 Hz (a whole number of cycles in two blocks or one).
static COEF: [i32; TONES] = [32488, 32365, 32219, 32052, 31863, 31651, 31419, 31164];
/// Marks and spaces kept (each in 10 ms blocks).
const RUNS: usize = 160;
/// The over is read once the key has been up this long (blocks).
const QUIET: u16 = 90;
/// The fewest marks worth reading: three short letters.
const MIN_MARKS: usize = 6;
/// The longest text of one over.
pub const TEXT: usize = 32;

/// One over as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Over {
    pub text: [u8; TEXT],
    pub len: u8,
    /// Words a minute and the tone's frequency, Hz.
    pub wpm: u8,
    pub hz: u16,
}

impl Over {
    pub fn text(&self) -> &[u8] {
        &self.text[..self.len as usize]
    }
}

pub struct Morse {
    s: [(i32, i32); TONES],
    n: u16,
    /// Each tone's recent highest and lowest levels.
    peak: [u32; TONES],
    floor: [u32; TONES],
    tone: u8,
    hi: u32,
    lo: u32,
    key: bool,
    /// How long the key has been as it is, and how long it has looked otherwise (blocks).
    run: u16,
    other: u8,
    runs: [u8; RUNS],
    used: u16,
}

impl Default for Morse {
    fn default() -> Self {
        Self::new()
    }
}

impl Morse {
    pub const fn new() -> Self {
        Morse { s: [(0, 0); TONES], n: 0, peak: [0; TONES], floor: [0; TONES], tone: 0, hi: 0, lo: 0, key: false, run: 0, other: 0, runs: [0; RUNS], used: 0 }
    }

    /// The tone being followed, Hz, and whether it is on now.
    pub fn tone(&self) -> (u16, bool) {
        (500 + 100 * self.tone as u16, self.key)
    }

    /// Samples (24 kHz, 12-bit); each over read goes to `out`.
    pub fn feed(&mut self, x: &[i16], mut out: impl FnMut(&Over)) {
        for &v in x {
            let v = v as i32 >> 1;
            for (s, &c) in self.s.iter_mut().zip(&COEF) {
                let t = v + ((s.0 as i64 * c as i64) >> 14) as i32 - s.1;
                *s = (t, s.0);
            }
            self.n += 1;
            if self.n as usize == BLOCK {
                self.n = 0;
                self.block(&mut out);
            }
        }
    }

    fn block(&mut self, out: &mut impl FnMut(&Over)) {
        let mut amp = [0u32; TONES];
        for ((a, s), &c) in amp.iter_mut().zip(self.s.iter_mut()).zip(&COEF) {
            let (p, q) = (s.0 as i64, s.1 as i64);
            let e = p * p + q * q - ((p * q * c as i64) >> 14);
            *a = root(e.max(0) as u64);
            *s = (0, 0);
        }
        for ((p, f), &a) in self.peak.iter_mut().zip(self.floor.iter_mut()).zip(&amp) {
            *p = if a > *p { *p + (a - *p) / 2 } else { *p - *p / 128 };
            *f = match *f {
                0 => a,
                v if a < v => v - (v - a) / 8,
                v => v + ((a - v) / 256).max(1),
            };
        }
        // Another tone is followed only between overs: at once when it stands out of its own floor and over the rest,
        // so the first mark of an ident is whole.
        if self.used == 0 && !self.key {
            let best = (0..TONES).max_by_key(|&k| amp[k]).unwrap_or(0);
            if best != self.tone as usize && amp[best] > 4 * self.floor[best] && amp[best] > amp[self.tone as usize] / 4 * 5 {
                (self.tone, self.hi, self.lo) = (best as u8, amp[best], self.floor[best]);
            }
        }
        let a = amp[self.tone as usize];
        // the rest of the band while this block lasted: noise and voices are as strong beside the tone as in it
        let near = amp.iter().enumerate().filter(|&(k, _)| k.abs_diff(self.tone as usize) > 1).map(|(_, &v)| v).max().unwrap_or(0);
        self.hi = if a > self.hi { self.hi + (a - self.hi) / 2 } else { self.hi - self.hi / 512 };
        self.lo = if a < self.lo { self.lo - (self.lo - a) / 8 } else { self.lo + (a - self.lo) / 256 };
        let mid = self.lo + (self.hi - self.lo.min(self.hi)) / if self.key { 3 } else { 2 };
        let on = a > mid && a > near + near / 2 && self.hi > 2 * self.lo;
        self.run = self.run.saturating_add(1);
        if on == self.key {
            self.other = 0;
        } else {
            self.other += 1;
            if self.other >= 2 {
                // it changed two blocks ago
                let was = self.run - 2;
                self.keep(was);
                (self.key, self.run, self.other) = (on, 2, 0);
            }
        }
        if self.used > 0 && (!self.key && self.run >= QUIET || self.used as usize >= RUNS - 1) {
            if let Some(o) = self.read() {
                out(&o);
            }
            self.used = 0;
        }
    }

    /// A mark or a space that ended after `len` blocks (marks at even places).
    fn keep(&mut self, len: u16) {
        if self.used == 0 && !self.key {
            return; // the silence before the first mark
        }
        if (self.used as usize) < RUNS {
            self.runs[self.used as usize] = len.min(255) as u8;
            self.used += 1;
        }
    }

    fn read(&self) -> Option<Over> {
        let runs = &self.runs[..self.used as usize];
        let mut m = [0u8; RUNS / 2];
        let mut n = 0;
        for &r in runs.iter().step_by(2).take(RUNS / 2) {
            m[n] = r;
            n += 1;
        }
        if n < MIN_MARKS {
            return None;
        }
        let m = &mut m[..n];
        m.sort_unstable();
        // Dots below the split, dashes from it: the split that leaves each group closest to its own mean.
        let mut best: Option<(u32, u32)> = None; // (spread, dot in 1/16 block)
        for c in 1..n {
            let mean = |g: &[u8]| g.iter().map(|&v| v as u32 * 16).sum::<u32>() / g.len() as u32;
            let (d, l) = (mean(&m[..c]), mean(&m[c..]));
            if d == 0 || l < 2 * d || l > 5 * d {
                continue;
            }
            let spread = |g: &[u8], x: u32| g.iter().map(|&v| (v as u32 * 16).abs_diff(x)).sum::<u32>() * 256 / x;
            let e = (spread(&m[..c], d) + spread(&m[c..], l)) / n as u32;
            if best.is_none_or(|b| e < b.0) {
                best = Some((e, (d + l / 3) / 2));
            }
        }
        let (spread, dot) = best?;
        // within 30 % of their means on average, and 8 to 40 words a minute (a dot of 15 to 3 blocks)
        // (the range by one comparison: RangeInclusive's own reads a constant from the slow flash)
        if spread > 77 || dot.wrapping_sub(16 * 3) > 16 * 12 {
            return None;
        }
        let mut o = Over { text: [b' '; TEXT], len: 0, wpm: (1200 * 16 / 10 / dot) as u8, hz: 500 + 100 * self.tone as u16 };
        let (mut code, mut bad, mut good) = (1u8, 0, 0);
        let mut put = |code: &mut u8, o: &mut Over| {
            if *code > 1 {
                let ch = letter(*code);
                if ch == b'_' { bad += 1 } else { good += 1 }
                if (o.len as usize) < TEXT {
                    o.text[o.len as usize] = ch;
                    o.len += 1;
                }
            }
            *code = 1;
        };
        for (i, &r) in runs.iter().enumerate() {
            let t = r as u32 * 16;
            if i % 2 == 0 {
                code = if code >= 64 { 255 } else { code << 1 | (t >= 2 * dot) as u8 };
            } else if t >= 2 * dot {
                put(&mut code, &mut o);
                if t >= 5 * dot && (o.len as usize) < TEXT && o.len > 0 {
                    o.text[o.len as usize] = b' ';
                    o.len += 1;
                }
            }
        }
        put(&mut code, &mut o);
        while o.len > 0 && o.text[o.len as usize - 1] == b' ' {
            o.len -= 1;
        }
        (good >= 3 && bad * 4 <= good).then_some(o)
    }
}

/// The integer square root, bit by bit: core's reads a table, which would sit in the slow flash the DSP task keeps off.
fn root(v: u64) -> u32 {
    let (mut r, mut left, mut b) = (0u64, v, 1u64 << 40);
    while b > v {
        b >>= 2;
    }
    while b != 0 {
        if left >= r + b {
            left -= r + b;
            r = (r >> 1) + b;
        } else {
            r >>= 1;
        }
        b >>= 2;
    }
    r as u32
}

/// The letters by code, a named `static` so it stays in the fast flash (tools/slowcheck.py).
static LETTERS: [u8; 64] = *b"__ETIANMSURWDKGOHVF_L_PJBXCYZQ__54_3___2__+____16=/_____7___8_90";

/// The letter for a code: a 1, then 0 for a dot and 1 for a dash; `_` for none.
fn letter(code: u8) -> u8 {
    LETTERS.get(code as usize).copied().unwrap_or(if code == 0b1001100 { b'?' } else { b'_' })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{string::String, vec::Vec};

    const CODES: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/";

    fn symbols(c: char) -> String {
        for code in 2..64u8 {
            if letter(code) == c as u8 {
                let bits = 7 - code.leading_zeros();
                return (0..bits).rev().map(|b| if code >> b & 1 == 1 { '-' } else { '.' }).collect();
            }
        }
        panic!("{c}")
    }

    struct Rng(u32);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 as f64 / u32::MAX as f64
        }
        /// About normal, deviation 1.
        fn normal(&mut self) -> f64 {
            (0..12).map(|_| self.next()).sum::<f64>() - 6.0
        }
    }

    /// `text` keyed at `wpm` on a tone of `hz` at `amp`, in noise of `noise`, a second of noise round it.
    fn send(text: &str, wpm: f64, hz: f64, amp: f64, noise: f64) -> Vec<i16> {
        let unit = (1.2 / wpm * 24000.0) as usize;
        let mut key = std::vec![false; 24000];
        for c in text.chars() {
            if c == ' ' {
                key.resize(key.len() + 4 * unit, false);
                continue;
            }
            for s in symbols(c).chars() {
                key.resize(key.len() + if s == '.' { unit } else { 3 * unit }, true);
                key.resize(key.len() + unit, false);
            }
            key.resize(key.len() + 2 * unit, false);
        }
        key.resize(key.len() + 36000, false);
        let mut r = Rng(0x1234_5678);
        key.iter().enumerate().map(|(i, &k)| (if k { amp * (i as f64 * hz * core::f64::consts::TAU / 24000.0).sin() } else { 0.0 } + noise * r.normal()) as i16).collect()
    }

    fn read(x: &[i16]) -> Vec<String> {
        let (mut m, mut v) = (Morse::new(), Vec::new());
        for c in x.chunks(152) {
            m.feed(c, |o| v.push(String::from_utf8(o.text().to_vec()).unwrap()));
        }
        v
    }

    #[test]
    fn every_letter_has_its_code() {
        for (c, s) in [('A', ".-"), ('Q', "--.-"), ('Z', "--.."), ('0', "-----"), ('5', "....."), ('1', ".----"), ('9', "----."), ('/', "-..-.")] {
            assert_eq!(symbols(c), s);
        }
        assert!(CODES.chars().all(|c| !symbols(c).is_empty()));
    }

    /// Recordings off the air (24 kHz, 16-bit, named in MORSE_RAW): what each reads as.
    #[test]
    #[ignore]
    fn off_the_air() {
        for p in std::env::var("MORSE_RAW").unwrap().split(',') {
            let b = std::fs::read(p).unwrap();
            let x: Vec<i16> = b.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
            let mut m = Morse::new();
            for (i, c) in x.chunks(152).enumerate() {
                m.feed(c, |o| std::println!("{p} at {:.1} s: {:?} {} wpm {} Hz", (i * 152) as f64 / 24000.0, core::str::from_utf8(o.text()), o.wpm, o.hz));
            }
            std::println!("{p}: {} s", x.len() / 24000);
        }
    }

    #[test]
    fn roots() {
        for v in (0..5000u64).chain([1 << 31, (1 << 32) - 1, 1 << 32, 60_397_977_600, (1 << 41) + 12_345]) {
            assert_eq!(root(v) as u64, v.isqrt(), "{v}");
        }
    }

    #[test]
    fn idents_at_every_speed_and_tone() {
        for wpm in [10.0, 12.0, 16.0, 20.0, 25.0] {
            for hz in [520.0, 700.0, 880.0, 1000.0, 1180.0] {
                let got = read(&send("GB3XX GB3XX", wpm, hz, 500.0, 20.0));
                assert_eq!(got, ["GB3XX GB3XX"], "{wpm} wpm, {hz} Hz");
            }
        }
    }

    #[test]
    fn slot_setup_after_other_claims_decodes_a_fresh_over() {
        use crate::decoders::{Claim, Decoder, Found};
        let audio = send("GB3XX GB3XX", 20.0, 700.0, 500.0, 20.0);
        let mut slot = Decoder::Off;
        for previous in [Claim::Acars, Claim::Morse, Claim::None] {
            slot.set(previous, crate::msg::DecoderKind::Off);
            slot.push(&audio[..26_000], |_| {}); // leave a partial prior tone
            slot.set(Claim::Morse, crate::msg::DecoderKind::Off);
            assert_eq!(slot.claim(), Claim::Morse);
            assert_eq!(slot.tone(), Some((500, false)), "fresh acquisition after {previous:?}");
            let mut got = Vec::new();
            for block in audio.chunks(152) {
                slot.push(block, |event| if let Found::Over(over) = event { got.push(over.text().to_vec()); });
            }
            assert_eq!(got, [b"GB3XX GB3XX".to_vec()], "after {previous:?}");
        }
    }

    /// A tone as strong as noise of its own level (about 0 dB in the whole band) still reads.
    #[test]
    fn in_noise() {
        let mut right = 0;
        for hz in [700.0, 800.0, 1000.0, 1100.0] {
            right += read(&send("DE N0ABC/A", 15.0, hz, 400.0, 280.0)).iter().any(|s| s == "DE N0ABC/A") as u32;
        }
        assert!(right >= 3, "{right} of 4");
    }

    /// Ten minutes of noise and of a voice-like sound say nothing.
    #[test]
    fn nothing_from_noise_or_a_voice() {
        let mut r = Rng(99);
        let x: Vec<i16> = (0..24000 * 300).map(|_| (800.0 * r.normal()) as i16).collect();
        assert!(read(&x).is_empty(), "{:?}", read(&x));
        let mut ph = [0f64; 10];
        let x: Vec<i16> = (0..24000 * 300)
            .map(|i| {
                let t = i as f64 / 24000.0;
                let f = 120.0 + 35.0 * (t * 4.1).sin() + 15.0 * (t * 0.9).sin();
                let env = ((t * 23.0).sin() + 0.3).max(0.0) * ((t * 2.3).sin() + 0.8).max(0.0);
                let mut v = 0.0;
                for (k, p) in ph.iter_mut().enumerate() {
                    *p += f * (k + 1) as f64 * core::f64::consts::TAU / 24000.0;
                    v += p.sin() / (1.0 + k as f64 * 0.3);
                }
                (v * env * 250.0 + 15.0 * r.normal()) as i16
            })
            .collect();
        assert!(read(&x).is_empty(), "{:?}", read(&x));
    }

    /// A steady tone (a test call, a tail) is no Morse; nor is one long over more than the store holds a crash.
    #[test]
    fn a_steady_tone_and_a_long_over() {
        let x: Vec<i16> = (0..24000 * 8).map(|i| (500.0 * (i as f64 * 1000.0 * core::f64::consts::TAU / 24000.0).sin()) as i16).collect();
        assert!(read(&x).is_empty());
        let long = read(&send("CQ CQ CQ DE GB3XX GB3XX GB3XX TEST TEST TEST TEST 12345 67890", 20.0, 900.0, 500.0, 20.0));
        assert!(long.len() >= 2 && long[0].starts_with("CQ CQ CQ DE GB3XX"), "{long:?}");
    }

    #[test]
    fn ram() {
        assert!(size_of::<Morse>() <= 320, "{}", size_of::<Morse>());
    }
}
