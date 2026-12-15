//! DSP: audio from ADC1 (PA2, the BK4829s' EARO) through the 4:1 step into the one decoder slot, and AFSK out
//! of DAC1 (APRS-1, APRS-14; roadmap 2f, 5b, 5c). Runs on its own interrupt executor, above the Radio task's (decision 357).
//!
//! - **Receive:** while a decoder runs, the capture runs ([`hal::audio`]); each 8 ms half goes through
//!   [`Decim`] to the slot. An AFSK frame with a good CRC goes to the UI task's APRS task through [`APRS_RX`], a
//!   page to the UI task through [`PAGES`].
//! - **One slot, two wanting it (DEC-18):** the APRS task asks for AFSK, the UI task for the pager decoder; APRS
//!   comes first (APRS mode gives it slot C), the pagers get the slot whenever APRS doesn't want it. Background
//!   jobs on watched slots (roadmap 6f) will share it more finely.
//! - **Transmit:** the UI task keys slot C, then hands a frame to [`AFSK_TX`]; it is played from TX delay's
//!   flags to the end (the flags cover the key-up), PC12 high meanwhile, and [`AFSK_DONE`] says it's out so the
//!   UI task unkeys. Receiving pauses while it plays.
//! - **Transmit test (TERM-33, TERM-34, the tx-bench build; TERM-38):** the Radio task, after a PTT key-up with `txtest` armed,
//!   signals [`TXTEST`] with the generator to play (a test signal at the arming's level, made a sample at a time:
//!   [`ferrite_core::txtest::Gen`]); a new generator while one plays takes over at the next half (the suite's
//!   steps, DAC1 running throughout); None at the release stops it. Receiving pauses while it plays, as for AFSK.

use crate::chan::DSP;
use crate::hal::{adc, audio, clock};
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use embassy_futures::select::{select, select4, Either, Either4};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex as M;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use ferrite_app::aprs_live::FRAME_MAX;
use ferrite_core::audio::{afsk_tx_at, to_dac, tx_bits, uafsk, Decim, TxBits, BLOCK_DAC, BLOCK_IN, BLOCK_OUT};
use ferrite_core::decoders::{Claim, Decoder, Found, Page};
#[cfg(feature = "hacker")]
use ferrite_core::decoders::HfDigital;
use ferrite_core::msg::{DecoderKind, DspCmd};
#[cfg(feature = "bench")]
mod pagerbench;
#[cfg(feature = "bench")]
pub(crate) use pagerbench::{pager_diagnostics, request_pager_replay};

/// Decoded text bytes tagged with their tuning session, for the UI task.
#[cfg(feature = "hacker")]
pub(super) static HF_TEXT: Channel<M, (u16, u8), 32> = Channel::new();

/// Whole headers or station snapshots. A full queue discards a complete event, never a prefix.
#[cfg(feature = "dv-metadata")]
pub(super) static DIGITAL_HEADERS: Channel<M, ferrite_core::digital::Event, 2> = Channel::new();
#[cfg(feature = "dv-metadata")]
pub(super) static DIGITAL_DROPPED: AtomicU32 = AtomicU32::new(0);

/// An AX.25 frame without its FCS, as the demodulator gives it and the modulator takes it.
#[derive(Clone, Copy)]
pub struct Frame {
    pub len: u16,
    /// Transmit: the flags ahead of it, in 10 ms (KISS's TX delay; 30 = 300 ms, KISS-2's default).
    pub txdelay_10ms: u8,
    /// Transmit: FX.25 check bytes (16, 32, 64), or 0 for plain AX.25 (APRS-45).
    pub fx25: u8,
    /// Transmit: the AFSK level (APRS-49: 0 Low, 1 Mid, 2 High).
    pub level: u8,
    pub b: [u8; FRAME_MAX],
}

impl Frame {
    pub fn bytes(&self) -> &[u8] {
        &self.b[..self.len as usize]
    }
}

/// What the decoder heard, for the APRS task: a frame, or an FX.25 block for it to correct (APRS-44: 0.27 to 1.03
/// M instructions, 3 to 13 ms at 120 MHz, too long for this task's 8 ms halves).
pub enum Heard {
    Frame(Frame),
    Fx25(uafsk::Fx25Block),
    /// APRS-56: a packet heard but not decoded (bad FCS on every slicer) and the audio's peak (0-32767) then, for
    /// the decode log.
    Miss(uafsk::Miss, u16),
}

/// Frames heard, to the UI task's APRS task: two deep (a second waits while the first is read; 672 B).
pub static APRS_RX: Channel<M, Heard, 2> = Channel::new();
/// A frame to send on the transmission the UI task just keyed, and its "sent" (true) or "not sent" (false).
pub static AFSK_TX: Signal<M, Frame> = Signal::new();
pub static AFSK_DONE: Signal<M, bool> = Signal::new();
/// Pager took over or the transmission timed out. Wakes the DAC loop even between DMA interrupts.
pub static AFSK_STOP: Signal<M, ()> = Signal::new();
/// TERM-33, TERM-34: the transmit test's generator to play now (Some, from the key-up; another Some takes over
/// seamlessly) or to stop (None, at the release), and the equaliser its samples go through (TERM-33.16).
#[cfg(all(feature = "tx", feature = "bench"))]
pub static TXTEST: Signal<M, Option<(ferrite_core::txtest::Gen, ferrite_core::txeq::Eq)>> = Signal::new();
/// One capture half, ms (the blocks [`audio::ADC_HALF`] marks: 8 ms, decision 358).
const HALF_MS: u32 = BLOCK_IN as u32 * 1_000 / ferrite_core::audio::ADC_HZ;
/// SSTV-2: received rows for the UI task, a ring of four (it takes each within a few ms; rows come 75 ms apart at
/// the soonest), and the events naming them (`ferrite_core::sstv::Event`).
pub static SSTV_ROWS: embassy_sync::blocking_mutex::Mutex<M, RefCell<[[u16; ferrite_core::sstv::WIDTH]; 4]>> =
    embassy_sync::blocking_mutex::Mutex::new(RefCell::new([[0; ferrite_core::sstv::WIDTH]; 4]));
pub static SSTV_EV: Channel<M, ferrite_core::sstv::Event, 8> = Channel::new();
/// SSTV-5: a picture to send on the transmission the UI task just keyed; stop it (SSTV-5.4); its end (true: all of
/// it); and the frame being sent.
pub static SSTV_TX: Signal<M, ferrite_core::sstv::Send> = Signal::new();
pub static SSTV_STOP: AtomicBool = AtomicBool::new(false);
pub static SSTV_DONE: Signal<M, bool> = Signal::new();
pub static SSTV_FRAME: AtomicU32 = AtomicU32::new(0);
/// ACARS-11: a frame's bytes after SOH (up to its CRC) and how many.
#[derive(Clone, Copy)]
pub struct AcarsFrame {
    pub len: u8,
    pub recovered: bool,
    pub b: [u8; ferrite_core::acarsrx::FRAME_MAX],
}

/// ACARS-11: frames heard, to the UI task: two deep (476 B; bursts come a few seconds apart at the most).
pub static ACARS_RX: Channel<M, AcarsFrame, 2> = Channel::new();
/// A personal build's Morse reader (`hacker`): the overs read, to the UI task, and its tone (Hz * 2, and bit 0: keyed).
#[cfg(feature = "hacker")]
pub static MORSE_RX: Channel<M, ferrite_core::morse::Over, 2> = Channel::new();
#[cfg(feature = "hacker")]
pub static MORSE_TONE: AtomicU32 = AtomicU32::new(0);
/// Pages heard, to the UI task (DEC-7): two deep, 144 B.
pub static PAGES: Channel<M, (ferrite_core::freq::Freq10, Page), 2> = Channel::new();
/// Audio pages carry the frequency of the ADC route that actually delivered them.
pub static AUDIO_PAGES: Channel<M, (ferrite_core::freq::Freq10, Page), 4> = Channel::new();
pub static PAGER_FRAMES: AtomicU32 = AtomicU32::new(0);
pub static PAGER_PAGES: AtomicU32 = AtomicU32::new(0);
pub static PAGER_DROPS: AtomicU32 = AtomicU32::new(0);
static PAGER_BLOCKS: AtomicU32 = AtomicU32::new(0);
static PAGER_SKIPPED: AtomicU32 = AtomicU32::new(0);
static PAGER_RESTARTS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PagerRoute {
    pub chip: u8,
    pub freq: ferrite_core::freq::Freq10,
    pub baud: u16,
    pub coupled: bool,
}
type RouteCell = core::cell::Cell<(Option<PagerRoute>, u32)>;
static PAGER_ROUTE: embassy_sync::blocking_mutex::Mutex<M, RouteCell> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new((None, 0)));

/// The radio invalidates the source before changing the physical route. A new generation
/// drops any DMA half that straddled an interruption, including a return to the same frequency.
pub(crate) fn set_pager_route(route: Option<PagerRoute>) {
    PAGER_ROUTE.lock(|s| {
        let (old, generation) = s.get();
        if old != route {
            s.set((route, generation.wrapping_add(1)));
        }
    });
}

pub(crate) fn pager_retuning(chip: u8) {
    if PAGER_ROUTE.lock(|s| s.get().0.is_some_and(|r| r.chip == chip)) {
        set_pager_route(None);
    }
}

pub(crate) fn current_pager_route() -> Option<PagerRoute> {
    PAGER_ROUTE.lock(|s| s.get().0)
}

#[cfg(feature = "bench")]
pub(crate) fn pager_audio_source(baud: u16) -> Option<ferrite_core::freq::Freq10> {
    current_pager_route().filter(|r| r.baud == baud).map(|r| r.freq)
}
/// Read-only user-build health; no decoder, routing, gain or counter changes.
pub(crate) fn pager_quality(stream_on: bool) -> ferrite_core::msg::PagerAudioLive {
    let route = current_pager_route();
    ferrite_core::msg::PagerAudioLive {
        headers: PAGER_FRAMES.load(Relaxed), queued: PAGER_PAGES.load(Relaxed),
        dropped: PAGER_DROPS.load(Relaxed), blocks: PAGER_BLOCKS.load(Relaxed),
        skipped: PAGER_SKIPPED.load(Relaxed), restarts: PAGER_RESTARTS.load(Relaxed),
        freq: route.map_or(0, |r| r.freq), baud: route.map_or(0, |r| r.baud),
        capture_on: audio::CAPTURING.load(Relaxed), stream_on, available: true,
    }
}

type RawAdcCell = core::cell::Cell<ferrite_core::adcquality::RawAdc>;
static RAW_ADC: embassy_sync::blocking_mutex::Mutex<M, RawAdcCell> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(ferrite_core::adcquality::RawAdc::EMPTY));

/// One coherent completed raw window; current capture state does not make old samples live.
pub(crate) fn raw_quality() -> ferrite_core::adcquality::RawAdc {
    let mut raw = RAW_ADC.lock(core::cell::Cell::get);
    raw.available = true;
    raw.capture_on = audio::CAPTURING.load(Relaxed);
    raw
}

static FLEX_STAGES: embassy_sync::blocking_mutex::Mutex<M, RefCell<ferrite_core::msg::FlexStages>> =
    embassy_sync::blocking_mutex::Mutex::new(RefCell::new(ferrite_core::msg::FlexStages::ZERO));

pub(crate) fn flex_quality() -> ferrite_core::msg::FlexStages {
    FLEX_STAGES.lock(|c| *c.borrow())
}

#[inline(never)]
fn flex_stage(stage: ferrite_core::decoders::FlexStage) {
    FLEX_STAGES.lock(|c| c.borrow_mut().record(stage));
}

/// LINK-13.4: blocks made; dropped (the queue below full: the cable's ring had no room for 128 ms); and the times
/// a block waited (the ring full, or a thread-mode writer mid-frame). The readback's `audio` line.
pub static AUDIO_MADE: AtomicU32 = AtomicU32::new(0);
pub static AUDIO_DROPS: AtomicU32 = AtomicU32::new(0);
pub static AUDIO_WAITS: AtomicU32 = AtomicU32::new(0);
/// TERM-32.1 (decision 294): raw PA2 counts at a rail since power-on, the loudest sample of the last second (after
/// the DC is taken off, full scale 32767), and the stream's gain (Q8, LINK-13.8). The readback's `audio` line.
pub static AUDIO_CLIPS: AtomicU32 = AtomicU32::new(0);
pub static AUDIO_PEAK: AtomicU32 = AtomicU32::new(0);
pub static AUDIO_GAIN: AtomicU32 = AtomicU32::new(ferrite_core::rxlevel::UNITY as u32);
/// PWR-26.4: how often (in capture halves: 10 s) a capture running at 24 MHz asks again for the build's speed.
const RECHECK_HALVES: u32 = 10_000 / HALF_MS;
/// The peak's window, in capture halves: one second.
const PEAK_HALVES: u32 = 1_000 / HALF_MS;
/// The miss log's level buckets (`lvl`), in capture halves: 64 ms each.
const LVL_HALVES: u32 = 64 / HALF_MS;
/// Decision 290: blocks waiting for room in `TERM_OUT`, at most this many (128 ms of 16 ms blocks, decision 330),
/// each with what it was heard from.
const AUDIO_QUEUE: usize = 8;
/// A keep-alive this many blocks apart while nothing is heard (about 1 s, LINK-13.4).
const KEEPALIVE_BLOCKS: u8 = (ferrite_core::rxaudio::RATE_HZ as usize / ferrite_core::rxaudio::BLOCK) as u8;

/// Decision 290: the DSP task's own sender of receive audio. Blocks are framed and put straight into the cable's
/// output ring (its transmit interrupt sends them), never waiting for the UI task, whose redraws took longer than
/// the old six-block hand-off held. A block waits here only while the ring is full or a thread-mode writer is
/// mid-frame ([`crate::chan::TERM_OUT_LOCK`]).
struct AudioOut {
    q: [(ferrite_core::rxaudio::Block, u16); AUDIO_QUEUE],
    head: u8,
    n: u8,
    seq: u16,
    quiet: u8,
}

impl AudioOut {
    fn new() -> Self {
        // A compile-time zero queue is cleared directly in its destination, without a queue-sized local.
        AudioOut { q: const { [([0; ferrite_core::rxaudio::BLOCK], 0); AUDIO_QUEUE] }, head: 0, n: 0, seq: 0, quiet: 0 }
    }

    /// One whole frame into `TERM_OUT`, or nothing (`false`).
    fn put(&mut self, src: u16, blk: Option<&ferrite_core::rxaudio::Block>) -> bool {
        let (slot, flags) = ferrite_core::rxaudio::unpack_source(src);
        let mut w = [0u8; ferrite_core::link::MAX_WIRE];
        let Some(k) = ferrite_core::rxaudio::frame(self.seq, slot, flags, blk, &mut w) else { return false };
        if !to_cable(&w[..k]) {
            return false;
        }
        self.seq = self.seq.wrapping_add(1);
        true
    }

    /// A block made: queued if something is heard (the oldest dropped when full), a keep-alive about once a second
    /// otherwise; then as many queued as fit go out.
    fn block(&mut self, b: &ferrite_core::rxaudio::Block) {
        let src = crate::chan::AUDIO_SRC.load(Relaxed);
        if ferrite_core::rxaudio::unpack_source(src).1 & ferrite_core::rxaudio::SQ_OPEN != 0 {
            if self.n as usize == AUDIO_QUEUE {
                AUDIO_DROPS.fetch_add(1, Relaxed); // the oldest goes: the PC hears a gap
                self.head = (self.head + 1) % AUDIO_QUEUE as u8;
                self.n -= 1;
            }
            self.q[(self.head + self.n) as usize % AUDIO_QUEUE] = (*b, src);
            self.n += 1;
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet >= KEEPALIVE_BLOCKS && self.n == 0 && self.put(src, None) {
                self.quiet = 0;
            }
        }
        self.drain(true);
    }

    /// As many queued as fit go out. `fresh`: a block was just made (a block still left then counts as waiting);
    /// else the capture half's retry (decision 331), which keeps the ring topped up between blocks.
    fn drain(&mut self, fresh: bool) {
        while self.n > 0 {
            let (b, src) = self.q[self.head as usize];
            if !self.put(src, Some(&b)) {
                if fresh {
                    AUDIO_WAITS.fetch_add(1, Relaxed);
                }
                return;
            }
            self.head = (self.head + 1) % AUDIO_QUEUE as u8;
            self.n -= 1;
        }
    }
}
/// A whole link frame into the cable's send ring (decision 290), or nothing (`false`): not while the bring-up log has
/// the cable, a thread-mode writer is mid-frame, or the ring lacks room. Decision 331: room for the frame and one
/// more of the session's ([`ferrite_core::link::MAX_WIRE`]) stays free, so a session that found room for its answer
/// before working it out still finds it after, whatever audio went in meanwhile.
fn to_cable(w: &[u8]) -> bool {
    use crate::chan::{TERM_OUT, TERM_OUT_LOCK};
    if crate::bringup::ON.load(Relaxed)
        || TERM_OUT_LOCK.load(core::sync::atomic::Ordering::SeqCst)
        || (TERM_OUT.room() as usize) < w.len() + ferrite_core::link::MAX_WIRE
    {
        return false;
    }
    for &b in w {
        TERM_OUT.put(b);
    }
    crate::hal::uart::tx_ring(crate::report::UART_CPS, &TERM_OUT);
    true
}

/// LINK-13.9 (decision 307): blocks of the bench's raw stream waiting for room in `TERM_OUT`, at most this many
/// (38 ms at 12 kHz, 28 ms at 16 kHz; the ring itself holds four more).
#[cfg(feature = "bench")]
const RAW_QUEUE: usize = 3;

/// LINK-13.9: the bench's raw receive audio, framed and sent by this task as the listening stream is: every block,
/// whatever the squelch; the oldest dropped when the queue is full (the PC sees the gap in the sample index).
#[cfg(feature = "bench")]
struct RawOut {
    pack: ferrite_core::rawaudio::Packer,
    q: [(ferrite_core::rawaudio::Block, u16); RAW_QUEUE],
    head: u8,
    n: u8,
    seq: u16,
}

#[cfg(feature = "bench")]
impl RawOut {
    fn new(mode: u8) -> Self {
        let p = ferrite_core::rawaudio::Packer::new(mode);
        let blank = ferrite_core::rawaudio::Block { first: 0, clipped: false, bytes: [0; ferrite_core::rawaudio::BLOCK_BYTES] };
        RawOut { pack: p, q: [(blank, 0); RAW_QUEUE], head: 0, n: 0, seq: 0 }
    }

    /// A chunk of decoder samples in; the blocks made queued, and as many as fit sent.
    fn chunk(&mut self, x: &[i16]) {
        let (q, head, n) = (&mut self.q, &mut self.head, &mut self.n);
        for &s in x {
            self.pack.push(s, |b| {
                AUDIO_MADE.fetch_add(1, Relaxed);
                if *n as usize == RAW_QUEUE {
                    AUDIO_DROPS.fetch_add(1, Relaxed);
                    *head = (*head + 1) % RAW_QUEUE as u8;
                    *n -= 1;
                }
                q[(*head + *n) as usize % RAW_QUEUE] = (*b, crate::chan::AUDIO_SRC.load(Relaxed));
                *n += 1;
            });
        }
        while self.n > 0 {
            let (b, src) = &self.q[self.head as usize];
            let (slot, flags) = ferrite_core::rxaudio::unpack_source(*src);
            let mut w = [0u8; ferrite_core::link::MAX_WIRE];
            let Some(k) = ferrite_core::rawaudio::frame(self.seq, slot, flags, b, &mut w) else { return };
            if !to_cable(&w[..k]) {
                AUDIO_WAITS.fetch_add(1, Relaxed);
                return;
            }
            self.seq = self.seq.wrapping_add(1);
            self.head = (self.head + 1) % RAW_QUEUE as u8;
            self.n -= 1;
        }
    }
}

/// LINK-13.4, LINK-13.9: the stream to the PC. One place in the task's future for any: the raw stream's coder and
/// queue sit where the listening stream's do. Boxing a variant isn't an option here: the room is the task's static
/// future, held whichever runs.
#[allow(clippy::large_enum_variant)]
enum Stream {
    Off,
    Listen { pack: ferrite_core::rxaudio::Packer, sender: AudioOut, agc: ferrite_core::rxlevel::Agc },
    #[cfg(feature = "bench")]
    Raw(RawOut),
}

impl Stream {
    /// Changed in place, in a frame of its own (ferrite#73, as `Decoder::set`): built by value in the task's poll,
    /// the stream's queue (about 1.6 KB) sat in that frame on every block of audio.
    #[inline(never)]
    fn set(&mut self, mode: u8) {
        *self = Stream::Off;
        match mode {
            0 => {},
            #[cfg(feature = "bench")]
            m if ferrite_core::rawaudio::rate(m).is_some() => self.set_raw(m),
            _ => self.set_listen(),
        }
    }

    #[inline(never)]
    fn set_listen(&mut self) {
        *self = Stream::Listen { pack: ferrite_core::rxaudio::Packer::new(), sender: AudioOut::new(), agc: ferrite_core::rxlevel::Agc::new() };
    }

    #[cfg(feature = "bench")]
    #[inline(never)]
    fn set_raw(&mut self, mode: u8) {
        *self = Stream::Raw(RawOut::new(mode));
    }
}

/// TERM-44 (decision 315): the receive level meter's last report, for the Radio task's answer.
#[cfg(feature = "bench")]
static METER: embassy_sync::blocking_mutex::Mutex<M, core::cell::Cell<ferrite_core::rxmeter::Report>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(ferrite_core::rxmeter::Report::OFF));

/// TERM-44: `meter on` zeroes the report, `meter off` keeps its bins.
#[cfg(feature = "bench")]
pub fn meter_reset(on: bool) {
    METER.lock(|m| {
        let r = m.get();
        m.set(if on { ferrite_core::rxmeter::FRESH.report } else { ferrite_core::rxmeter::Report { on: false, ..r } });
    });
}

/// TERM-44: the meter's last report.
#[cfg(feature = "bench")]
pub fn meter_report() -> ferrite_core::rxmeter::Report {
    METER.lock(|m| m.get())
}

/// Decision 316: the decimator for the listening mode: the data path (flat to 8 kHz) under the bench's raw stream
/// (LINK-13.9), the decoders' own otherwise. The decoders take the same samples.
fn decim(listen: u8, running: DecoderKind) -> Decim {
    // The calibrated FLEX receiver needs the same front-end bandwidth as the 16 kHz cable capture.
    if running == DecoderKind::Pager(ferrite_core::pagerrx::FLEX) { return Decim::wide(); }
    #[cfg(feature = "bench")]
    if ferrite_core::rawaudio::rate(listen).is_some() {
        return Decim::wide();
    }
    let _ = listen;
    Decim::new()
}

/// Frames decoded and dropped (the UI hadn't taken the last two). APRS-56: with the frames that failed their FCS
/// (an AX.25 address field: packets missed; none: noise between chance flags) and the FX.25 blocks the APRS task
/// couldn't correct, counted since power-on for the readback's `decode` line.
pub static FRAMES: AtomicU32 = AtomicU32::new(0);
pub static DROPPED: AtomicU32 = AtomicU32::new(0);
pub static MISSED: AtomicU32 = AtomicU32::new(0);
pub static NOISE: AtomicU32 = AtomicU32::new(0);
pub static FX25_FAILED: AtomicU32 = AtomicU32::new(0);
/// PWR-26.9.1: the last and the longest time from the APRS slot's squelch opening to the capture running, ms.
pub static CAPTURE_MS: AtomicU32 = AtomicU32::new(0);
pub static CAPTURE_MAX_MS: AtomicU32 = AtomicU32::new(0);
/// APRS-56.4: the receive path's later stages, counted since power-on: the AFSK capture starting on the APRS
/// squelch, and the demodulator hearing 1200-baud data (each start of its carrier detect). With the squelch's
/// opens (SQL-19.4), a packet lost shows where: no open, no capture, nothing heard, or heard but not framed.
pub static CAPTURES: AtomicU32 = AtomicU32::new(0);
pub static HEARD: AtomicU32 = AtomicU32::new(0);
/// APRS-56.4: the longest a capture half waited for the DSP task after its interrupt, and the longest the task
/// spent on one, us since power-on: a half is 8 ms, so their sum over that loses audio (`late`).
#[cfg(feature = "bench")]
pub static WAKE_MAX_US: AtomicU32 = AtomicU32::new(0);
/// APRS-56.4, the last capture's timeline: the APRS squelch's lag (its first open reading to the slot opening, ms:
/// the Radio task's), the Radio task's tick period then (10 or 50 ms: a reading can be that late), and the time
/// from the capture starting to the demodulator first hearing data (ms; 0 when it already heard data in the
/// first half: the capture began inside the preamble or later).
pub static SQ_LAG_MS: AtomicU32 = AtomicU32::new(0);
pub static TICK_PERIOD_MS: AtomicU32 = AtomicU32::new(0);
pub static FIRST_DATA_MS: AtomicU32 = AtomicU32::new(0);

/// Decoder samples through the slot's decoder: what it finds to the APRS task, the pager's to the UI task, and the
/// demodulator's carrier detect counted (APRS-56.4). `level`: the miss log's peak; `since_cap`: decoder samples since
/// the capture began, until data is first heard. Out of line: the live path, the backlog and the drain share it.
#[inline(never)]
fn feed(slot: &mut Decoder, x: &[i16], level: u16, heard: &mut bool, since_cap: &mut Option<u32>) {
    slot.push_split_sstv(x, |f| match f {
        Found::PagerFrame => {
            PAGER_FRAMES.fetch_add(1, Relaxed);
        }
        Found::FlexStage(stage) => flex_stage(stage),
        Found::Page(p) => {
            if let Some(route) = current_pager_route() {
                let sent = AUDIO_PAGES.try_send((route.freq, p));
                {
                    let count = if sent.is_ok() { &PAGER_PAGES } else { &PAGER_DROPS };
                    count.fetch_add(1, Relaxed);
                }
                let _ = sent;
            }
        }
        Found::Frame(b) => frame_found(b),
        Found::Fx25(b) => fx25_found(b),
        Found::Miss(m) => miss_found(m, level),
        Found::Call(_) => {} // DSC: roadmap 6c
        Found::SstvStart(_) | Found::SstvLine(..) | Found::SstvEnd(_) => unreachable!("separate SSTV callback"),
        Found::Acars(b, recovered) => acars_found(b, recovered),
        #[cfg(feature = "hacker")]
        Found::Over(o) => drop(MORSE_RX.try_send(*o)), // a full queue loses it
        #[cfg(not(feature = "hacker"))]
        Found::Over(_) => {}
        #[cfg(feature = "hacker")]
        Found::HfByte(run, byte) => drop(HF_TEXT.try_send((run, byte))),
        #[cfg(not(feature = "hacker"))]
        Found::HfByte(..) => {}
        #[cfg(feature = "dv-metadata")]
        Found::Digital(run, metadata) => {
            let generation = super::hf_digital::source().1;
            let event = ferrite_core::digital::Event { run, generation, metadata };
            if DIGITAL_HEADERS.try_send(event).is_err() {
                #[cfg(feature = "dstar-data")]
                let snapshot = matches!(metadata, ferrite_core::digital::Metadata::DstarCall(_));
                #[cfg(not(feature = "dstar-data"))]
                let snapshot = false;
                if snapshot {
                    // This is a complete station snapshot, not a fragment. Preserve the
                    // final text/GPS update if the UI falls behind. This task is the only
                    // producer; no await separates eviction and retry. Session checks
                    // still apply when the UI receives the replacement.
                    if DIGITAL_HEADERS.try_receive().is_ok() {
                        DIGITAL_DROPPED.fetch_add(1, Relaxed);
                    }
                    if DIGITAL_HEADERS.try_send(event).is_err() {
                        DIGITAL_DROPPED.fetch_add(1, Relaxed);
                    }
                } else {
                    DIGITAL_DROPPED.fetch_add(1, Relaxed);
                }
            }
        }
    }, sstv_found);
    let at = since_cap.map(|s| s * 1_000 / ferrite_core::decoders::RATE_HZ);
    if let Some(s) = since_cap {
        *s += x.len() as u32;
    }
    #[cfg(feature = "hacker")]
    if let Some((hz, on)) = slot.tone() {
        MORSE_TONE.store((hz as u32) << 1 | on as u32, Relaxed);
    }
    let busy = slot.busy();
    if busy && !*heard {
        HEARD.fetch_add(1, Relaxed); // APRS-56.4
        if let Some(ms) = at {
            FIRST_DATA_MS.store(ms, Relaxed); // the start of the chunk it was heard in
            *since_cap = None;
        }
    }
    *heard = busy;
}

/// What the decoder found, to the task that takes it, each in a frame of its own (ferrite#73): built inline, the
/// frames' copies for the queues (a frame, a block, ACARS's) all sat in `feed`'s frame on every block of audio, on
/// the stack the DSP task's interrupt adds to whatever it preempts.
#[inline(never)]
fn frame_found(b: &[u8]) {
    FRAMES.fetch_add(1, Relaxed);
    let mut fr = Frame { len: b.len().min(FRAME_MAX) as u16, txdelay_10ms: 0, fx25: 0, level: 1, b: [0; FRAME_MAX] };
    fr.b[..fr.len as usize].copy_from_slice(&b[..fr.len as usize]);
    if APRS_RX.try_send(Heard::Frame(fr)).is_err() {
        DROPPED.fetch_add(1, Relaxed);
    }
}

#[inline(never)]
fn fx25_found(b: &uafsk::Fx25Block) {
    if APRS_RX.try_send(Heard::Fx25(*b)).is_err() {
        DROPPED.fetch_add(1, Relaxed);
    }
}

#[inline(never)]
fn miss_found(m: &uafsk::Miss, level: u16) {
    // APRS-56.1: an AX.25 address field, a packet missed; none, a packet whose start was lost (or chance flags in
    // noise): counted apart, both logged (0 5 9 8; rare, Alex, Nov 4)
    if m.addresses { &MISSED } else { &NOISE }.fetch_add(1, Relaxed);
    let _ = APRS_RX.try_send(Heard::Miss(*m, level)); // only for the log: a full queue skips it
}

#[inline(never)]
fn acars_found(b: &[u8], recovered: bool) {
    FRAMES.fetch_add(1, Relaxed);
    let mut fr = AcarsFrame { recovered, len: b.len().min(ferrite_core::acarsrx::FRAME_MAX) as u8, b: [0; ferrite_core::acarsrx::FRAME_MAX] };
    fr.b[..fr.len as usize].copy_from_slice(&b[..fr.len as usize]);
    if ACARS_RX.try_send(fr).is_err() {
        DROPPED.fetch_add(1, Relaxed);
    }
}

/// SSTV-2: the decoder's news to the UI task; a row into the ring first. A full queue drops it (the picture keeps
/// a gap).
#[inline(never)]
fn sstv_found(f: Found) {
    use ferrite_core::sstv::Event;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let ev = match f {
        Found::SstvStart(vis) => Event::Start(vis),
        Found::SstvEnd(whole) => Event::End(whole),
        Found::SstvLine(y, px) => {
            let i = NEXT.fetch_add(1, Relaxed) % 4;
            SSTV_ROWS.lock(|r| r.borrow_mut()[i as usize] = *px);
            Event::Line(y, i as u8)
        }
        _ => return,
    };
    if SSTV_EV.try_send(ev).is_err() {
        DROPPED.fetch_add(1, Relaxed);
    }
}

#[cfg(feature = "bench")]
pub static WORK_MAX_US: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "c4fm-speech")]
use ferrite_core::c4voice::echo::{Echo, Track};

/// The DAC buffer's code at index `p`, centred: what the speech scheduler wrote for the DAC to play.
#[cfg(feature = "c4fm-speech")]
fn dac_code(p: usize) -> i16 {
    audio::DAC_BUF[p].load(Relaxed) as i16 - 2048
}

/// The radio's own speech out of a capture half's decoder samples: the DAC's pin and the capture's meet ahead of
/// the volume control (`ferrite_core::c4voice::echo`). Every half, before the DAC is serviced in the same wake:
/// the codes the next half will need are copied here, ahead of any refill, from where the DAC itself says it is
/// (`audio::rx_mark`). Out of line: its frame is not the task's.
#[cfg(feature = "c4fm-speech")]
#[inline(never)]
fn cancel(echo: &mut Echo, track: &mut Track, half: usize, out: &mut [i16; BLOCK_OUT]) {
    let (mark, locked) = audio::rx_mark(half);
    track.half(echo, out, audio::ADC_LATE.load(Relaxed), mark, locked, dac_code);
    // The readback: what is left of the leak in parts per 10 000 (low 16 bits), above it how often the DAC was
    // found off the count (8 bits), above that how often its timer was put back in step (8 bits).
    super::speech::echo_left(echo.left() | track.counts() << 16);
}


#[embassy_executor::task]
pub async fn task() {
    // The slot lives in this task's future, which is a static: one decoder's memory, whichever is running.
    let mut slot = Decoder::Off;
    #[cfg(feature = "c4fm-speech")]
    let mut speech_playback = super::speech::Playback::new();
    // The speech's leak into the capture, taken out of the decoder's samples (`cancel`).
    #[cfg(feature = "c4fm-speech")]
    let (mut echo, mut echo_track) = (Echo::new(), Track::new());
    #[cfg(feature = "bench")]
    let mut replay = None;
    let mut dec = Decim::new();
    let mut capturing = false;
    // What each side asks for, and what runs (DEC-18).
    let (mut aprs, mut running) = (DecoderKind::Off, DecoderKind::Off);
    let mut pager = 0;
    let mut pager_generation = None;
    // SSTV-1, ACARS-11: the SSTV or ACARS screen has the slot while it's open
    let (mut sstv, mut acars) = (false, false);
    let mut morse = false; // a personal build's reader (`hacker`)
    #[cfg(feature = "hacker")]
    let mut hf_claim = Claim::None;
    #[cfg(feature = "hacker")]
    let (mut text_source, mut text_generation) = (0, None);
    #[cfg(feature = "dv-metadata")]
    let mut digital_generation = None;
    #[cfg(not(feature = "hacker"))]
    let hf_claim = Claim::None;
    // LINK-13.4: receive audio for the PC, coded from the same samples the decoder gets (the `AUDIO` mode: 0 none, 1
    // Ã‚Âµ-law, 2 or 3 the bench's raw stream, LINK-13.9). LINK-13.8: the listening stream's gain is its own, ahead of its
    // coder only (the decoders take the samples as they are).
    let mut listen = 0u8;
    let mut stream = Stream::Off;
    let mut peak = 0i32;
    let mut raw_window = ferrite_core::adcquality::Window::new();
    // APRS-56: the audio's peak over the last 64-128 ms (two 32-half buckets), a missed packet's level
    let mut lvl = (0u16, 0u16);
    let mut halves = 0u32;
    // TERM-44 (decision 315): the bench's receive level meter, on ADC1's 48 kHz samples ahead of `dec`
    let mut meter_on = false;
    #[cfg(feature = "bench")]
    let mut meter: Option<ferrite_core::rxmeter::Meter> = None;
    // PWR-26.9: the APRS slot's squelch (the Radio task's), and the halves left of the capture's tail once it shut
    let (mut sq, mut tail) = (false, 0u32);
    let mut sq_at: Option<embassy_time::Instant> = None;
    let mut heard = false; // APRS-56.4: the demodulator's carrier detect at the last block
    let mut since_cap: Option<u32> = None; // APRS-56.4: decoder samples since the capture began, until data is heard
    loop {
        // TERM-33's signal only in a `tx` bench build: the others never wait on it, nor carry its generators.
        #[cfg(all(feature = "tx", feature = "bench"))]
        let test = TXTEST.wait();
        #[cfg(not(all(feature = "tx", feature = "bench")))]
        let test = core::future::pending::<Option<core::convert::Infallible>>();
        match select4(DSP.receive(), audio::ADC_HALF.wait(), select(AFSK_TX.wait(), SSTV_TX.wait()), test).await {
            #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
            Either4::First(DspCmd::VoiceTest(on)) => {
                if let Decoder::C4fmVoice(voice, _) = &mut slot {
                    let voice = voice.get_mut();
                    if on && text_source != 0 && super::speech::test_source() == text_source {
                        // Reset output counters only after any old RX DMA and its IRQ are stopped.
                        audio::rx_play_stop();
                        voice.test_start();
                    } else {
                        super::speech::revoke();
                        voice.reset();
                    }
                }
                speech_playback.synced();
            }
            #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
            Either4::First(DspCmd::VoiceBits(bits)) => {
                if super::speech::test_source() == text_source && text_source != 0 {
                    if let Decoder::C4fmVoice(voice, _) = &mut slot {
                        if voice.get_mut().test_unit(bits) {
                            ferrite_core::c4voice::probe::RT950_C4FM_PROBE.input(embassy_time::Instant::now().as_ticks() as u32);
                        }
                    }
                }
            }
            #[cfg(feature = "bench")]
            Either4::First(DspCmd::PagerAudioTest(freq, baud)) => {
                replay = pagerbench::start(freq, baud, running, &mut slot, &mut dec);
            }
            Either4::First(DspCmd::SstvForce(vis)) => slot.sstv_force(vis, sstv_found),
            Either4::First(DspCmd::Beep { .. }) => {} // beeps are the BK4829's (SND-11)
            Either4::First(cmd) => {
                let was_flex = running == DecoderKind::Pager(ferrite_core::pagerrx::FLEX);
                match cmd {
                    DspCmd::Sstv(on) => sstv = on,
                    DspCmd::Acars(on) => acars = on,
                    DspCmd::Morse(on) => morse = on && cfg!(feature = "hacker"),
                    #[cfg(feature = "hacker")]
                    DspCmd::HfDigital { mode, run, reverse, source } => {
                        text_source = source;
                        text_generation = None;
                        #[cfg(feature = "dv-metadata")]
                        { digital_generation = None; }
                        hf_claim = match mode {
                            HfDigital::Off => Claim::None,
                            HfDigital::Rtty => Claim::Rtty { run, reverse },
                            HfDigital::Psk31 => Claim::Psk31(run),
                            #[cfg(feature = "dv-metadata")]
                            HfDigital::Dstar => Claim::Dstar(run),
                            #[cfg(feature = "dv-metadata")]
                            HfDigital::C4fm => Claim::C4fm(run),
                        };
                        #[cfg(feature = "c4fm-speech")]
                        {
                            super::speech::configure(if mode == HfDigital::C4fm { source } else { 0 });
                            speech_playback.synced();
                        }
                    }
                    DspCmd::Decoder(k) => aprs = k,
                    DspCmd::Pager(baud) => {
                        pager = baud;
                        pager_generation = None;
                    }
                    DspCmd::Audio(mode) => {
                        if mode != listen {
                            stream.set(mode);
                            if !was_flex { dec = decim(mode, running); }
                            // Starting/stopping a capture changes the resampler state. A
                            // metadata frame cannot span that discontinuity.
                            #[cfg(feature = "dv-metadata")]
                            { digital_generation = None; }
                        }
                        listen = mode;
                    }
                    DspCmd::Meter(on) => {
                        meter_on = on && cfg!(feature = "bench");
                        #[cfg(feature = "bench")]
                        {
                            meter = on.then_some(ferrite_core::rxmeter::FRESH);
                        }
                    }
                    DspCmd::Squelch(open) => {
                        if sq && !open {
                            tail = ferrite_core::msg::SQ_TAIL_MS / HALF_MS;
                        }
                        if open && !sq {
                            sq_at = Some(embassy_time::Instant::now());
                        }
                        sq = open;
                    }
                    _ => {}
                }
                let kind = if pager != 0 { DecoderKind::Pager(pager) } else { aprs };
                // SSTV-1: SSTV's decoder in the slot while its screen is open; the others back after
                // (`running` says Off meanwhile, so the decoder wanted is made again when SSTV lets go)
                // (`Decoder::set`: never built here, or this poll's frame holds a whole decoder)
                // ACARS-11: likewise ACARS's (SSTV first: the two screens are never open together)
                let claim = if sstv { Claim::Sstv } else if acars { Claim::Acars } else if morse { Claim::Morse } else { hf_claim };
                if claim != slot.claim() {
                    #[cfg(feature = "c4fm-speech")]
                    super::speech::revoke();
                    slot.set(claim, DecoderKind::Off);
                    running = DecoderKind::Off;
                }
                if claim == Claim::None && kind != running {
                    running = kind;
                    slot.set(Claim::None, kind);
                    pager_generation = None;
                }
                if (running == DecoderKind::Pager(ferrite_core::pagerrx::FLEX)) != was_flex {
                    dec = decim(listen, running);
                }
                // PWR-26.9: AFSK only while the APRS slot's squelch is open, and its tail; the pager decoder always
                let want = claim != Claim::None || kind != DecoderKind::Off && (kind != DecoderKind::Afsk || sq || tail != 0) || listen != 0 || meter_on;
                if want && !capturing {
                    clock::for_audio().await; // PWR-26.4: the speed first, never under a running capture
                    adc::init();
                    dec = decim(listen, running);
                    pager_generation = None;
                    // Acquisition cannot span an ADC stop/restart, even if its RF route stayed unchanged.
                    #[cfg(feature = "dv-metadata")]
                    { digital_generation = None; }
                    audio::capture_start();
                    if running == DecoderKind::Afsk {
                        CAPTURES.fetch_add(1, Relaxed);
                        since_cap = Some(0);
                    }
                    // PWR-26.9.1: how long after the squelch opened the capture started (the readback's `decode` line),
                    // to check it lands well inside a packet's TX delay
                    if let Some(at) = sq_at.take() {
                        let ms = at.elapsed().as_millis() as u32;
                        CAPTURE_MS.store(ms, Relaxed);
                        CAPTURE_MAX_MS.fetch_max(ms, Relaxed);
                    }
                } else if !want && capturing {
                    #[cfg(feature = "c4fm-speech")]
                    super::speech::revoke();
                    audio::capture_stop();
                }
                capturing = want;
                #[cfg(feature = "bench")]
                if replay.as_ref().is_some_and(|r| running != DecoderKind::Pager(r.baud) || !capturing) {
                    replay = None; // a new owner already reset the shared slot
                    pagerbench::interrupt();
                }
            }
            Either4::Second(half) => {
                #[cfg(feature = "c4fm-speech")]
                let speech_half_started = audio::ADC_AT.load(Relaxed);
                #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
                let receive_started = crate::hal::time::cycles();
                #[cfg(feature = "c4fm-speech")]
                speech_playback.sync(&mut slot);
                #[cfg(feature = "bench")]
                if let Some(r) = &mut replay {
                    #[cfg(feature = "c4fm-speech")]
                    super::speech::service_dac(&mut speech_playback, &mut slot, text_source);
                    if pagerbench::half(r, &mut dec, &mut slot) {
                        replay = None;
                        slot.set(Claim::None, running);
                        pager_generation = None;
                        dec = decim(listen, running);
                    }
                    continue;
                }
                // APRS-56.4: the half's wake and work times, bench builds only (decision 363)
                #[cfg(feature = "bench")]
                let (t0, mhz) = (crate::hal::time::cycles(), crate::hal::clock::mhz().max(1));
                #[cfg(feature = "bench")]
                WAKE_MAX_US.fetch_max(t0.wrapping_sub(crate::hal::audio::ADC_AT.load(Relaxed)) / mhz, Relaxed);
                // PWR-26.4: a capture that started at 24 MHz (the governor didn't answer in time) gets the build's
                // speed: stopped, the speed asked for, started again; looked at every 10 s.
                halves = halves.wrapping_add(1);
                // PWR-26.9: the squelch shut and its tail done: AFSK's capture stops (the build's speed may go)
                if tail != 0 {
                    tail -= 1;
                    if tail == 0 && !sq && running == DecoderKind::Afsk && listen == 0 && !meter_on {
                        #[cfg(feature = "c4fm-speech")]
                        super::speech::revoke();
                        audio::capture_stop();
                        capturing = false;
                        continue;
                    }
                }
                if halves.is_multiple_of(RECHECK_HALVES) && clock::is_low() && clock::AUDIO_RAISES.load(Relaxed) {
                    #[cfg(feature = "c4fm-speech")]
                    super::speech::revoke();
                    audio::capture_stop();
                    clock::for_audio().await;
                    dec = decim(listen, running);
                    pager_generation = None;
                    // Acquisition cannot span an ADC stop/restart, even if its RF route stayed unchanged.
                    #[cfg(feature = "dv-metadata")]
                    { digital_generation = None; }
                    audio::capture_start();
                    continue;
                }
                let base = half as usize * BLOCK_IN;
                let mut out = [0i16; BLOCK_OUT];
                let mut n = 0;
                let mut raw_block = ferrite_core::adcquality::Block::new();
                for s in &audio::ADC_BUF[base..base + BLOCK_IN] {
                    let s = s.load(Relaxed);
                    raw_block.push(s); // the exact raw samples below, before all digital processing
                    dec.push(s, |x| {
                        if n < BLOCK_OUT {
                            out[n] = x;
                            n += 1;
                        }
                    });
                }
                #[cfg(feature = "bench")]
                if let Some(m) = &mut meter {
                    for s in &audio::ADC_BUF[base..base + BLOCK_IN] {
                        if m.push(s.load(Relaxed)) {
                            let r = m.report;
                            METER.lock(|c| c.set(r));
                        }
                    }
                }
                // The speech the DAC played during this half is taken out of the samples first; only then is the
                // DAC serviced, because a refill replaces the codes that say what was played.
                #[cfg(feature = "c4fm-speech")]
                let speech_service_cycles = {
                    if n == BLOCK_OUT {
                        cancel(&mut echo, &mut echo_track, half as usize, &mut out);
                    }
                    super::speech::service_dac(&mut speech_playback, &mut slot, text_source)
                };
                let clips = raw_block.rails(); // same TERM-32.1 raw thresholds as before
                if clips != 0 {
                    AUDIO_CLIPS.fetch_add(clips, Relaxed);
                }
                peak = out[..n].iter().fold(peak, |p, &x| p.max((x as i32).abs()));
                lvl.0 = out[..n].iter().fold(lvl.0, |p, &x| p.max(x.unsigned_abs()));
                if halves.is_multiple_of(LVL_HALVES) {
                    lvl = (0, lvl.0);
                }
                if halves.is_multiple_of(PEAK_HALVES) {
                    AUDIO_PEAK.store(peak as u32, Relaxed);
                    peak = 0;
                }
                match &mut stream {
                    Stream::Off => {}
                    Stream::Listen { pack, sender, agc } => {
                        // LINK-13.8: scaled for the PC only, held while nothing is heard
                        let open = ferrite_core::rxaudio::unpack_source(crate::chan::AUDIO_SRC.load(Relaxed)).1 & ferrite_core::rxaudio::SQ_OPEN != 0;
                        let mut y = out;
                        // the AGC's steps are per 2 ms chunk (its release rate), whatever the half
                        for c in y[..n].chunks_mut(ferrite_core::rxlevel::CHUNK) {
                            agc.chunk(c, open);
                        }
                        AUDIO_GAIN.store(agc.gain() as u32, Relaxed);
                        let mut made = false;
                        for &x in &y[..n] {
                            pack.push(x, |b| {
                                AUDIO_MADE.fetch_add(1, Relaxed);
                                sender.block(b);
                                made = true;
                            });
                        }
                        if !made {
                            sender.drain(false); // decision 331: blocks left waiting go as soon as there's room
                        }
                    }
                    // LINK-13.9: the decoders' samples as they are (no gain)
                    #[cfg(feature = "bench")]
                    Stream::Raw(r) => r.chunk(&out[..n]),
                }
                #[cfg(feature = "hacker")]
                let accept = if text_source != 0 && hf_claim != Claim::None && slot.claim() == hf_claim {
                    use ferrite_core::audioout::{text_block, TextBlock};
                    let (route, generation) = super::hf_digital::source();
                    #[cfg(feature = "dv-metadata")]
                    let flat = matches!(hf_claim, Claim::Dstar(_) | Claim::C4fm(_));
                    #[cfg(not(feature = "dv-metadata"))]
                    let flat = false;
                    let actual = route.filter(|&(_, _, discriminator)| discriminator == flat).map_or(0, |(_, src, _)| src);
                    #[cfg(feature = "dv-metadata")]
                    let block = if matches!(hf_claim, Claim::Dstar(_) | Claim::C4fm(_)) {
                        ferrite_core::digital::audio_block(&mut digital_generation, text_source, actual, generation, audio::ADC_LATE.load(Relaxed))
                    } else { text_block(&mut text_generation, text_source, actual, generation) };
                    #[cfg(not(feature = "dv-metadata"))]
                    let block = text_block(&mut text_generation, text_source, actual, generation);
                    match block {
                        TextBlock::Skip => false,
                        TextBlock::Restart => {
                            #[cfg(feature = "c4fm-speech")]
                            super::speech::revoke();
                            #[cfg(feature = "dv-metadata")]
                            let reset = slot.reset_metadata();
                            #[cfg(not(feature = "dv-metadata"))]
                            let reset = false;
                            if !reset { slot.set(hf_claim, DecoderKind::Off); }
                            if reset { dec = decim(listen, running); }
                            false
                        }
                        TextBlock::Feed => true,
                    }
                } else {
                    true
                };
                #[cfg(not(feature = "hacker"))]
                let accept = true;
                let mut accept = accept;
                let (route, generation) = PAGER_ROUTE.lock(core::cell::Cell::get);
                let lost = audio::ADC_LATE.load(Relaxed);
                let mut raw_freq = None;
                if let DecoderKind::Pager(baud) = running {
                    use ferrite_core::pagerrx::{audio_block, AudioBlock};
                    let route = route.filter(|r| r.baud == baud);
                    match audio_block(&mut pager_generation, route.is_some(), generation, lost) {
                        AudioBlock::Wait => {
                            accept = false;
                        }
                        AudioBlock::Restart => {
                            // The first half may include samples from the old source.
                            dec = decim(listen, running); // prime the ADC centre from the new analog source
                            slot.set(Claim::None, running);
                            slot.set_pager_coupled(route.is_some_and(|r| r.coupled));
                            accept = false;
                            PAGER_RESTARTS.fetch_add(1, Relaxed);
                        }
                        AudioBlock::Feed => {}
                    }
                    {
                        let counter = if accept { &PAGER_BLOCKS } else { &PAGER_SKIPPED };
                        counter.fetch_add(1, Relaxed);
                    }
                    if accept { raw_freq = route.map(|r| r.freq); }
                }
                if let Some(raw) = raw_window.observe(raw_block, embassy_time::Instant::now().as_millis() as u32, raw_freq, generation, lost) {
                    RAW_ADC.lock(|c| c.set(raw));
                }
                #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
                let modem_started = crate::hal::time::cycles();
                if accept {
                    feed(&mut slot, &out[..n], lvl.0.max(lvl.1), &mut heard, &mut since_cap);
                }
                #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
                {
                    let modem_finished = crate::hal::time::cycles();
                    let mhz = clock::mhz().max(1);
                    ferrite_core::c4voice::probe::RT950_C4FM_PROBE.receive_parts(
                        receive_started.wrapping_sub(speech_half_started) / mhz,
                        modem_started.wrapping_sub(receive_started) / mhz,
                        modem_finished.wrapping_sub(modem_started) / mhz);
                    ferrite_core::c4voice::probe::RT950_C4FM_PROBE.pre_codec(
                        crate::hal::time::cycles().wrapping_sub(speech_half_started) / mhz);
                }
                #[cfg(feature = "c4fm-speech")]
                super::speech::synthesize(&mut speech_playback, &mut slot, text_source, speech_half_started, speech_service_cycles, accept);
                #[cfg(feature = "bench")]
                WORK_MAX_US.fetch_max(crate::hal::time::cycles().wrapping_sub(t0) / mhz, Relaxed);
            }
            Either4::Fourth(None) => {} // a stop with nothing playing
            #[cfg(not(all(feature = "tx", feature = "bench")))]
            Either4::Fourth(Some(never)) => match never {},
            #[cfg(all(feature = "tx", feature = "bench"))]
            Either4::Fourth(Some((g, eq))) => {
                #[cfg(feature = "c4fm-speech")]
                super::speech::revoke();
                if capturing {
                    audio::capture_stop();
                }
                play_test(g, eq).await;
                if capturing {
                    clock::for_audio().await;
                    dec = decim(listen, running);
                    pager_generation = None;
                    // Acquisition cannot span an ADC stop/restart, even if its RF route stayed unchanged.
                    #[cfg(feature = "dv-metadata")]
                    { digital_generation = None; }
                    audio::capture_start();
                }
            }
            Either4::Third(Either::Second(send)) => {
                #[cfg(feature = "c4fm-speech")]
                super::speech::revoke();
                // SSTV-5: the picture out of DAC1; the capture (SSTV's own, on its screen) back after
                if capturing {
                    audio::capture_stop();
                }
                let whole = play_sstv(send).await;
                if capturing {
                    clock::for_audio().await;
                    adc::init();
                    dec = decim(listen, running);
                    pager_generation = None;
                    // Acquisition cannot span an ADC stop/restart, even if its RF route stayed unchanged.
                    #[cfg(feature = "dv-metadata")]
                    { digital_generation = None; }
                    audio::capture_start();
                }
                SSTV_DONE.signal(whole);
                crate::chan::TERM_WAKE.signal(());
            }
            Either4::Third(Either::First(frame)) => {
                #[cfg(feature = "c4fm-speech")]
                super::speech::revoke();
                if capturing {
                    audio::capture_stop();
                }
                let whole = play(&frame).await;
                // PWR-26.9.1: a digipeater's copy comes back before the squelch's open reaches here (Alex, Nov 4,
                // clear: the speaker broke squelch on the echo, nothing framed): capture now, whatever the squelch.
                if running == DecoderKind::Afsk {
                    tail = tail.max(ferrite_core::msg::AFTER_TX_MS / HALF_MS);
                }
                let want = capturing || running == DecoderKind::Afsk;
                if want {
                    clock::for_audio().await;
                    if !capturing {
                        adc::init();
                    }
                    dec = decim(listen, running);
                    pager_generation = None;
                    // Acquisition cannot span an ADC stop/restart, even if its RF route stayed unchanged.
                    #[cfg(feature = "dv-metadata")]
                    { digital_generation = None; }
                    audio::capture_start();
                }
                capturing = want;
                AFSK_DONE.signal(whole);
                crate::chan::TERM_WAKE.signal(()); // the UI task's APRS unkeys now, not at its next 20 ms pass
            }
        }
    }
}

/// One frame out of DAC1: both halves filled, then each half refilled as it goes out; mid-scale after the last
/// sample, and stopped once that has played too.
async fn play(f: &Frame) -> bool {
    // The TX delay's flags first: the transmitter's key-up fits in them. FX.25 (APRS-45) when the frame asks for it.
    let cfg = afsk_tx_at(f.txdelay_10ms as u16 * 10, f.level);
    let mut enc = None;
    let mut m = uafsk::Modulator::from_bits(tx_bits(f.bytes(), f.fx25, &cfg, &mut enc), cfg);
    let fill = |half: usize, m: &mut uafsk::Modulator<TxBits>| -> bool {
        let mut more = true;
        for d in &audio::DAC_BUF[half * BLOCK_DAC..(half + 1) * BLOCK_DAC] {
            let s = if more { m.next() } else { None };
            more &= s.is_some();
            d.store(to_dac(s.unwrap_or(0)), Relaxed);
        }
        more
    };
    let mut more = fill(0, &mut m) && fill(1, &mut m);
    clock::for_audio().await; // PWR-26.4
    if AFSK_STOP.try_take().is_some() {
        return false;
    }
    audio::DAC_HALF.reset();
    audio::play_start();
    // After the modulator ends: one half of silence written, then wait for it to play.
    let mut tail = 2;
    while tail > 0 {
        let Either::Second(half) = select(AFSK_STOP.wait(), audio::DAC_HALF.wait()).await else { break };
        let half = half as usize;
        if more {
            more = fill(half, &mut m);
        } else {
            fill(half, &mut m);
            tail -= 1;
        }
    }
    audio::play_stop();
    tail == 0
}

/// SSTV-5: a picture to send, read from its slot a few rows ahead (the SPI flash, `part_read`: never inside the
/// sample loop) or drawn (the test card).
struct FlashPic {
    src: u8,
    call: [u8; 10],
    /// The stored picture's lines (SSTV-5.3: a shorter one repeats its last), and the rows skipped at the top
    /// (Robot 36's 240 from the middle of 256).
    lines: u16,
    skip: u16,
    rows: [[u8; ferrite_core::sstv::ROW_LEN]; 4],
    tag: [u16; 4],
}

impl FlashPic {
    fn new(s: &ferrite_core::sstv::Send, mode: &usstv::Mode) -> FlashPic {
        use ferrite_core::sstv::{slot_addr, Header, HEADER_LEN, LINES, TEST_CARD};
        let mut lines = LINES as u16;
        if s.src != TEST_CARD {
            let mut h = [0xFFu8; HEADER_LEN];
            lines = (crate::store::part_read(slot_addr(s.src), &mut h)).then(|| Header::decode(&h)).flatten().and_then(|h| h.lines).unwrap_or(LINES as u16).max(1);
        }
        // SSTV-5.3: the picture's own middle (a 256-line one sent in Robot 36 loses 8 at each end; a 240-line one none).
        let skip = lines.saturating_sub(mode.lines) / 2;
        // Fold the nested array before async lowering; constructing its rows at
        // runtime otherwise leaves a 2.5 KB copy in every DSP poll's stack frame.
        FlashPic { src: s.src, call: s.call, lines, skip, rows: const { [[0x80; ferrite_core::sstv::ROW_LEN]; 4] }, tag: [u16::MAX; 4] }
    }

    fn row_of(&self, y: usize) -> u16 {
        ((y as u16).saturating_add(self.skip)).min(self.lines - 1)
    }

    /// The rows frame `f` and the next use, read now if they aren't here.
    fn prefetch(&mut self, mode: &usstv::Mode, f: u16) {
        if self.src == ferrite_core::sstv::TEST_CARD {
            return;
        }
        let used = |f: u16| -> core::ops::Range<u16> {
            let l = mode.lines_of(f);
            match mode.layout {
                usstv::mode::Layout::Robot if f.is_multiple_of(2) => f..(f + 2).min(mode.lines),
                usstv::mode::Layout::Robot => f - 1..f + 1,
                _ => l,
            }
        };
        let (a, b) = (used(f), used((f + 1).min(mode.frames - 1)));
        let want = a.start.min(b.start)..a.end.max(b.end);
        for y in want.clone() {
            let r = self.row_of(y as usize);
            if self.tag.contains(&r) {
                continue;
            }
            let Some(k) = (0..4).find(|&k| !want.clone().any(|w| self.row_of(w as usize) == self.tag[k])) else { return };
            if crate::store::part_read(ferrite_core::sstv::row_addr(self.src, r), &mut self.rows[k]) {
                self.tag[k] = r;
            }
        }
    }
}

impl usstv::Picture for FlashPic {
    fn rgb(&mut self, x: usize, y: usize) -> (u8, u8, u8) {
        if self.src == ferrite_core::sstv::TEST_CARD {
            return ferrite_core::sstv::test_card(x, self.row_of(y) as usize, &self.call);
        }
        let r = self.row_of(y);
        match self.tag.iter().position(|&t| t == r) {
            Some(k) => usstv::color::from565(u16::from_le_bytes([self.rows[k][2 * x], self.rows[k][2 * x + 1]])),
            None => (128, 128, 128), // not read in time: grey
        }
    }
}

/// SSTV-5: a picture out of DAC1, VIS first, until it ends or [`SSTV_STOP`]; true when all of it went.
async fn play_sstv(s: ferrite_core::sstv::Send) -> bool {
    let Some(mode) = usstv::Mode::by_vis(s.vis) else { return false };
    let mut pic = FlashPic::new(&s, mode);
    let mut e = usstv::Encoder::new(mode, ferrite_core::audio::DAC_HZ, s.amp);
    SSTV_STOP.store(false, Relaxed);
    SSTV_FRAME.store(0, Relaxed);
    pic.prefetch(mode, 0);
    let fill = |half: usize, e: &mut usstv::Encoder, pic: &mut FlashPic, more: bool| -> bool {
        let mut more = more;
        for d in &audio::DAC_BUF[half * BLOCK_DAC..(half + 1) * BLOCK_DAC] {
            let x = if more { e.next(pic) } else { None };
            more &= x.is_some();
            d.store(to_dac(x.unwrap_or(0)), Relaxed);
        }
        more
    };
    let mut more = fill(0, &mut e, &mut pic, true);
    more = fill(1, &mut e, &mut pic, more);
    clock::for_audio().await; // PWR-26.4
    audio::DAC_HALF.reset();
    audio::play_start();
    let mut stopped = false;
    let mut tail = 2;
    while tail > 0 {
        let half = audio::DAC_HALF.wait().await as usize;
        if more && SSTV_STOP.load(Relaxed) {
            (more, stopped) = (false, true);
        }
        if more {
            pic.prefetch(mode, e.frame());
            SSTV_FRAME.store(e.frame() as u32, Relaxed);
        } else {
            tail -= 1;
        }
        more = fill(half, &mut e, &mut pic, more);
    }
    audio::play_stop();
    !stopped
}

/// TERM-33, TERM-34: the test signal out of DAC1 until [`TXTEST`] says stop (None); a new generator (Some) takes
/// over from the next half filled, DAC1 still running (the suite's steps). Each generator loops or ends in silence
/// by itself. Then a half of silence, and stopped once that has played. TERM-33.16: the samples through the
/// equaliser asked for (its 380-byte delay line lives here, in the DSP task's future: bench builds only).
#[cfg(all(feature = "tx", feature = "bench"))]
async fn play_test(mut g: ferrite_core::txtest::Gen, eq: ferrite_core::txeq::Eq) {
    use ferrite_core::txeq::Fir;
    let mut fir = Fir::new(eq);
    let fill = |half: usize, g: Option<&mut ferrite_core::txtest::Gen>, fir: &mut Fir| match g {
        Some(g) => {
            for d in &audio::DAC_BUF[half * BLOCK_DAC..(half + 1) * BLOCK_DAC] {
                d.store(to_dac(fir.run(g.sample())), Relaxed);
            }
        }
        None => {
            for d in &audio::DAC_BUF[half * BLOCK_DAC..(half + 1) * BLOCK_DAC] {
                d.store(to_dac(0), Relaxed);
            }
        }
    };
    fill(0, Some(&mut g), &mut fir);
    fill(1, Some(&mut g), &mut fir);
    clock::for_audio().await; // PWR-26.4
    audio::DAC_HALF.reset();
    audio::play_start();
    loop {
        use embassy_futures::select::{select, Either};
        match select(audio::DAC_HALF.wait(), TXTEST.wait()).await {
            Either::First(half) => fill(half as usize, Some(&mut g), &mut fir),
            Either::Second(Some((next, e))) => {
                g = next;
                if e != fir.eq() {
                    fir = Fir::new(e);
                }
            }
            Either::Second(None) => break,
        }
    }
    // Both halves silent, so whichever plays next is mid-scale; then off.
    for _ in 0..2 {
        let half = audio::DAC_HALF.wait().await as usize;
        fill(half, None, &mut fir);
    }
    audio::play_stop();
}
