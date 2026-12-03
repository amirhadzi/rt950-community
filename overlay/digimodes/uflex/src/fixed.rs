//! Additional FLEX 1600/2 acquisition from 24 kHz, DC-removed receiver audio.
//! Five symbol phases span the 15 samples of one symbol. Each integrates eight
//! samples. The phase with the fewest errors in the checked header is used
//! through that frame. Payload checks are shared with the ordinary receiver.

use crate::{Event, FrameInfo, Mode, Receiver, SYNC_MARKER};

struct Candidate {
    phase: u8,
    errors: u8,
    info: FrameInfo,
}

/// Fixed-clock alternative to the transition PLL for a 24 kHz front end.
pub struct Fixed1600<const N: usize> {
    rx: Receiver<1, N, true>,
    samples: [i16; 8],
    sum: i32,
    index: u8,
    tick: u8,
    windows: [[u32; 4]; 5],
    phase: u8,
    settle: u8,
    best: Option<Candidate>,
}

impl<const N: usize> Fixed1600<N> {
    pub const fn new() -> Self {
        Self { rx: Receiver::new(), samples: [0; 8], sum: 0, index: 0, tick: 0,
            windows: [[0; 4]; 5], phase: 0, settle: 0, best: None }
    }

    pub fn locked(&self) -> bool { self.rx.locked() }

    /// A competing receiver claimed the frame. Restart the raw search after it finishes.
    pub fn reset(&mut self) {
        self.rx.reset();
        self.best = None;
        self.settle = 0;
        self.windows = [[0; 4]; 5];
    }

    pub fn push(&mut self, sample: i16, mut found: impl FnMut(Event)) {
        let i = usize::from(self.index);
        self.sum += i32::from(sample) - i32::from(self.samples[i]);
        self.samples[i] = sample;
        self.index = (self.index + 1) & 7;
        let tick = self.tick;
        self.tick = if tick == 14 { 0 } else { tick + 1 };
        if self.settle > 0 {
            self.settle -= 1;
            if self.settle == 0 {
                if let Some(best) = self.best.take() {
                    self.phase = best.phase;
                    self.rx.begin(best.info, &mut found);
                }
            }
        }
        if self.rx.locked() {
            if tick == self.phase {
                self.rx.push(if self.sum > 0 { 3 } else { 0 }, &mut found);
                if !self.rx.locked() { self.windows = [[0; 4]; 5]; }
            }
            return;
        }
        if tick % 3 != 0 { return; }
        let w = &mut self.windows[usize::from(tick / 3)];
        w[3] = w[3] << 1 | w[2] >> 31;
        w[2] = w[2] << 1 | w[1] >> 31;
        w[1] = w[1] << 1 | w[0] >> 31;
        w[0] = w[0] << 1 | u32::from(self.sum > 0);
        if let Some(candidate) = header(w, tick) {
            if self.best.is_none() { self.settle = 15; }
            if self.best.as_ref().is_none_or(|b| candidate.errors < b.errors) {
                self.best = Some(candidate);
            }
        }
    }
}

impl<const N: usize> Default for Fixed1600<N> {
    fn default() -> Self { Self::new() }
}

fn header(w: &[u32; 4], phase: u8) -> Option<Candidate> {
    let marker = (w[2] ^ SYNC_MARKER).count_ones();
    if marker > 3 && marker < 29 { return None; }
    let inverted = marker >= 29;
    let mask = if inverted { u32::MAX } else { 0 };
    let pat = (w[3] ^ mask) as u16;
    let complement = (w[1] ^ mask) >> 16;
    let errors = (pat ^ 0x78f3).count_ones() + (complement ^ 0x870c).count_ones();
    let tail = ((w[1] ^ mask) as u16 ^ 0xa6c6).count_ones();
    if errors > 4 || tail > 3 { return None; }
    let info = FrameInfo::from_word(Mode::S1600L2, inverted, (w[0] ^ mask).reverse_bits())?;
    let errors = marker.min(32 - marker) + errors + tail + u32::from(info.corrected);
    Some(Candidate { phase, errors: errors as u8, info })
}
