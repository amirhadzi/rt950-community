//! POCSAG through the BK4829's own FSK modem (DEC-23, decision 453): on the chip that has slot C in Pager mode.

use super::*;
use ferrite_core::decoders::Page;
use ferrite_core::pagerrx::PagerRx;

/// Since boot, from the RF receiver only. The bench fixture uses its own decoder.
struct PagerCounts {
    syncs: u32,
    words: u32,
    queued: u32,
    dropped: u32,
    interrupted: u32,
}

/// The pager receiver: the speed asked (0: off), the chip and what it is tuned to (a change ends the frame), the frame
/// being read. Whether the modem is set up is the owner table's (TX-49.2).
pub(super) struct PagerState {
    pub(super) baud: u16,
    chip: Option<u8>,
    at: Option<(u8, Freq10)>,
    /// Words of this frame still to read, and when the last came (ms).
    left: u16,
    last: u32,
    /// When the frame's sync was seen (ms) and the words read since: the words are read as they fall due (16 bits
    /// each at the speed), not on the FIFO's almost-full flag, which the modem doesn't always raise (bench, Nov 24,
    /// 2026).
    at_sync: u32,
    read: u16,
    rx: PagerRx,
    counts: PagerCounts,
}

impl PagerState {
    pub(super) const fn new() -> Self {
        PagerState {
            baud: 0, chip: None, at: None, left: 0, last: 0, at_sync: 0, read: 0, rx: PagerRx::new(1200),
            counts: PagerCounts { syncs: 0, words: 0, queued: 0, dropped: 0, interrupted: 0 },
        }
    }

    /// All three RF decoder boundaries can emit pages: sync, word and end.
    fn output(&mut self) -> (&mut PagerRx, impl FnMut(Page) + '_) {
        let counts = &mut self.counts;
        let freq = self.at.map_or(0, |(_, f)| f);
        (&mut self.rx, move |page| {
            let sent = crate::tasks::dsp::PAGES.try_send((freq, page));
            {
                let counter = if sent.is_ok() { &mut counts.queued } else { &mut counts.dropped };
                *counter = counter.saturating_add(1);
            }
        })
    }
}

/// No sync for this long after a frame: the transmission ended (a batch is 453 ms at 1200 baud).
const GAP_MS: u32 = 1200;

impl Radio {
    /// Only the FIFO's current ownership is reported as armed; totals include earlier tunings.
    pub(super) fn pager_quality(&self) -> ferrite_core::msg::PagerFifoLive {
        let chip = self.pager.chip.filter(|&n| self.tuned[n as usize].is_some_and(|(s, f)| s == 2 && f != 0
            && self.path.rx_now() == Rx::Bk(Sel::rx(f))));
        let armed = ferrite_core::pagerrx::BAUDS.contains(&self.pager.baud)
            && self.aprs_slots & 4 != 0 && self.user_off & 4 == 0
            && chip.is_some_and(|n| self.own.owner(n) == Use::Pager && self.own.ready(n));
        #[cfg(feature = "bench")]
        let armed = armed && self.fsk.is_none();
        let c = &self.pager.counts;
        ferrite_core::msg::PagerFifoLive {
            syncs: c.syncs, words: c.words, queued: c.queued, dropped: c.dropped, interrupted: c.interrupted,
            freq: chip.and_then(|n| self.tuned[n as usize]).map_or(self.slots[2].rx_freq(), |(_, f)| f),
            baud: self.pager.baud, armed, available: true,
        }
    }
    /// A passive snapshot. Reading it neither touches modem registers nor resets the totals.
    #[cfg(feature = "bench")]
    pub(super) fn pager_stats(&self) -> DebugAns {
        let chip = self.pager.chip.or_else(|| crate::tasks::dsp::current_pager_route().map(|r| r.chip))
            .filter(|&n| self.tuned[n as usize].is_some_and(|(s, f)| s == 2 && f != 0));
        let freq = chip.and_then(|n| self.tuned[n as usize]).map_or(self.slots[2].rx_freq(), |(_, f)| f);
        let baud = self.pager.baud;
        let armed = baud != 0 && self.aprs_slots & (1 << 2) != 0 && self.fsk.is_none()
            && chip.is_some_and(|n| self.own.owner(n) == Use::Pager && self.own.ready(n));
        let counts = &self.pager.counts;
        let armed = if baud == ferrite_core::pagerrx::FLEX { crate::tasks::dsp::pager_audio_source(baud).is_some() } else { armed };
        let (adc_frames, adc_pages, adc_drops, mut health, replay) = crate::tasks::dsp::pager_diagnostics();
        health.fifo_interrupts = counts.interrupted;
        DebugAns::PagerStats { chip, freq, baud, armed, syncs: counts.syncs, words: counts.words, queued: counts.queued, dropped: counts.dropped, adc_frames, adc_pages, adc_drops, health, replay }
    }

    /// A bench request to exercise the production FIFO decoder and the normal page delivery path.
    #[cfg(feature = "bench")]
    pub(super) fn pager_selftest(&self) -> Result<(), &'static str> {
        if self.pager.baud != 1200 || self.aprs_slots & (1 << 2) == 0 {
            return Err("select Pager on C at 1200 baud");
        }
        let page = ferrite_core::pagerrx::fixture::verified_page().ok_or("pager FIFO self-test decode failed")?;
        crate::tasks::dsp::PAGES.try_send((self.slots[2].rx_freq(), page)).map_err(|_| "pager page queue full")
    }

    /// DEC-23: each tick, the modem set up on slot C's chip when the owner table gives it the chip (TX-49.2: after any
    /// retune or wake, a key-up, the bench's test, an exclusive mode), then its flags: a sync starts a frame (POCSAG's batches, each behind its own sync, read on in one frame), its words read as they fall due,
    /// and the modem set up again where the transmission ended. Pages go to the UI task as the DSP task's did
    /// ([`crate::tasks::dsp::PAGES`]).
    pub(super) fn pager_tick(&mut self, now: u32) {
        #[cfg(feature = "bench")]
        if self.fsk.is_some() {
            return; // TERM-43: the bench's modem test has the modem meanwhile
        }
        let baud = self.pager.baud;
        // C, held as the APRS slot is (AprsSlot: Pager mode holds C the same way, DEC-20)
        let (tuned, c) = (self.tuned, self.aprs_slots);
        let chip = if ferrite_core::pagerrx::BAUDS.contains(&baud) { (0..2u8).find(|&n| tuned[n as usize].is_some_and(|(s, f)| c & 1 << s != 0 && f != 0)) } else { None };
        let at = chip.and_then(|n| tuned[n as usize]);
        if chip != self.pager.chip || at != self.pager.at || baud != self.pager.rx.baud() && chip.is_some() {
            // The frame in progress is interrupted; at a new speed the modem is set up again (a new chip or frequency is
            // set up again anyway: the claim, or the retune)
            if let Some(n) = chip {
                self.own.again(n, Use::Pager);
            }
            self.pager_interrupt();
            (self.pager.chip, self.pager.at, self.pager.left) = (chip, at, 0);
            self.pager.rx = PagerRx::new(baud.max(1200));
        }
        // TX-49.2: the chip let go of (its modem off) or claimed
        let acts = self.own_step(Use::Pager, [chip == Some(0), chip == Some(1)]);
        let Some(n) = chip else { return };
        match acts[n as usize] {
            Act::SetUp(_) => {
                self.pager_interrupt();
                return radio_chip::pager_arm(&mut self.chip(n), baud);
            }
            Act::Keep => {}
            _ => return, // someone else has it: set up when it comes free
        }
        let flags = self.chip(n).interrupts();
        if flags & int::FSK_SYNC != 0 {
            { self.pager.counts.syncs = self.pager.counts.syncs.saturating_add(1); }
            // polarity: from the batch's idle codewords (PagerRx), not REG_0B (bench, Nov 24, 2026)
            let (rx, send) = self.pager.output();
            rx.sync(send);
            (self.pager.left, self.pager.last, self.pager.at_sync, self.pager.read) = (ferrite_core::pagerrx::FRAME_BYTES / 2, now, now, 0);
        }
        // the words due by now: a word is 16 bits; one more word's time in hand, so a word is whole in the FIFO
        let due = if self.pager.left > 0 { (now.wrapping_sub(self.pager.at_sync) * baud as u32 / 16_000).saturating_sub(1) as u16 } else { 0 };
        for _ in 0..due.saturating_sub(self.pager.read).min(8).min(self.pager.left) {
            self.pager.read += 1;
            self.pager.left -= 1;
            self.pager.last = now;
            let w = self.chip(n).fsk_read();
            { self.pager.counts.words = self.pager.counts.words.saturating_add(1); }
            let (rx, send) = self.pager.output();
            rx.word(w, send);
        }
        if self.pager.left > 0 && self.pager.rx.over() {
            // the transmission ended inside the frame (no sync where the next batch's belongs): receive off and on
            // doesn't end a frame (bench, Nov 24, 2026), the modem off and set up again does
            self.pager.left = 0;
            let mut bk = self.chip(n);
            bk.fsk_off();
            radio_chip::pager_arm(&mut bk, baud);
        } else if flags & int::FSK_RX_DONE != 0 && self.pager.left == 0 {
            radio_chip::pager_rearm(&mut self.chip(n), baud);
        } else if self.pager.left == 0 {
            // no frame: keep the FIFO empty for the next one's sync
            radio_chip::pager_clear(&mut self.chip(n), baud);
            if now.wrapping_sub(self.pager.last) > GAP_MS {
                self.pager_end();
                self.pager.last = now;
            }
        }
    }

    /// TERM-43's `fsk` run ended (`fsk_stop`): its set-up and its `fsk off` left the modem as the pager didn't, so
    /// the pager sets it up again next tick (without this it stayed deaf until slot C retuned).
    #[cfg(feature = "bench")]
    pub(super) fn pager_after_fsk(&mut self) {
        self.pager_interrupt();
        if let Some(n) = self.pager.chip {
            self.own.again(n, Use::Pager);
        }
    }

    /// DEC-23.1: an exclusive mode (HF, satellites, ACARS, the crossband repeater, the scope, the counter, tone
    /// search) has the chips, and its tick runs instead of [`Self::pager_tick`]: the pager lets go of its chip (its
    /// modem off; a chip asleep keeps it, not set up, until it wakes: this runs every tick of the mode), so the mode
    /// doesn't receive through a chip armed for pages, and the decoders set up again once home is back
    /// (`Owners::park`).
    pub(super) fn pager_park(&mut self) {
        if let Some(n) = self.own.chip_of(Use::Pager) {
            let awake = self.tuned[n as usize].is_some();
            if let Some(off) = self.own.release(n, Use::Pager, awake).filter(|_| self.has(n)) {
                radio_chip::own_off(&mut self.chip(n), off);
            }
        }
        self.own.park();
        if self.pager.chip.take().is_none() {
            return;
        }
        self.pager_interrupt();
        (self.pager.at, self.pager.left) = (None, 0);
    }

    /// A retune, ownership change or exclusive mode is not the end of a transmitted page.
    fn pager_interrupt(&mut self) {
        if self.pager.left != 0 {
            self.pager.counts.interrupted = self.pager.counts.interrupted.saturating_add(1);
        }
        let (rx, send) = self.pager.output();
        rx.interrupt(send);
        self.pager.left = 0;
    }

    /// The transmission ended: the page in progress to the UI task.
    fn pager_end(&mut self) {
        let (rx, send) = self.pager.output();
        rx.end(send);
    }
}
