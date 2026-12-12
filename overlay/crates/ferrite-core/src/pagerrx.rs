//! POCSAG through the BK4829's own FSK modem (DEC-4, DEC-23, decision 453): the modem finds the sync codeword and
//! hands over each batch's 64 bytes as 32 FIFO words; this turns them into codewords and pages. Pure, so the host
//! tests run it; the Radio task feeds it ([`PagerRx::sync`], [`PagerRx::word`], [`PagerRx::end`]).

use crate::decoders::Page;
use upocsag::decode::Decoder;

/// Corrected codewords remain usable. An erased body cannot stand in for an addressed tone,
/// and uncorrectable interior data must not become numeric or alphanumeric text in Pages.
fn deliver(m: &upocsag::Message, found: &mut impl FnMut(Page)) {
    if m.errors == 0 && (m.tone_only || m.bits() != 0) {
        found(Page::from(m));
    }
}

#[cfg(any(feature = "bench", test))]
pub mod fixture;
#[cfg(any(feature = "bench", test))]
pub mod audio_fixture;

/// A batch after its sync codeword: 16 codewords of 4 bytes.
pub const BATCH_BYTES: u16 = 64;
/// The modem's frame: the first batch, then 29 more each behind its own sync codeword (the modem doesn't find a
/// sync with no preamble before it quickly enough after a frame ends, bench Nov 24, 2026). The longest the modem
/// takes (2048 bytes); [`PagerRx`] stops at the first missing sync, where the transmission ended.
pub const FRAME_BYTES: u16 = BATCH_BYTES + 29 * (BATCH_BYTES + 4);
/// A sync codeword with more bits wrong than this isn't one.
const SYNC_ERRS: u32 = 4;
/// The sync codeword, as the modem's four sync bytes (byte 0 first on the air).
pub const SYNC_BYTES: [u8; 4] = [0x7C, 0xD2, 0x15, 0xD8];
/// The speeds 0 4 2 5 offers (DEC-23): the chip's FSK 1.2K and 2.4K. 512 is not a mode of the modem, and ham
/// paging (DAPNET) is 1200.
pub const BAUDS: [u16; 2] = [1200, 2400];
/// FLEX 1600/2 on the slot C demodulated audio path.
pub const FLEX: u16 = 1600;

mod coupling;
pub use coupling::Coupling;

/// Whether a captured half belongs to one uninterrupted pager receive session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioBlock {
    /// No matching receiver owns the audio path.
    Wait,
    /// The first half after starting, changing source, or losing a DMA half is unsafe.
    Restart,
    Feed,
}

/// Keep discontinuous samples out of the modem, including a leave-and-return to the same
/// frequency between DMA interrupts. `late` is the capture's monotonic overrun counter.
pub fn audio_block(previous: &mut Option<(u32, u32)>, routed: bool, generation: u32, late: u32) -> AudioBlock {
    if !routed {
        *previous = None;
        AudioBlock::Wait
    } else if previous.replace((generation, late)) == Some((generation, late)) {
        AudioBlock::Feed
    } else {
        AudioBlock::Restart
    }
}

/// Receive diagnostics since boot. Counts, never payloads; absent from ordinary user builds.
#[cfg(feature = "bench")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health {
    /// Halves actually handed to the pager modem.
    pub blocks: u32,
    /// Halves skipped because the matching audio route was absent or changed.
    pub skipped: u32,
    /// Restarts before accepting a fresh uninterrupted stream.
    pub restarts: u32,
    /// All ADC overruns since boot, including other audio modes.
    pub adc_late: u32,
    /// In-progress hardware FIFO frames discarded on interruption.
    pub fifo_interrupts: u32,
}

/// One batch's words in, codewords to the decoder, pages out.
pub struct PagerRx {
    dec: Decoder<{ crate::decoders::POCSAG_BYTES }>,
    half: Option<u16>,
    /// Only the first batch needs buffering: the chip stripped its sync, so its polarity is unknown.
    batch: [u32; 16],
    n: u8,
    /// Words of the sync codeword between batches still to come (2, 1), the first's, and whether the frame has
    /// ended (no sync where one belongs: the rest of the frame is noise).
    sync_left: u8,
    sync_hi: u16,
    over: bool,
    /// Polarity of the most recent sync word actually seen in the FIFO.
    neg: Option<bool>,
}

impl Default for PagerRx {
    fn default() -> Self {
        Self::new(1200)
    }
}

impl PagerRx {
    pub const fn new(baud: u16) -> Self {
        let mut dec = Decoder::new();
        dec.baud = baud;
        PagerRx { dec, half: None, batch: [0; 16], n: 0, sync_left: 0, sync_hi: 0, over: false, neg: None }
    }

    pub fn baud(&self) -> u16 {
        self.dec.baud
    }

    /// Reception stopped before its natural end. Preserve only pages already terminated
    /// by an address or idle word; never finalize the unfinished message as received text.
    /// Ignore orphan words until the next hardware sync establishes a fresh transmission.
    pub fn interrupt(&mut self, mut found: impl FnMut(Page)) {
        self.flush_first(None, &mut found);
        self.dec.discard();
        (self.half, self.sync_left, self.over, self.neg) = (None, 0, true, None);
    }

    /// A fresh hardware lock starts a transmission. Deliver any complete pages in the previous
    /// partial batch, but never carry its unfinished message or inferred polarity across the gap.
    pub fn sync(&mut self, mut found: impl FnMut(Page)) {
        self.flush_first(None, &mut found);
        self.dec.discard();
        self.dec.sync();
        (self.half, self.sync_left, self.over, self.neg) = (None, 0, false, None);
    }

    /// The next FIFO word as the modem gives it: the first byte off the air in its low half (bench, Nov 24, 2026:
    /// the idle codeword 7A 89 C1 97 came as 0x897A, 0x97C1), so a codeword is two words, each byte-swapped.
    pub fn word(&mut self, w: u16, mut found: impl FnMut(Page)) {
        if self.over {
            return;
        }
        if self.sync_left > 0 {
            // the sync codeword between two batches, either way up
            self.sync_left -= 1;
            if self.sync_left == 1 {
                self.sync_hi = w;
                return;
            }
            let cw = (self.sync_hi.swap_bytes() as u32) << 16 | w.swap_bytes() as u32;
            let errors = (cw ^ upocsag::SYNC).count_ones();
            if errors.min(32 - errors) > SYNC_ERRS {
                self.flush_first(None, &mut found);
                self.over = true; // the transmission ended: what follows is noise
                self.dec.end(|m| deliver(m, &mut found));
            } else {
                let neg = errors > 16;
                self.flush_first(Some(neg), &mut found);
                if self.neg.is_some_and(|previous| previous != neg) {
                    self.dec.discard(); // a polarity change cannot continue the same transmitted message
                }
                self.neg = Some(neg);
                self.dec.sync();
            }
            return;
        }
        let Some(hi) = self.half.take() else {
            self.half = Some(w);
            return;
        };
        let cw = (hi.swap_bytes() as u32) << 16 | w.swap_bytes() as u32;
        if let Some(neg) = self.neg {
            // Deliver pages as each codeword arrives instead of bursting a whole batch into the UI channel.
            self.decode_word(cw, neg, &mut found);
        } else {
            self.batch[self.n as usize] = cw;
        }
        self.n += 1;
        if self.n as usize == self.batch.len() {
            self.sync_left = 2;
        }
    }

    /// A following sync supplies the polarity even for a busy first batch containing no idles.
    /// For a stand-alone batch the best available indication remains its idle codewords.
    fn flush_first(&mut self, sync_neg: Option<bool>, found: &mut impl FnMut(Page)) {
        if self.neg.is_none() && self.n != 0 {
            let neg = sync_neg.unwrap_or_else(|| {
                let words = &self.batch[..self.n as usize];
                let idle = |cw: u32| upocsag::bch::correct(cw).is_some_and(|(c, _)| c == upocsag::IDLE);
                words.iter().filter(|&&c| idle(!c)).count() > words.iter().filter(|&&c| idle(c)).count()
            });
            for i in 0..self.n as usize {
                self.decode_word(self.batch[i], neg, found);
            }
        }
        self.n = 0;
    }

    fn decode_word(&mut self, cw: u32, neg: bool, found: &mut impl FnMut(Page)) {
        let cw = if neg { !cw } else { cw };
        // A stalled FIFO reads as all zeros or ones. Do not manufacture a page for address zero.
        let cw = if cw == 0 || cw == u32::MAX { upocsag::IDLE } else { cw };
        self.dec.word(cw, |m| deliver(m, found));
    }

    /// The frame ran past the transmission's end: no sync codeword where the next batch's belongs.
    pub fn over(&self) -> bool {
        self.over
    }

    /// The transmission ended (no sync for a batch's time): the page in progress, if any.
    pub fn end(&mut self, mut found: impl FnMut(Page)) {
        self.flush_first(None, &mut found);
        self.half = None;
        self.dec.end(|m| deliver(m, &mut found));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn audio_continuity_restarts_after_route_changes_and_capture_loss() {
        use AudioBlock::*;
        let mut previous = None;
        assert_eq!(audio_block(&mut previous, false, 0, 0), Wait);
        assert_eq!(audio_block(&mut previous, true, 1, 0), Restart);
        assert_eq!(audio_block(&mut previous, true, 1, 0), Feed);
        assert_eq!(audio_block(&mut previous, true, 1, 2), Restart, "two lost halves");
        assert_eq!(audio_block(&mut previous, true, 1, 2), Feed);
        assert_eq!(audio_block(&mut previous, true, 3, 2), Restart, "left and returned between halves");
        assert_eq!(audio_block(&mut previous, false, 4, 2), Wait);
        assert_eq!(audio_block(&mut previous, true, 4, 2), Restart);
        assert_eq!(audio_block(&mut previous, true, u32::MAX, u32::MAX), Restart);
        assert_eq!(audio_block(&mut previous, true, 0, 0), Restart, "counter rollover");
        assert_eq!(audio_block(&mut previous, true, 0, 0), Feed);
    }

    /// The words a modem would hand over for `codewords` (after the preamble), batch by batch at each sync; `inv`
    /// flips every bit, as a sender of the other polarity.
    fn run(codewords: &[u32], inv: bool, baud: u16) -> Vec<Page> {
        let mut rx = PagerRx::new(baud);
        let mut out = Vec::new();
        let mut first = true;
        // the modem: its sync at the first sync codeword, then the rest of the frame as words, syncs included,
        // and noise after the transmission
        let noise = [0x1234_5678u32, 0x9ABC_DEF0, 0x0F0F_0F0F, 0xDEAD_BEEF];
        for &cw in codewords.iter().chain(noise.iter().cycle().take(40)) {
            if cw == upocsag::SYNC && first {
                first = false;
                rx.sync(|p| out.push(p));
                continue;
            }
            let cw = if inv { !cw } else { cw };
            // as the FIFO hands them over: each word's first air byte low
            rx.word(((cw >> 16) as u16).swap_bytes(), |p| out.push(p));
            rx.word((cw as u16).swap_bytes(), |p| out.push(p));
        }
        rx.end(|p| out.push(p));
        out
    }

    fn page(address: u32, function: u8, content: upocsag::encode::Content) -> Vec<u32> {
        let mut w = Vec::new();
        upocsag::encode::encode(address, function, content, |x| w.push(x));
        w
    }

    fn fifo_word(rx: &mut PagerRx, cw: u32, pages: &mut Vec<Page>) {
        rx.word(((cw >> 16) as u16).swap_bytes(), |p| pages.push(p));
        rx.word((cw as u16).swap_bytes(), |p| pages.push(p));
    }

    #[test]
    fn long_pages_keep_exact_prefix_and_only_mark_real_overflow() {
        let msg: [u8; 216] = core::array::from_fn(|n| b'A' + (n % 26) as u8);
        for length in [63, 64, 65, 91, 92, 128, 129, 191, 192, 193, 216] {
            let wire = page(800, 3, upocsag::encode::Content::Alpha(&msg[..length]));
            for baud in BAUDS {
                for neg in [false, true] {
                    let result = run(&wire, neg, baud);
                    assert_eq!(result.len(), 1);
                    assert_eq!(result[0].text(), &msg[..length.min(192)]);
                    assert_eq!(result[0].truncated, length > 192);
                }
            }
        }
    }

    #[test]
    fn interrupted_fifo_frame_never_delivers_its_truncated_message() {
        use upocsag::encode::Content;
        let old = page(800, 0, Content::Numeric(b"12345678901234567890"));
        let complete = page(800, 0, Content::Numeric(b"54321"));
        for baud in BAUDS {
            for neg in [false, true] {
                for first_batch in [false, true] {
                    let wire = |cw: u32| if neg { !cw } else { cw };
                    let mut rx = PagerRx::new(baud);
                    let mut got = Vec::new();
                    rx.sync(|p| got.push(p));
                    if !first_batch {
                        for cw in [upocsag::IDLE; 16] {
                            fifo_word(&mut rx, wire(cw), &mut got);
                        }
                        fifo_word(&mut rx, wire(upocsag::SYNC), &mut got);
                    }
                    // The idle terminates one complete page. The later message is cut short
                    // after its first data word by a retune, key-up, or exclusive tool.
                    for cw in [complete[1], complete[2], upocsag::IDLE, old[1], old[2]] {
                        fifo_word(&mut rx, wire(cw), &mut got);
                    }
                    rx.interrupt(|p| got.push(p));
                    assert_eq!(got.len(), 1, "baud {baud}, inverted {neg}, first {first_batch}");
                    assert_eq!(got[0].text(), b"54321");
                    fifo_word(&mut rx, wire(old[3]), &mut got);
                    rx.end(|p| got.push(p));
                    assert_eq!(got.len(), 1, "orphan words cannot revive the interrupted page");
                    rx.sync(|p| got.push(p));
                    for &cw in &complete[1..] {
                        fifo_word(&mut rx, wire(cw), &mut got);
                    }
                    rx.end(|p| got.push(p));
                    assert_eq!(got.len(), 2, "a new hardware lock receives again");
                    assert_eq!(got[1].text(), b"54321");
                }
            }
        }
    }

    #[test]
    fn busy_first_batch_uses_the_following_sync_polarity() {
        let p = page(800, 0, upocsag::encode::Content::Numeric(b"31415"));
        let mut words = std::vec![upocsag::SYNC];
        // All eight frames have an address and a body. No idle is available as a polarity hint.
        for _ in 0..8 {
            words.extend_from_slice(&p[1..3]);
        }
        words.push(upocsag::SYNC ^ 7);
        words.extend_from_slice(&[upocsag::IDLE; 16]);
        for baud in BAUDS {
            for neg in [false, true] {
                let pages = run(&words, neg, baud);
                assert_eq!(pages.len(), 8);
                for (i, p) in pages.iter().enumerate() {
                    assert_eq!((p.capcode, p.function, p.text()), (800 + i as u32, 0, b"31415".as_slice()));
                }
            }
        }
    }

    #[test]
    fn later_batches_deliver_at_the_word_that_ends_the_page() {
        let p = page(800, 0, upocsag::encode::Content::Numeric(b"27182"));
        for neg in [false, true] {
            let wire = |cw: u32| if neg { !cw } else { cw };
            let mut rx = PagerRx::default();
            let mut got = Vec::new();
            rx.sync(|p| got.push(p));
            for cw in [upocsag::IDLE; 16] {
                fifo_word(&mut rx, wire(cw), &mut got);
            }
            fifo_word(&mut rx, wire(upocsag::SYNC), &mut got);
            for i in 0..8u32 {
                fifo_word(&mut rx, wire(p[1]), &mut got);
                // This address ends the previous message before the rest of the batch arrives.
                assert_eq!(got.len(), i as usize);
                fifo_word(&mut rx, wire(p[2]), &mut got);
            }
            fifo_word(&mut rx, wire(upocsag::SYNC), &mut got);
            fifo_word(&mut rx, wire(upocsag::IDLE), &mut got);
            rx.end(|p| got.push(p));
            assert_eq!(got.len(), 8);
            for (i, p) in got.iter().enumerate() {
                assert_eq!((p.capcode, p.text()), (800 + i as u32, b"27182".as_slice()));
            }
        }
    }

    #[test]
    fn hardware_lock_discards_pending_page_and_polarity() {
        use upocsag::encode::Content;
        let old = page(400, 0, Content::Numeric(b"12345"));
        let new = page(800, 2, Content::Tone);
        let mut rx = PagerRx::new(1200);
        let mut pages = Vec::new();
        rx.sync(|p| pages.push(p));
        for cw in [upocsag::IDLE, old[1], old[2]] {
            fifo_word(&mut rx, !cw, &mut pages);
        }
        rx.sync(|p| pages.push(p));
        // The next burst starts with an orphan data word and a plain address. No idle
        // in this partial batch to override the previous burst's inverted polarity.
        for cw in [old[2], new[1]] {
            fifo_word(&mut rx, cw, &mut pages);
        }
        rx.end(|p| pages.push(p));
        assert_eq!(pages.len(), 1);
        assert_eq!((pages[0].capcode, pages[0].function, pages[0].len), (800, 2, 0));
    }

    #[test]
    fn hardware_rejects_erased_body_and_interior_errors() {
        use upocsag::encode::Content;
        let clean = page(800, 0, Content::Numeric(b"12345"));
        let bad = clean[2] ^ 7;
        assert!(upocsag::bch::correct(bad).is_none());
        let mut erased = clean.clone();
        erased[2] = bad;
        let mut interior = clean.clone();
        interior[3] = bad;
        interior[4] = clean[2];
        for inv in [false, true] {
            assert!(run(&erased, inv, 1200).is_empty());
            assert!(run(&interior, inv, 1200).is_empty());
            // The single-word numeric page survives two correctable bit errors in
            // each of its address and its data word. A real addressed tone survives too.
            let mut repaired = clean.clone();
            repaired[1] ^= 3;
            repaired[2] ^= 3;
            let p = run(&repaired, inv, 1200);
            assert_eq!(p.len(), 1);
            assert_eq!((p[0].capcode, p[0].text()), (800, b"12345".as_slice()));
            let tone = run(&page(800, 3, Content::Tone), inv, 1200);
            assert_eq!(tone.len(), 1);
            assert_eq!((tone[0].capcode, tone[0].function, tone[0].len), (800, 3, 0));
        }
    }

    /// DEC-23: a page over two batches comes out whole, at either speed, in either polarity.
    #[test]
    fn batches_to_pages_either_polarity() {
        let text = b"FERRITE PAGER TEST 1200";
        let w = page(1_234_567, 3, upocsag::encode::Content::Alpha(text));
        assert!(w.iter().filter(|&&x| x == upocsag::SYNC).count() >= 2, "the address in frame 7: two batches");
        for inv in [false, true] {
            for baud in BAUDS {
                let p = run(&w, inv, baud);
                assert_eq!(p.len(), 1, "inv {inv}");
                assert_eq!((p[0].capcode, p[0].function, p[0].baud), (1_234_567, 3, baud));
                assert_eq!(&p[0].text[..p[0].len as usize], text);
            }
        }
        let n = page(42, 0, upocsag::encode::Content::Numeric(b"5551234"));
        let p = run(&n, false, 1200);
        assert_eq!((p[0].capcode, p[0].numeric, &p[0].text[..p[0].len as usize]), (42, true, &b"5551234"[..]));
    }

    /// A stalled FIFO's zero words make no page.
    #[test]
    fn zero_words_make_no_page() {
        let mut rx = PagerRx::new(1200);
        let mut out = Vec::new();
        rx.sync(|p| out.push(p));
        for _ in 0..64 {
            rx.word(0, |p| out.push(p));
        }
        rx.end(|p| out.push(p));
        assert!(out.is_empty());
    }

    /// Two bit errors in a codeword are corrected; a batch cut short ends the page with what came.
    #[test]
    fn errors_corrected() {
        let mut w = page(1_234_567, 3, upocsag::encode::Content::Alpha(b"HELLO WORLD"));
        let i = w.iter().position(|&x| x >> 31 == 1).expect("a message codeword");
        w[i] ^= 0x0000_0101;
        let p = run(&w, false, 1200);
        assert_eq!(&p[0].text[..p[0].len as usize], b"HELLO WORLD");
    }
}
