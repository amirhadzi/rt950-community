//! 16 kHz FLEX 1600/2 receiver for calibrated discriminator PCM.
//! Searches continuous samples using the first synchronization word. The second
//! synchronization sequence refines timing and checks polarity within the current
//! frame. Each error-corrected word is selected by sample reliability alone, before checksums.
//! It is independent of the existing radio demodulator.

use crate::{code, decode, WORDS};

static PILOT: [u8; 15] = [0x78, 0xf3, 0x59, 0x39, 0x55, 0x55, 0x87, 0x0c, 0xa6, 0xc6, 0xae, 0xd8, 0x45, 0x12, 0x7b];
const HISTORY: usize = 2048;
const BAD: u32 = u32::MAX;

/// Input characteristics determined independently of the frames being decoded.
#[derive(Clone, Copy)]
pub struct Calibration {
    /// Oldest sample first. The input is signed 16-bit PCM sampled at 16 kHz.
    pub taps_q7: [i8; 33],
    /// DC correction added to the signed sum of the PCM and tap products.
    pub bias: i32,
    /// Samples per 1600-baud symbol, in Q16. Nominal is `10 << 16`.
    pub samples_per_symbol_q16: u32,
}

impl Calibration {
    pub const fn valid(&self) -> bool {
        self.samples_per_symbol_q16 >= 648_806 && self.samples_per_symbol_q16 <= 661_914
    }
}

/// A completed, checksum-qualified short-address alphanumeric page. The
/// protected words permit exact comparison without relying on display formatting.
pub struct Alpha<'a> {
    /// The raw 21-bit short-address word, before conversion to a capcode.
    pub address: u32,
    /// The raw 21-bit alphanumeric vector.
    pub vector: u32,
    /// All protected 21-bit message words, starting with the fragment header.
    pub body: &'a [u32],
}

/// The first-choice information words in one received frame, including erasures.
pub struct Frame<'a> {
    /// The cycle number, zero through fourteen.
    pub cycle: u8,
    /// The frame number in the cycle, zero through 127.
    pub number: u8,
    words: &'a [u32; WORDS],
}

impl Frame<'_> {
    /// Deliver whole alpha and numeric messages whose message words and checksum are valid.
    /// The checksum covers the entire message, including characters beyond the display buffer.
    /// The soft receiver does not deliver tone and short numeric vectors without a payload checksum.
    /// The returned parser summary counts pages before these whole-message filters.
    pub fn pages(&self, text: &mut [u8], mut emit: impl FnMut(&decode::Page<'_>)) -> decode::Summary {
        let at = decode::At { mode: crate::Mode::S1600L2, cycle: self.cycle, frame: self.number, phase: crate::Phase::A };
        let mut bad = 0u128;
        for (i, &word) in self.words.iter().enumerate() {
            if word == BAD {
                bad |= 1 << i;
            }
        }
        decode::phase_info(self.words, bad, 0, at, text, |page| {
            if page.checked == Some(true) && page.errors == 0 && page.fragment.is_none_or(|f| f.first() && !f.more) {
                emit(page);
            }
        })
    }

    /// Emit complete, single-fragment alpha pages. Invalid words, incomplete
    /// messages and checksum failures do not produce events.
    pub fn alpha_pages(&self, mut emit: impl FnMut(Alpha<'_>)) {
        let biw = self.words[0];
        if biw == BAD || biw == 0 || biw == code::INFO || !code::checked(biw) {
            return;
        }
        let address_start = 1 + ((biw >> 8) & 3) as usize;
        let vector_start = ((biw >> 10) & 63) as usize;
        for i in address_start..vector_start {
            let address = self.words[i];
            let j = vector_start + i - address_start;
            let Some(&v) = self.words.get(j) else { break };
            if decode::class(address) != decode::Class::Short || v == BAD || !code::checked(v) || (v >> 4) & 7 != 5 {
                continue;
            }
            let start = ((v >> 7) & 127) as usize;
            let len = ((v >> 14) & 127) as usize;
            let Some(body) = self.words.get(start..start + len) else { continue };
            if start <= j || len < 2 || body.contains(&BAD) || (body[0] >> 10) & 7 != 6 {
                continue;
            }
            let sum = body[1..].iter().copied().map(code::groups).sum::<u32>() + code::groups(body[0] & !1023);
            if (!sum & 1023) == (body[0] & 1023) {
                emit(Alpha { address, vector: v, body });
            }
        }
    }
}

/// One frame synchronization candidate, bounded to one symbol either side
/// of the first hit. The pilot itself occupies fewer than 1520 samples.
#[derive(Clone, Copy)]
struct Candidate {
    first: u64,
    last: u64,
}

struct Locked {
    start: u64,
    symbol: usize,
    fiw: u32,
    inverted: bool,
}

/// Fixed-size state. No sample block or future frame needs to be supplied.
pub struct Receiver {
    cal: Calibration,
    pcm: [i16; 33],
    write: usize,
    sample: u64,
    history: [i8; HISTORY],
    sync: [[u32; 3]; 5],
    // A partial sync prefix can resemble the opposite polarity before the true
    // sync arrives. Keep independent candidates so it cannot hide the real one.
    candidate: [Option<Candidate>; 2],
    lock: Option<Locked>,
    block: [[i16; 32]; 8],
    words: [u32; WORDS],
}

impl Receiver {
    /// All-zero storage for a radio decoder slot. No samples qualify until it is armed.
    pub const fn dormant() -> Self {
        Self {
            cal: Calibration { taps_q7: [0; 33], bias: 0, samples_per_symbol_q16: 0 },
            pcm: [0; 33],
            write: 0,
            sample: 0,
            history: [0; HISTORY],
            sync: [[0; 3]; 5],
            candidate: [None; 2],
            lock: None,
            block: [[0; 32]; 8],
            // Every lane is overwritten (including BAD for failed words) before a frame is returned.
            words: [0; WORDS],
        }
    }

    /// Accept a measured clock within one percent of nominal.
    pub const fn new(cal: Calibration) -> Option<Self> {
        if !cal.valid() { return None; }
        Some(Self { cal, ..Self::dormant() })
    }

    /// Arm in place, clearing any old samples. Keep the small coefficient copy separate
    /// from slot construction: a 3 kB initialized struct otherwise lands in mapped flash.
    #[inline(never)]
    pub fn arm(&mut self, cal: &Calibration) -> bool {
        if !cal.valid() { return false; }
        self.reset();
        self.cal = *cal;
        true
    }

    /// Discard synchronization state after a sample gap or retune.
    pub fn reset(&mut self) {
        self.pcm.fill(0);
        self.write = 0;
        self.sample = 0;
        self.history.fill(0);
        self.sync = [[0; 3]; 5];
        self.candidate = [None; 2];
        self.lock = None;
    }

    fn filter(&mut self, sample: i16) -> i8 {
        self.pcm[self.write] = sample;
        self.write += 1;
        if self.write == self.pcm.len() {
            self.write = 0;
        }
        let pcm = self.pcm[self.write..].iter().chain(&self.pcm[..self.write]);
        // 33 signed int8 coefficients times signed 16-bit PCM fit in i32.
        let sum: i32 = pcm.zip(&self.cal.taps_q7).map(|(&x, &w)| x as i32 * w as i32).sum();
        (sum.saturating_add(self.cal.bias).saturating_add(32768) >> 16).clamp(-127, 127) as i8
    }

    fn offset_q8(&self, symbol: usize) -> u32 {
        (symbol as u32 * self.cal.samples_per_symbol_q16 + 128) >> 8
    }

    fn interpolate(&self, start: u64, symbol: usize, inverted: bool) -> i16 {
        let q = self.offset_q8(symbol);
        let i = (start + u64::from(q >> 8)) as usize & (HISTORY - 1);
        let a = self.history[i] as i32;
        let b = self.history[(i + 1) & (HISTORY - 1)] as i32;
        let soft = (a * 256 + (b - a) * (q & 255) as i32) as i16;
        // Filtering bounds the samples to +/-127, so the interpolated value can
        // always be negated. Normalize before pilot scoring and BCH decoding.
        if inverted { -soft } else { soft }
    }

    fn search(&mut self, now: u64, value: i8) {
        if now & 1 != 0 {
            return;
        }
        let reg = &mut self.sync[((now / 2) % 5) as usize];
        reg[0] = (reg[0] << 1) | (reg[1] >> 31);
        reg[1] = (reg[1] << 1) | (reg[2] >> 31);
        reg[2] = (reg[2] << 1) | u32::from(value > 0);
        let errors = ((reg[0] ^ 0x78f3) & 0xffff).count_ones()
            + (reg[1] ^ 0x5939_5555).count_ones()
            + (reg[2] ^ 0x870c_a6c6).count_ones();
        // Last bit of the 80-bit word is 79 nominal symbol periods after the first.
        let inverted = errors > 40;
        if now < 795 || errors.min(80 - errors) > 12 {
            return;
        }
        let start = now - 790;
        let candidate = &mut self.candidate[usize::from(inverted)];
        match candidate {
            None => *candidate = Some(Candidate { first: start, last: start }),
            Some(c) if start <= c.first + 20 => c.last = start,
            _ => {}
        }
    }

    fn refine(&self, c: Candidate, inverted: bool) -> Option<Locked> {
        let mut best_score = 0;
        let mut best = None;
        for start in c.first - 4..=c.last + 4 {
            let mut sum = 0i64;
            let mut energy = 0i64;
            let mut target_sum = 0i64;
            let mut dot = 0i64;
            let mut errors = 0;
            for k in 0..120 {
                // The 32 data-dependent frame information bits sit between the two pilots.
                let s = self.interpolate(start, if k < 80 { k } else { k + 32 }, inverted);
                let v = i64::from(s >> 4);
                let one = (PILOT[k / 8] >> (7 - k % 8)) & 1 != 0;
                let sign = if one { 1 } else { -1 };
                sum += v;
                energy += v * v;
                dot += sign * v;
                target_sum += sign;
                errors += usize::from((s > 0) != one);
            }
            let cov = 120 * dot - sum * target_sum;
            let var = 120 * energy - sum * sum;
            if cov <= 0 || var == 0 {
                continue;
            }
            // Squared, mean-centered normalized correlation. The common
            // 120^2-target_sum^2 denominator is constant across candidates.
            let score = cov * cov / var;
            if score > best_score {
                best_score = score;
                // At least 0.52 correlation, with no more than 18 wrong hard decisions.
                let qualified = errors <= 18 && score * 10_000 >= (120 * 120 - target_sum * target_sum) * 2704;
                best = qualified.then_some(start);
            }
        }
        let start = best?;
        let mut soft = [0; 32];
        for (i, s) in soft.iter_mut().enumerate() {
            *s = self.interpolate(start, 80 + i, inverted);
        }
        let fiw = code::correct_soft::<3>(&soft)?.info;
        if !code::checked(fiw) || ((fiw >> 4) & 15) == 15 {
            return None;
        }
        Some(Locked { start, symbol: 152, fiw, inverted })
    }

    /// Supply one consecutive signed sample. A frame is returned after its last
    /// data symbol. Its borrow ends before the next sample is supplied.
    pub fn push(&mut self, sample: i16) -> Option<Frame<'_>> {
        let now = self.sample;
        self.sample += 1;
        let filtered = self.filter(sample);
        self.history[now as usize & (HISTORY - 1)] = filtered;
        if self.lock.is_none() {
            self.search(now, filtered);
            for inverted in [false, true] {
                let index = usize::from(inverted);
                let Some(c) = self.candidate[index] else { continue };
                if now >= c.last + 5 + u64::from(self.offset_q8(151) >> 8) {
                    self.candidate[index] = None;
                    if let Some(lock) = self.refine(c, inverted) {
                        self.lock = Some(lock);
                        self.candidate = [None; 2];
                        break;
                    }
                }
            }
        }
        let lock = self.lock.as_ref()?;
        let (start, symbol, fiw, inverted) = (lock.start, lock.symbol, lock.fiw, lock.inverted);
        if now <= start + u64::from(self.offset_q8(symbol) >> 8) {
            return None;
        }
        let data = symbol - 152;
        self.block[data % 8][(data / 8) % 32] = self.interpolate(start, symbol, inverted);
        // The eight lanes finish on eight different symbols. Spread correction
        // of those eight words over their arrival times.
        if data % 256 >= 248 {
            let base = (data / 256) * 8;
            let lane = data % 8;
            self.words[base + lane] = code::correct_soft::<3>(&self.block[lane]).map_or(BAD, |w| w.info);
        }
        if data + 1 == WORDS * 32 {
            self.lock = None;
            self.sync = [[0; 3]; 5];
            return Some(Frame { cycle: ((fiw >> 4) & 15) as u8, number: ((fiw >> 8) & 127) as u8, words: &self.words });
        }
        self.lock.as_mut()?.symbol += 1;
        None
    }
}
