//! The decoder slot. The radio runs one decoder at a time, so the active one lives in a single static of this
//! enum and every decoder shares its memory: the slot is as large as the largest. FT8/FT4 (uft48) and WSPR
//! (uwspr), about 12.75 KB each, join when their audio path is in (milestone 6); the budget below already holds
//! them.

use udsc::Receiver as Dsc;
use uafsk::Demodulator as Afsk;

#[cfg(feature = "dv-metadata")]
#[path = "afsk_slot.rs"]
mod afsk_slot;
#[cfg(feature = "dv-metadata")]
pub use afsk_slot::AfskSlot;

#[cfg(feature = "dv-metadata")]
#[path = "sstv_slot.rs"]
mod sstv_slot;
#[cfg(feature = "dv-metadata")]
pub use sstv_slot::SstvSlot;

#[path = "morse_slot.rs"]
mod morse_slot;
pub use morse_slot::MorseSlot;

#[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
#[path = "dstar_header_slot.rs"]
mod dstar_header_slot;
#[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
pub use dstar_header_slot::DstarHeaderSlot;

#[path = "pager_flex_calibration.rs"]
mod pager_flex_calibration;

/// Audio rate the DSP task feeds the decoders.
pub const RATE_HZ: u32 = 24_000;

/// RAM the slot may take: FT8's or WSPR's footprint.
pub const BUDGET: usize = 13 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HfDigital {
    #[default]
    Off,
    Rtty,
    Psk31,
    #[cfg(feature = "dv-metadata")]
    Dstar,
    #[cfg(feature = "dv-metadata")]
    C4fm,
}

impl HfDigital {
    pub const fn next_slot(self) -> Self {
        match self {
            Self::Off => Self::Rtty,
            Self::Rtty => Self::Psk31,
            #[cfg(not(feature = "dv-metadata"))]
            Self::Psk31 => Self::Off,
            #[cfg(feature = "dv-metadata")]
            Self::Psk31 => Self::Dstar,
            #[cfg(feature = "dv-metadata")]
            Self::Dstar => Self::C4fm,
            #[cfg(feature = "dv-metadata")]
            Self::C4fm => Self::Off,
        }
    }

    pub const fn metadata(self) -> bool {
        #[cfg(feature = "dv-metadata")]
        if matches!(self, Self::Dstar | Self::C4fm) { return true; }
        false
    }
}

#[allow(clippy::large_enum_variant)] // the slot is as large as its largest decoder by design
pub enum Decoder {
    Off,
    /// APRS and other 1200-baud AFSK packet (uaprs parses the frames).
    #[cfg(not(feature = "dv-metadata"))]
    Afsk(Afsk),
    #[cfg(feature = "dv-metadata")]
    Afsk(AfskSlot),
    /// Marine DSC, channel 70.
    Dsc(Dsc),
    /// Software paging from the tuned chip's demodulated FM audio.
    Flex(FlexRx, crate::pagerrx::Coupling),
    Pocsag(upocsag::Receiver<POCSAG_BYTES>, crate::pagerrx::Coupling),
    /// SSTV pictures (chapter 27a), while the SSTV screen is open.
    #[cfg(not(feature = "dv-metadata"))]
    Sstv(usstv::Decoder),
    #[cfg(feature = "dv-metadata")]
    Sstv(SstvSlot),
    /// ACARS (ACARS-11), while the ACARS screen is open and the radio tuned for it.
    Acars(crate::acarsrx::Demod),
    /// Morse in FM audio, while a personal build's reader is up (`hacker`).
    Morse(MorseSlot),
    #[cfg(feature = "hf-digital")]
    Rtty(crate::rtty::Rtty, u16, bool),
    #[cfg(feature = "hf-digital")]
    Psk31(crate::psk31::Rx, u16),
    #[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
    Dstar(DstarHeaderSlot, u16),
    #[cfg(feature = "dstar-data")]
    DstarData(crate::digital::dstar::Receiver, u16),
    #[cfg(all(feature = "dv-metadata", not(any(feature = "c4fm-speech", feature = "c4fm-data"))))]
    C4fm(uc4fm::Receiver, u16),
    /// C4FM's callsigns and position on the adaptive receiver, where the build has no speech.
    #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
    C4fmData(crate::digital::c4data::Receiver, u16),
    #[cfg(feature = "c4fm-speech")]
    C4fmVoice(crate::c4voice::Slot, u16),
}

/// The original transition-tracking modem and the board-calibrated 1600/2 modem
/// see the same ADC input. Both deliver into the normal pager channel.
pub struct FlexRx {
    primary: uflex::Demodulator<1, FLEX_TEXT, true>,
    calibrated: uflex::stream::Receiver,
    resampler: crate::rawaudio::Resamp,
    seen: FlexReports,
}

// A physical address slot occurs only once per frame. Both modems can recover it a few
// samples apart. Expire the identity after two frame periods even on an idle channel.
struct FlexReports {
    id: u16,
    remaining: u16,
    slots: [u32; 3],
}

impl FlexReports {
    fn frame(&mut self, cycle: u8, number: u8, found: &mut PagerSink<'_>) {
        let id = u16::from(cycle) * 128 + u16::from(number);
        if self.remaining == 0 || self.id != id {
            self.id = id;
            self.slots = [0; 3];
            found.send(Found::PagerFrame);
        }
        self.remaining = 60_000;
    }

    fn page(&mut self, m: &uflex::Page<'_>, found: &mut PagerSink<'_>) {
        let Some(page) = Page::flex(m) else {
            found.send(Found::FlexStage(FlexStage::Rejected(1)));
            return;
        };
        self.frame(m.at.cycle, m.at.frame, found);
        let index = usize::from(m.word_index);
        let mask = 1 << (index % 32);
        if self.slots[index / 32] & mask == 0 {
            self.slots[index / 32] |= mask;
            found.send(Found::Page(page));
        }
    }
}

/// A screen that takes the slot while it's open, the other decoders waiting (SSTV-1, ACARS-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    None,
    Sstv,
    Acars,
    Morse,
    #[cfg(feature = "hf-digital")]
    Rtty { run: u16, reverse: bool },
    #[cfg(feature = "hf-digital")]
    Psk31(u16),
    #[cfg(feature = "dv-metadata")]
    Dstar(u16),
    #[cfg(feature = "dv-metadata")]
    C4fm(u16),
}

/// What a decoder found, handed to the event bus.
pub enum Found<'a> {
    /// A deduplicated FLEX frame identity from either demodulator; not a validated page.
    PagerFrame,
    /// Passive stage evidence. Both demodulators may report the same RF frame.
    FlexStage(FlexStage),
    Page(Page),
    Frame(&'a [u8]),
    /// An FX.25 block, collected but not corrected (APRS-44): too slow for the DSP task, so the APRS task
    /// corrects it ([`uafsk::Fx25Block::decode`]).
    Fx25(&'a uafsk::Fx25Block),
    /// A frame heard but not decoded (APRS-56): its FCS failed on every slicer.
    Miss(&'a uafsk::Miss),
    Call(&'a udsc::Call<'a>),
    /// SSTV-2: a picture started (its VIS code), a line of it, or its end (whole or not).
    SstvStart(u8),
    SstvLine(u16, &'a [u16; usstv::mode::WIDTH]),
    SstvEnd(bool),
    /// ACARS-11: a frame's bytes after SOH, up to its CRC.
    Acars(&'a [u8], bool),
    /// An over of Morse as read.
    Over(&'a crate::morse::Over),
    /// One character from the HF decoder and the tuning session it belongs to.
    HfByte(u16, u8),
    /// A complete metadata snapshot. Protected fields passed their checksums; D-STAR
    /// message text has no over-air checksum. Queue overflow never splits a record.
    #[cfg(feature = "dv-metadata")]
    Digital(u16, crate::digital::Metadata),
}

/// Content-free diagnostic events; never an additional message-acceptance path.
#[derive(Clone, Copy)]
pub enum FlexStage {
    /// Primary demodulator read a valid FIW; its payload may still be incomplete.
    PrimaryFiw,
    /// Calibrated demodulator collected a whole frame, before parsing its phase.
    CalibratedFrame,
    Phase(uflex::Summary),
    /// Parser page attempts withheld by existing filters; excludes deduplication.
    Rejected(u8),
}

/// The SSTV decoder's lines, to the slot's caller.
struct SstvOut<'f, F: FnMut(Found)>(&'f mut F);

impl<F: FnMut(Found)> usstv::Sink for SstvOut<'_, F> {
    fn start(&mut self, mode: &'static usstv::Mode) {
        (self.0)(Found::SstvStart(mode.vis));
    }
    fn line(&mut self, y: u16, px: &[u16; usstv::mode::WIDTH]) {
        (self.0)(Found::SstvLine(y, px));
    }
    fn end(&mut self, complete: bool) {
        (self.0)(Found::SstvEnd(complete));
    }
}

impl Decoder {
    /// Reset a metadata modem in place after a discontinuity, without a decoder-sized temporary.
    #[cfg(feature = "dv-metadata")]
    pub fn reset_metadata(&mut self) -> bool {
        match self {
            #[cfg(not(feature = "dstar-data"))]
            Self::Dstar(d, _) => d.get_mut().reset(),
            #[cfg(feature = "dstar-data")]
            Self::DstarData(d, _) => d.reset(),
            #[cfg(not(any(feature = "c4fm-speech", feature = "c4fm-data")))]
            Self::C4fm(d, _) => d.reset(),
            #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
            Self::C4fmData(d, _) => d.reset(),
            #[cfg(feature = "c4fm-speech")]
            Self::C4fmVoice(d, _) => d.get_mut().reset(),
            _ => return false,
        }
        true
    }

    pub fn afsk() -> Self {
        #[cfg(feature = "dv-metadata")]
        { Decoder::Afsk(AfskSlot::new()) }
        #[cfg(not(feature = "dv-metadata"))]
        Decoder::Afsk(Afsk::new(uafsk::fsk::Config::new(RATE_HZ)))
    }


    pub fn dsc() -> Self {
        Decoder::Dsc(Dsc::new(uafsk::fsk::Config::new(RATE_HZ)))
    }

    pub fn sstv() -> Self {
        #[cfg(feature = "dv-metadata")]
        { Decoder::Sstv(SstvSlot::new()) }
        #[cfg(not(feature = "dv-metadata"))]
        Decoder::Sstv(usstv::Decoder::new(RATE_HZ))
    }

    /// Which screen has the slot now.
    pub fn claim(&self) -> Claim {
        match self {
            Decoder::Sstv(_) => Claim::Sstv,
            Decoder::Acars(_) => Claim::Acars,
            Decoder::Morse(_) => Claim::Morse,
            #[cfg(feature = "hf-digital")]
            Decoder::Rtty(_, run, reverse) => Claim::Rtty { run: *run, reverse: *reverse },
            #[cfg(feature = "hf-digital")]
            Decoder::Psk31(_, run) => Claim::Psk31(*run),
            #[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
            Decoder::Dstar(_, run) => Claim::Dstar(*run),
            #[cfg(feature = "dstar-data")]
            Decoder::DstarData(_, run) => Claim::Dstar(*run),
            #[cfg(all(feature = "dv-metadata", not(any(feature = "c4fm-speech", feature = "c4fm-data"))))]
            Decoder::C4fm(_, run) => Claim::C4fm(*run),
            #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
            Decoder::C4fmData(_, run) => Claim::C4fm(*run),
            #[cfg(feature = "c4fm-speech")]
            Decoder::C4fmVoice(_, run) => Claim::C4fm(*run),
            _ => Claim::None,
        }
    }

    /// Puts a new decoder in the slot: SSTV's or ACARS's while its screen has it (SSTV-1, ACARS-11), else `kind`. In a frame of its own:
    /// a decoder is built by value, as large as the slot, and built inline in the DSP task's poll it made that frame
    /// 12.9 KB on every poll, on top of what the DSP's interrupt preempts. Black faulted receiving SSTV (the stack ran
    /// into the statics, Nov 17, 2026); here the temporary (9.6 KB for SSTV's) is on the stack only while the slot
    /// changes, not on every block of audio.
    #[inline(never)]
    pub fn set(&mut self, claim: Claim, kind: crate::msg::DecoderKind) {
        use crate::msg::DecoderKind;
        #[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
        if let Self::C4fmVoice(voice, _) = self { voice.probe_cancel(); }
        *self = Decoder::Off; // the old one dropped first (nothing of it is kept)
        // ferrite#73: each kind built in a frame of its own, as large as that decoder: one frame for all held SSTV's
        // 11 KB for any change, APRS's on or off too, on top of whatever the DSP task's interrupt preempted.
        match (claim, kind) {
            (Claim::Sstv, _) => set_sstv(self),
            (Claim::Acars, _) => set_acars(self),
            (Claim::Morse, _) => set_morse(self),
            #[cfg(feature = "hf-digital")]
            (Claim::Rtty { run, reverse }, _) => set_rtty(self, run, reverse),
            #[cfg(feature = "hf-digital")]
            (Claim::Psk31(run), _) => set_psk31(self, run),
            #[cfg(feature = "dv-metadata")]
            (Claim::Dstar(run), _) => set_dstar(self, run),
            #[cfg(feature = "dv-metadata")]
            (Claim::C4fm(run), _) => set_c4fm(self, run),
            (Claim::None, DecoderKind::Off) => {}
            (Claim::None, DecoderKind::Afsk) => set_afsk(self),
            (Claim::None, DecoderKind::Dsc) => set_dsc(self),
            (Claim::None, DecoderKind::Pager(crate::pagerrx::FLEX)) => set_flex(self),
            (Claim::None, DecoderKind::Pager(baud @ (1200 | 2400))) => set_pocsag(self, baud),
            (Claim::None, DecoderKind::Pager(_)) => {}
        }
    }

    /// SSTV-2.5: a mode started by hand (its VIS code; 0 stops the picture being received).
    pub fn sstv_force(&mut self, vis: u8, mut found: impl FnMut(Found)) {
        if let Decoder::Sstv(d) = self {
            #[cfg(feature = "dv-metadata")]
            let d = d.get_mut();
            let mut out = SstvOut(&mut found);
            match usstv::Mode::by_vis(vis) {
                Some(m) => d.force(m, &mut out),
                None => d.stop(&mut out),
            }
        }
    }

    /// The Morse reader's tone (Hz) and whether it is keyed now; None for the others.
    pub fn tone(&self) -> Option<(u16, bool)> {
        match self {
            Decoder::Morse(d) => Some(d.tone()),
            _ => None,
        }
    }

    /// The AFSK demodulator's carrier detect: 1200-baud data heard now (APRS-56.4); false for the others.
    pub fn busy(&self) -> bool {
        matches!(self, Decoder::Afsk(d) if d.busy())
    }

    /// One block of audio. Each decoder in a frame of its own (ferrite#73): inline, the AFSK path that runs on
    /// every block while APRS listens carried SSTV's and ACARS's locals too, on the stack the DSP task's interrupt
    /// adds to whatever it preempts.
    #[inline]
    pub fn push(&mut self, block: &[i16], mut found: impl FnMut(Found)) {
        if let Decoder::Sstv(d) = self {
            #[cfg(feature = "dv-metadata")]
            let d = d.get_mut();
            push_sstv(d, block, &mut found);
        } else {
            self.push_other(block, &mut found);
        }
    }

    /// Feed audio with a separate handler for SSTV's start, lines and end. Its pixel decoder has a larger
    /// stack frame than the packet decoders: keeping its callback separate prevents unrelated packet queue
    /// copies from nesting under that frame. Both handlers are synchronous and called only for their events.
    #[inline]
    pub fn push_split_sstv(&mut self, block: &[i16], mut found: impl FnMut(Found), mut picture: impl FnMut(Found)) {
        if let Decoder::Sstv(d) = self {
            #[cfg(feature = "dv-metadata")]
            let d = d.get_mut();
            push_sstv(d, block, &mut picture);
        } else {
            self.push_other(block, &mut found);
        }
    }

    #[inline]
    fn push_other(&mut self, block: &[i16], found: &mut impl FnMut(Found)) {
        match self {
            Decoder::Off | Decoder::Sstv(_) => {}
            Decoder::Afsk(d) => {
                #[cfg(feature = "dv-metadata")]
                let d = d.get_mut();
                push_afsk(d, block, found);
            }
            Decoder::Dsc(d) => push_dsc(d, block, found),
            Decoder::Flex(..) | Decoder::Pocsag(..) => self.push_pager(block, found),
            Decoder::Acars(d) => push_acars(d, block, found),
            Decoder::Morse(d) => push_morse(d.get_mut(), block, found),
            #[cfg(feature = "hf-digital")]
            Decoder::Rtty(d, run, _) => push_rtty(d, *run, block, found),
            #[cfg(feature = "hf-digital")]
            Decoder::Psk31(d, run) => push_psk31(d, *run, block, found),
            #[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
            Decoder::Dstar(d, run) => push_dstar(d.get_mut(), *run, block, found),
            #[cfg(feature = "dstar-data")]
            Decoder::DstarData(d, run) => push_dstar_data(d, *run, block, found),
            #[cfg(all(feature = "dv-metadata", not(any(feature = "c4fm-speech", feature = "c4fm-data"))))]
            Decoder::C4fm(d, run) => d.push(block, |header| found(Found::Digital(*run, crate::digital::Metadata::C4fm(header)))),
            #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
            Decoder::C4fmData(d, run) => push_c4fm_data(d, *run, block, found),
            #[cfg(feature = "c4fm-speech")]
            Decoder::C4fmVoice(d, run) => push_c4fm_voice(d.get_mut(), *run, block, found),
        }
    }

    /// Shared by live reception and the ADC replay. Dispatching only when an event is found keeps one
    /// copy of each modem in flash. A pager test never needs the other decoder implementations.
    #[inline]
    pub fn push_pager<F: FnMut(Found)>(&mut self, block: &[i16], found: &mut F) {
        self.pager_block(block, PagerSink::new(found));
    }

    /// Feed demodulated 16 kHz PCM captured at the board resampler output. This uses
    /// the same acquisition, protected-word checks and page construction as live FLEX.
    #[cfg(any(feature = "bench", test))]
    pub fn push_flex_pcm16<F: FnMut(Found)>(&mut self, pcm: &[i16], found: &mut F) {
        if let Self::Flex(d, _) = self {
            let mut sink = PagerSink::new(found);
            for &x in pcm { d.calibrated_sample(x, &mut sink); }
        }
    }

    /// Select the input response immediately after arming a new pager decoder. EARO is
    /// AC-coupled. The alternate bench discriminator and flat-audio fixtures bypass the EQ.
    pub fn set_pager_coupled(&mut self, coupled: bool) {
        match self {
            Self::Flex(_, eq) | Self::Pocsag(_, eq) => eq.select(coupled),
            _ => {}
        }
    }

    #[inline(never)]
    fn pager_block(&mut self, block: &[i16], found: PagerSink<'_>) {
        match self {
            Decoder::Flex(d, eq) => push_flex(d, eq, block, found),
            Decoder::Pocsag(d, eq) => push_pocsag(d, eq, block, found),
            _ => {}
        }
    }
}

/// The digital voice receivers each in a frame of their own, as the other decoders are (ferrite#73): inline,
/// their locals sat in the caller's frame on every block, under SSTV's decoder too.
#[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
#[inline(never)]
fn push_dstar<F: FnMut(Found)>(d: &mut udstar::Receiver, run: u16, block: &[i16], found: &mut F) {
    d.push(block, |header| found(Found::Digital(run, crate::digital::Metadata::Dstar(header))));
}

#[cfg(feature = "dstar-data")]
#[inline(never)]
fn push_dstar_data<F: FnMut(Found)>(d: &mut crate::digital::dstar::Receiver, run: u16, block: &[i16], found: &mut F) {
    d.push(block, |call| found(Found::Digital(run, crate::digital::Metadata::DstarCall(call))));
}

#[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
#[inline(never)]
fn push_c4fm_data<F: FnMut(Found)>(d: &mut crate::digital::c4data::Receiver, run: u16, block: &[i16], found: &mut F) {
    d.push(block, |call| found(Found::Digital(run, crate::digital::Metadata::C4fmCall(call))));
}

#[cfg(feature = "c4fm-speech")]
#[inline(never)]
fn push_c4fm_voice<F: FnMut(Found)>(d: &mut crate::c4voice::Voice, run: u16, block: &[i16], found: &mut F) {
    d.push(block, |header| found(Found::Digital(run, crate::digital::Metadata::C4fm(header))));
}

#[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
#[inline(never)]
fn set_dstar(slot: &mut Decoder, run: u16) {
    // A nonzero discriminator-path field plus a dynamic run made a whole-slot temporary.
    *slot = Decoder::Dstar(DstarHeaderSlot::new(), run);
    if let Decoder::Dstar(receiver, _) = slot { let _ = receiver.get_mut(); }
}

#[cfg(feature = "dstar-data")]
#[inline(never)]
fn set_dstar(slot: &mut Decoder, run: u16) {
    *slot = Decoder::DstarData(const { crate::digital::dstar::Receiver::new() }, run);
}

#[cfg(all(feature = "dv-metadata", not(any(feature = "c4fm-speech", feature = "c4fm-data"))))]
#[inline(never)]
fn set_c4fm(slot: &mut Decoder, run: u16) {
    *slot = Decoder::C4fm(const { uc4fm::Receiver::new() }, run);
}

#[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
#[inline(never)]
fn set_c4fm(slot: &mut Decoder, run: u16) {
    *slot = Decoder::C4fmData(const { crate::digital::c4data::Receiver::new() }, run);
}

#[cfg(feature = "c4fm-speech")]
#[inline(never)]
fn set_c4fm(slot: &mut Decoder, run: u16) {
    *slot = Decoder::C4fmVoice(const { crate::c4voice::Slot::new() }, run);
    if let Decoder::C4fmVoice(voice, _) = slot {
        let voice = voice.get_mut();
        #[cfg(feature = "rx-audio-probe")]
        voice.rf_probe_start();
        #[cfg(not(feature = "rx-audio-probe"))]
        let _ = voice;
    }
}

/// The live receiver and the ADC replay share the pager modem code. A direct function pointer
/// keeps its event callback callable from the DSP interrupt without fetching a trait vtable from slow flash.
struct PagerSink<'a> {
    state: *mut (),
    emit: unsafe fn(*mut (), Found),
    borrow: core::marker::PhantomData<&'a mut ()>,
}

impl<'a> PagerSink<'a> {
    fn new<F: FnMut(Found)>(state: &'a mut F) -> Self {
        unsafe fn emit<F: FnMut(Found)>(state: *mut (), event: Found) {
            // SAFETY: new pairs this monomorphized callback with its exact F. The sink holds
            // the exclusive borrow until the last callback returns.
            unsafe { (&mut *state.cast::<F>())(event) };
        }
        Self { state: (state as *mut F).cast(), emit: emit::<F>, borrow: core::marker::PhantomData }
    }

    fn send(&mut self, event: Found) {
        // SAFETY: the state and callback are paired in new and cannot be replaced by callers.
        unsafe { (self.emit)(self.state, event) };
    }
}

#[inline(never)]
fn set_sstv(d: &mut Decoder) {
    #[cfg(feature = "dv-metadata")]
    { *d = Decoder::Sstv(const { SstvSlot::new() }); }
    #[cfg(not(feature = "dv-metadata"))]
    { *d = const { Decoder::Sstv(usstv::Decoder::dormant()) }; }
    if let Decoder::Sstv(sstv) = d {
        #[cfg(feature = "dv-metadata")]
        let _ = sstv.get_mut();
        #[cfg(not(feature = "dv-metadata"))]
        sstv.arm(RATE_HZ);
    }
}

#[inline(never)]
fn set_flex(slot: &mut Decoder) {
    const { assert!(RATE_HZ == 24_000) };
    const { assert!(pager_flex_calibration::NORMAL.valid()) };
    *slot = Decoder::Flex(FlexRx {
        primary: uflex::Demodulator::new(RATE_HZ),
        calibrated: uflex::stream::Receiver::dormant(),
        resampler: crate::rawaudio::Resamp::new(crate::rawaudio::MODE_16K),
        seen: FlexReports { id: 0, remaining: 0, slots: [0; 3] },
    }, crate::pagerrx::Coupling::normal());
    if let Decoder::Flex(d, _) = slot {
        d.calibrated.arm(&pager_flex_calibration::NORMAL);
    }
}

#[inline(never)]
fn set_pocsag(slot: &mut Decoder, baud: u16) {
    *slot = Decoder::Pocsag(upocsag::Receiver::at_baud(RATE_HZ, baud), crate::pagerrx::Coupling::normal());
}

#[inline(never)]
fn push_flex(d: &mut FlexRx, eq: &mut crate::pagerrx::Coupling, block: &[i16], mut found: PagerSink<'_>) {
    for &x in block {
        d.primary.push(eq.sample(x), |e| match e {
            uflex::Event::Frame(f) => {
                found.send(Found::FlexStage(FlexStage::PrimaryFiw));
                d.seen.frame(f.cycle, f.frame, &mut found);
            }
            uflex::Event::Page(p) => d.seen.page(p, &mut found),
            uflex::Event::Phase(summary) => found.send(Found::FlexStage(FlexStage::Phase(summary))),
        });
        if let Some(pcm) = d.resample(x) {
            d.calibrated_sample(pcm, &mut found);
        }
    }
}

impl FlexRx {
    #[inline]
    fn resample(&mut self, x: i16) -> Option<i16> {
        // LINK-13.9 mode 3 rounds and clips to 12 bits before the host aligns it to i16.
        self.resampler.push(x).map(|acc| crate::rawaudio::to12(acc).0 << 4)
    }

    #[inline]
    fn calibrated_sample(&mut self, x: i16, found: &mut PagerSink<'_>) {
        self.seen.remaining = self.seen.remaining.saturating_sub(1);
        if let Some(frame) = self.calibrated.push(x) {
            found.send(Found::FlexStage(FlexStage::CalibratedFrame));
            self.seen.frame(frame.cycle, frame.number, found);
            let mut passed = 0u8;
            let summary = frame.pages(&mut [0; FLEX_TEXT], |p| {
                passed += 1;
                self.seen.page(p, found);
            });
            found.send(Found::FlexStage(FlexStage::Phase(summary)));
            let withheld = summary.pages.saturating_sub(passed);
            if withheld != 0 { found.send(Found::FlexStage(FlexStage::Rejected(withheld))); }
        }
    }
}

#[inline(never)]
fn push_pocsag(d: &mut upocsag::Receiver<POCSAG_BYTES>, eq: &mut crate::pagerrx::Coupling, block: &[i16], mut found: PagerSink<'_>) {
    for &x in block {
        d.push(eq.sample(x), |m| {
            // Noise can resemble a sync followed by a correctable word. Require two independently
            // exact words (address/data) and no uncorrectable message words for the fallback.
            if m.exact_words >= 2 && m.errors == 0 && m.bits() != 0 {
                found.send(Found::Page(Page::from(m)));
            }
        });
    }
}

#[inline(never)]
fn set_acars(d: &mut Decoder) {
    *d = Decoder::Acars(crate::acarsrx::Demod::new(RATE_HZ));
}

#[inline(never)]
fn set_morse(d: &mut Decoder) {
    // Only the typed Morse payload is copied, with no whole-enum stack or flash template.
    *d = Decoder::Morse(MorseSlot::new());
    if let Decoder::Morse(slot) = d { let _ = slot.get_mut(); }
}

#[inline(never)]
fn set_afsk(d: &mut Decoder) {
    #[cfg(feature = "dv-metadata")]
    {
        *d = Decoder::Afsk(AfskSlot::new());
        if let Decoder::Afsk(slot) = d { let _ = slot.get_mut(); }
    }
    #[cfg(not(feature = "dv-metadata"))]
    { *d = const { Decoder::Afsk(Afsk::new(uafsk::fsk::Config::new(RATE_HZ))) }; }
}

#[inline(never)]
fn set_dsc(d: &mut Decoder) {
    *d = Decoder::dsc();
}

#[cfg(feature = "hf-digital")]
#[inline(never)]
fn set_rtty(d: &mut Decoder, run: u16, reverse: bool) {
    *d = Decoder::Rtty(crate::rtty::Rtty::with_center(crate::rtty::CENTER_HZ, reverse), run, reverse);
}

#[cfg(feature = "hf-digital")]
#[inline(never)]
fn set_psk31(d: &mut Decoder, run: u16) {
    *d = Decoder::Psk31(crate::psk31::Rx::new(), run);
}

#[inline(never)]
fn push_afsk<F: FnMut(Found)>(d: &mut Afsk, block: &[i16], found: &mut F) {
    block.iter().for_each(|&x| d.push(x, |f| found(Found::Frame(f))));
    // The demodulator's one block buffer: handed over (the DSP task copies it into APRS_RX's slot, which a plain
    // frame's size already sets), then freed for the next tag.
    if let Some(b) = d.pending_fx25() {
        found(Found::Fx25(b));
        d.release_fx25();
    }
    if let Some(m) = d.take_miss() {
        found(Found::Miss(&m)); // a miss's window (32 bits) is longer than a block: one at most
    }
}

#[inline(never)]
fn push_dsc<F: FnMut(Found)>(d: &mut Dsc, block: &[i16], found: &mut F) {
    block.iter().for_each(|&x| d.push(x, |c| found(Found::Call(c))));
}

#[inline(never)]
fn push_sstv<F: FnMut(Found)>(d: &mut usstv::Decoder, block: &[i16], found: &mut F) {
    d.feed(block, &mut SstvOut(found));
}

#[inline(never)]
fn push_acars<F: FnMut(Found)>(d: &mut crate::acarsrx::Demod, block: &[i16], found: &mut F) {
    #[cfg(all(target_os = "none", feature = "bench"))]
    d.feed(block, |f| found(Found::Acars(f, false)));
    #[cfg(not(all(target_os = "none", feature = "bench")))]
    d.feed_marked(block, |f, recovered| found(Found::Acars(f, recovered)));
}

#[inline(never)]
fn push_morse<F: FnMut(Found)>(d: &mut crate::morse::Morse, block: &[i16], found: &mut F) {
    d.feed(block, |o| found(Found::Over(o)));
}

#[cfg(feature = "hf-digital")]
#[inline(never)]
fn push_rtty<F: FnMut(Found)>(d: &mut crate::rtty::Rtty, run: u16, block: &[i16], found: &mut F) {
    d.feed(block, |b| found(Found::HfByte(run, b)));
}

#[cfg(feature = "hf-digital")]
#[inline(never)]
fn push_psk31<F: FnMut(Found)>(d: &mut crate::psk31::Rx, run: u16, block: &[i16], found: &mut F) {
    for &sample in block {
        if let Some(byte) = d.push(sample) {
            found(Found::HfByte(run, byte));
        }
    }
}

const _: () = assert!(core::mem::size_of::<Decoder>() <= BUDGET);
// The installed speech image used 6,944 bytes for this shared slot. Keep that
// tighter target bound when changing its modem or typed initializers.
#[cfg(all(feature = "c4fm-speech", target_pointer_width = "32"))]
const _: () = assert!(core::mem::size_of::<Decoder>() <= 6944);

/// Three native event bodies. The journal geometry stays the same.
pub const PAGE_TEXT: usize = if cfg!(all(target_os = "none", feature = "bench")) { 64 } else { 192 };
pub(crate) const POCSAG_BYTES: usize = if PAGE_TEXT == 64 { 80 } else { 172 };
// FLEX packs three characters per word. Allow the decoder to remove up to
// two ETX/NUL fill characters before deciding whether the text fits.
const FLEX_TEXT: usize = PAGE_TEXT + 2;
/// The largest capcode: POCSAG addresses are 21 bits.
pub const CAPCODE_MAX: u32 = (1 << 21) - 1;

/// A decoded page, small enough to cross from the DSP task to the UI task (DEC-4, DEC-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// The 21-bit address (capcode).
    pub capcode: u32,
    pub baud: u16,
    /// Function bits, 0-3.
    pub function: u8,
    /// Read as numeric characters (else 7-bit text).
    pub numeric: bool,
    pub len: u8,
    pub text: [u8; PAGE_TEXT],
    pub truncated: bool,
}

impl Page {
    fn flex(m: &uflex::Page<'_>) -> Option<Self> {
        // The checksum covers every codeword, including text beyond the UI's bounded field.
        // Only the short numeric vector or a tone has no separate message checksum.
        if m.errors != 0 || !matches!((m.checked, m.vector), (Some(true), _) | (None, 2)) {
            return None;
        }
        let numeric = match m.kind {
            // The inbox owns one whole page. A later fragment has no addressable record to
            // append to, so a piece of a multi-frame message cannot stand in for the whole.
            uflex::Kind::Alpha if m.fragment.is_some_and(|f| f.first() && !f.more) => false,
            uflex::Kind::Tone => false,
            uflex::Kind::Numeric => true,
            _ => return None,
        };
        let capcode = m.address.capcode()?.try_into().ok()?;
        let truncated = m.truncated || m.text.len() > PAGE_TEXT;
        let mut page = Page { capcode, baud: crate::pagerrx::FLEX, function: 0, numeric, len: 0, truncated, text: [0; PAGE_TEXT] };
        for (&ch, dest) in m.text.iter().zip(page.text.iter_mut()) {
            *dest = if (0x20..0x7f).contains(&ch) { ch } else { b' ' };
            page.len += 1;
        }
        Some(page)
    }

    /// A message's text, read the way it most likely is (DEC-4.1): as 7-bit characters when nine in ten of them are
    /// printable (the padding senders end with, NUL, ETX and EOT, left out), else as numeric digits. Function 0 is
    /// numeric by convention, so there a clean digit reading (digits, space, '-' and '.' only) still wins; but many
    /// networks send text on function 0 too (fire and CAD pages, the sigid test pages), and going by the function
    /// bits alone showed those as digits and U, [ and ]. A tone-only page has no text.
    pub fn from(m: &upocsag::Message) -> Page {
        let mut p = Page { capcode: m.address, baud: m.baud, function: m.function, numeric: false, len: 0, truncated: m.truncated, text: [0; PAGE_TEXT] };
        let (mut n, mut ok, mut pad) = (0usize, 0usize, 0usize);
        for c in m.alpha() {
            n += 1;
            let printable = (0x20..0x7F).contains(&c);
            ok += printable as usize;
            pad = if matches!(c, 0 | 3 | 4) { pad + 1 } else { 0 };
        }
        let n = n - pad.min(n); // the trailing padding isn't the message
        let digits = m.numeric().filter(|&c| c != b' ').all(|c| c.is_ascii_digit() || c == b'-' || c == b'.');
        let text = n > 0 && ok * 10 >= n * 9;
        let mut put = |c: u8| {
            if (p.len as usize) < PAGE_TEXT {
                p.text[p.len as usize] = c;
                p.len += 1;
            } else if PAGE_TEXT > 64 && c != b' ' {
                p.truncated = true;
            }
        };
        // function 0 is numeric by convention: text only when the digits aren't clean; the others text first
        if text && (m.function != 0 || !digits) {
            m.alpha().filter(|c| (0x20..0x7F).contains(c)).for_each(&mut put);
        } else {
            p.numeric = true;
            m.numeric().for_each(&mut put);
        }
        while p.len > 0 && p.text[p.len as usize - 1] == b' ' {
            p.len -= 1; // numeric pages end padded with spaces
        }
        p
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.len as usize]
    }
}

#[cfg(test)]
#[path = "afsk_slot_tests.rs"]
mod afsk_slot_tests;

#[cfg(test)]
#[path = "sstv_slot_tests.rs"]
mod sstv_slot_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_sstv_preserves_every_event_and_pixel() {
        use std::vec::Vec;
        #[derive(Debug, PartialEq)]
        enum PictureEvent {
            Start(u8),
            Line(u16, [u16; usstv::mode::WIDTH]),
            End(bool),
        }
        fn take(event: Found<'_>, out: &mut Vec<PictureEvent>) {
            out.push(match event {
                Found::SstvStart(vis) => PictureEvent::Start(vis),
                Found::SstvLine(y, pixels) => PictureEvent::Line(y, *pixels),
                Found::SstvEnd(whole) => PictureEvent::End(whole),
                _ => panic!("non-picture event from SSTV"),
            });
        }
        struct Card;
        impl usstv::Picture for Card {
            fn rgb(&mut self, x: usize, y: usize) -> (u8, u8, u8) {
                ((x * 255 / usstv::mode::WIDTH) as u8, y as u8, 128)
            }
        }
        let mode = &usstv::mode::ROBOT36;
        let mut encoder = usstv::Encoder::new(mode, RATE_HZ, 8000);
        let mut card = Card;
        let mut audio = std::vec![0; RATE_HZ as usize / 2];
        while let Some(sample) = encoder.next(&mut card) { audio.push(sample); }
        audio.extend([0; RATE_HZ as usize / 2]);
        let (mut ordinary, mut split) = (Decoder::sstv(), Decoder::sstv());
        let (mut expected, mut actual) = (Vec::new(), Vec::new());
        for block in audio.chunks(192) {
            ordinary.push(block, |event| take(event, &mut expected));
            split.push_split_sstv(block, |_| panic!("SSTV reached packet handler"), |event| take(event, &mut actual));
        }
        assert_eq!(actual, expected);
        assert_eq!(actual.first(), Some(&PictureEvent::Start(mode.vis)));
        assert_eq!(actual.last(), Some(&PictureEvent::End(true)));
        assert_eq!(actual.iter().filter(|e| matches!(e, PictureEvent::Line(..))).count(), mode.lines as usize);
    }

    #[test]
    fn flex_standalone_input_matches_packed_raw_audio_sample_for_sample() {
        use crate::{audio::Decim, rawaudio::{unpack2, Packer, BLOCK, MODE_16K}};
        use std::vec::Vec;
        let mut slot = Decoder::Off;
        slot.set(Claim::None, crate::msg::DecoderKind::Pager(crate::pagerrx::FLEX));
        let Decoder::Flex(rx, _) = &mut slot else { panic!("FLEX not armed") };
        let mut decimator = Decim::wide();
        let mut cable = Packer::new(MODE_16K);
        let (mut standalone, mut recorded) = (Vec::new(), Vec::new());
        let mut seed = 1u32;
        for i in 0..3 * BLOCK * 32 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let adc = match i % 128 {
                0..=15 => 0,
                16..=31 => 4095,
                _ => (seed >> 20) as u16,
            };
            decimator.push(adc, |x| {
                standalone.extend(rx.resample(x));
                cable.push(x, |block| {
                    for pair in block.bytes.chunks_exact(3) {
                        let (a, b) = unpack2(pair);
                        recorded.extend_from_slice(&[a << 4, b << 4]);
                    }
                });
            });
        }
        assert_eq!(standalone.len(), BLOCK * 32);
        assert_eq!(standalone, recorded);
    }

    #[test]
    fn flex_route_restart_discards_partial_page_and_accepts_next_whole_frame() {
        use uflex::encode::{frame, phase, Content, Msg};
        let message = Msg { address: uflex::Address::from_capcode(12345).unwrap(), content: Content::alpha(b"ROUTE TEST") };
        let words = phase(&[message]).unwrap();
        let mut pcm = std::vec![0; 600];
        frame(uflex::Mode::S1600L2, 5, 17, &[words], |level| {
            pcm.extend([if level >= 2 { 8_000 } else { -8_000 }; 15]);
        });
        pcm.extend([0; 600]);
        let kind = crate::msg::DecoderKind::Pager(crate::pagerrx::FLEX);
        let mut slot = Decoder::Off;
        slot.set(Claim::None, kind);
        slot.set_pager_coupled(false);
        let (head, tail) = pcm.split_at(pcm.len() / 2);
        let reject = |f: Found<'_>| assert!(!matches!(f, Found::Page(_)), "partial frame reached inbox");
        for chunk in head.chunks(192) { slot.push(chunk, reject); }
        slot.set(Claim::None, kind);
        slot.set_pager_coupled(false);
        for chunk in tail.chunks(192) { slot.push(chunk, reject); }
        let mut pages = std::vec::Vec::new();
        for chunk in pcm.chunks(192) {
            slot.push_split_sstv(chunk, |f| { if let Found::Page(page) = f { pages.push(page); } },
                |_| panic!("pager reached picture handler"));
        }
        assert_eq!(pages.len(), 1);
        assert_eq!((pages[0].capcode, pages[0].text()), (12345, &b"ROUTE TEST"[..]));
    }

    #[test]
    fn flex_fill_does_not_truncate_an_exact_fit() {
        use uflex::encode::{frame, phase, Content, Msg};
        let address = uflex::Address::from_capcode(12345).unwrap();
        let text = [b'X'; PAGE_TEXT + 3];
        for len in PAGE_TEXT - 2..=PAGE_TEXT + 3 {
            let words = phase(&[Msg { address, content: Content::alpha(&text[..len]) }]).unwrap();
            for calibrated in [false, true] {
                let mut slot = Decoder::Off;
                slot.set(Claim::None, crate::msg::DecoderKind::Pager(crate::pagerrx::FLEX));
                slot.set_pager_coupled(false);
                let mut got = None;
                let mut take = |event: Found<'_>| {
                    if let Found::Page(p) = event { assert!(got.replace(p).is_none()); }
                };
                if calibrated {
                    let Decoder::Flex(rx, _) = &mut slot else { unreachable!() };
                    let mut taps = [0; 33];
                    taps[16] = 64;
                    rx.calibrated.arm(&uflex::stream::Calibration { taps_q7: taps, bias: 0, samples_per_symbol_q16: 10 << 16 });
                    let mut sink = PagerSink::new(&mut take);
                    for _ in 0..361 { rx.calibrated_sample(0, &mut sink); }
                    frame(uflex::Mode::S1600L2, 4, 12, &[words], |level| {
                        for _ in 0..10 { rx.calibrated_sample(if level != 0 { 20_000 } else { -20_000 }, &mut sink); }
                    });
                    for _ in 0..80 { rx.calibrated_sample(0, &mut sink); }
                } else {
                    frame(uflex::Mode::S1600L2, 4, 12, &[words], |level| {
                        slot.push(&[if level >= 2 { 8000 } else { -8000 }; 15], &mut take);
                    });
                    slot.push(&[0; 192], take);
                }
                let page = got.expect("synthetic FLEX page");
                assert_eq!(page.text(), &text[..len.min(PAGE_TEXT)]);
                assert_eq!(page.truncated, len > PAGE_TEXT, "len {len}, calibrated {calibrated}");
            }
        }
    }

    #[test]
    fn flex_pager_checks_the_entire_message_before_truncating_for_display() {
        use uflex::encode::{frame, phase, Content, Msg};
        let message = [b'A'; PAGE_TEXT + 24];
        let mut changed = message;
        *changed.last_mut().unwrap() = b'B';
        let words = |text: &[u8]| phase(&[Msg { address: uflex::Address::from_capcode(12345).unwrap(),
            content: Content::alpha(text) }]).unwrap();
        let clean = words(&message);
        let other = words(&changed);
        let mut wrong = clean;
        // Alter one payload word beyond the display cut-off, leaving the original checksum.
        let last = clean.iter().zip(other.iter()).rposition(|(a, b)| a != b).unwrap();
        wrong[last] = other[last];
        for (words, valid) in [(clean, true), (wrong, false)] {
            let mut slot = Decoder::Off;
            slot.set(Claim::None, crate::msg::DecoderKind::Pager(crate::pagerrx::FLEX));
            slot.set_pager_coupled(false); // the frame generator supplies flat discriminator levels
            let mut got = None;
            let mut frames = 0;
            let mut stages = crate::msg::FlexStages::ZERO;
            let mut take = |event: Found<'_>| match event {
                Found::Page(page) => assert!(got.replace(page).is_none(), "both paths delivered the same page"),
                Found::PagerFrame => frames += 1,
                Found::FlexStage(stage) => stages.record(stage),
                _ => {}
            };
            frame(uflex::Mode::S1600L2, 5, 17, &[words], |level| {
                let sample = if level >= 2 { 8000 } else { -8000 };
                slot.push(&[sample; 15], &mut take);
            });
            slot.push(&[0; 192], take);
            assert_eq!(frames, 1);
            assert_eq!(stages.primary_fiw, 1, "FIW detection is counted before frame deduplication");
            assert!(stages.read > 0, "the completed phase summary is observable");
            assert_eq!(stages.rejected > 0, !valid, "the existing checksum gate explains rejected attempts");
            assert_eq!(got.is_some(), valid);
            if let Some(page) = got {
                assert_eq!(page.capcode, 12345);
                assert!(page.truncated);
                assert_eq!(page.text(), &message[..PAGE_TEXT]);
            }
        }
        // Each fragment can have a valid checksum in isolation.
        for (number, more, display) in [(3, true, false), (0, false, false), (3, false, true)] {
            let message = uflex::Page {
                at: uflex::At { mode: uflex::Mode::S1600L2, cycle: 5, frame: 17, phase: uflex::Phase::A },
                address: uflex::Address::from_capcode(12345).unwrap(), word_index: 1, priority: false,
                kind: uflex::Kind::Alpha, vector: 5, text: b"TEST",
                fragment: Some(uflex::Fragment { number, more, message: 1 }),
                number: None, checked: Some(true), errors: 0, truncated: false,
            };
            assert_eq!(Page::flex(&message).is_some(), display);
        }
    }

    #[test]
    fn flex_stage_calibrated_attempts_preserve_dedup_and_rejections() {
        use uflex::encode::{frame, phase, Content, Msg};
        let address = uflex::Address::from_capcode(12345).unwrap();
        let words = phase(&[
            Msg { address, content: Content::alpha(b"VALID STAGE TEST") },
            Msg { address, content: Content::Tone }, // existing calibrated filter withholds checksumless tone
            Msg { address, content: Content::Alpha { text: b"FRAGMENT", fragment: 3, more: true, number: 1 } },
        ]).unwrap();
        let mut pcm = std::vec![0; 361];
        frame(uflex::Mode::S1600L2, 4, 12, &[words], |level| {
            pcm.extend([if level != 0 { 20_000 } else { -20_000 }; 10]);
        });
        pcm.extend([0; 80]);
        let mut slot = Decoder::Off;
        slot.set(Claim::None, crate::msg::DecoderKind::Pager(crate::pagerrx::FLEX));
        let Decoder::Flex(rx, _) = &mut slot else { unreachable!() };
        let mut taps = [0; 33];
        taps[16] = 64;
        rx.calibrated.arm(&uflex::stream::Calibration { taps_q7: taps, bias: 0, samples_per_symbol_q16: 10 << 16 });
        let mut stages = crate::msg::FlexStages::ZERO;
        let (mut headers, mut pages) = (0, 0);
        let mut take = |event: Found<'_>| match event {
            Found::FlexStage(stage) => stages.record(stage),
            Found::PagerFrame => headers += 1,
            Found::Page(page) => { pages += 1; assert_eq!(page.text(), b"VALID STAGE TEST"); }
            _ => {}
        };
        let mut sink = PagerSink::new(&mut take);
        // Model the primary FIW arriving before the calibrated receiver's complete frame.
        sink.send(Found::FlexStage(FlexStage::PrimaryFiw));
        rx.seen.frame(4, 12, &mut sink);
        for _ in 0..2 { for &sample in &pcm { rx.calibrated_sample(sample, &mut sink); } }
        assert_eq!((headers, pages), (1, 1), "stage attempts must not change existing deduplication");
        assert_eq!((stages.primary_fiw, stages.calibrated_frames, stages.read), (1, 2, 2));
        assert_eq!(stages.rejected, 4, "two existing withheld page attempts per calibrated frame, not duplicate valid pages");
        assert_eq!((stages.bad_words, stages.lost_entries, stages.unreadable), (0, 0, 0));
    }

    /// A page through the codec and back, as both kinds.
    #[test]
    fn page_text() {
        extern crate std;
        use std::vec::Vec;
        for (function, content, want, numeric) in [
            (3, upocsag::encode::Content::Alpha(b"STN 4 RESPOND HWY 417"), &b"STN 4 RESPOND HWY 417"[..], false),
            (0, upocsag::encode::Content::Numeric(b"5551234"), &b"5551234"[..], true),
            (0, upocsag::encode::Content::Numeric(b"0151-234.56"), &b"0151-234.56"[..], true),
            // DEC-4.1: text on function 0, as fire and CAD networks send it
            (0, upocsag::encode::Content::Alpha(b"STN 4 RESPOND HWY 417"), &b"STN 4 RESPOND HWY 417"[..], false),
            (0, upocsag::encode::Content::Alpha(b"THE QUICK BROWN FOX\x04\0\0"), &b"THE QUICK BROWN FOX"[..], false),
            // a short text page on function 3 stays text even where its digit reading would be clean
            (3, upocsag::encode::Content::Alpha(b"OK"), &b"OK"[..], false),
        ] {
            let mut words = Vec::new();
            upocsag::encode::encode(1_234_567, function, content, |w| words.push(w));
            let mut d: upocsag::decode::Decoder = upocsag::decode::Decoder::new();
            d.baud = 1200;
            let mut got = None;
            for w in words {
                if w == upocsag::SYNC {
                    d.sync(); // a batch starts
                } else {
                    d.word(w, |m| got = Some(Page::from(m)));
                }
            }
            d.end(|m| got = got.or(Some(Page::from(m))));
            let p = got.expect("decoded");
            assert_eq!((p.capcode, p.function, p.baud, p.numeric), (1_234_567, function, 1200, numeric));
            assert_eq!(p.text(), want);
        }
    }

    /// DEC-4.1: the recordings' text pages sent on function 0 (the sigid test page, a CAD fire page) show as text,
    /// as multimon-ng's alpha reading has them, through the same path the radio takes (upocsag's receiver, then
    /// [`Page::from`]). A missing recording is skipped.
    #[test]
    fn recorded_function_0_text_pages_read_as_text() {
        extern crate std;
        use std::vec::Vec;
        for (name, want) in [("sigid_1200", &b"THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG 1234567890"[..]), ("sigid_1200_variant", b"FROM: sducad@fire.ca.gov")] {
            let Some(path) = ferrite_fuzzkit::testdata_file(&std::format!("pocsag/{name}.9600.wav")) else { continue };
            let (samples, rate) = ferrite_fuzzkit::read_wav(&path).expect("a wav");
            let mut rx: upocsag::Receiver = upocsag::Receiver::new(rate);
            let mut pages = Vec::new();
            for x in samples {
                rx.push(x, |m| pages.push(Page::from(m)));
            }
            rx.flush(|m| pages.push(Page::from(m)));
            let p = pages.iter().find(|p| p.function == 0 && p.len > 0).unwrap_or_else(|| panic!("{name}: a function 0 page"));
            assert!(!p.numeric && p.text().starts_with(want), "{name}: {:?}", std::string::String::from_utf8_lossy(p.text()));
        }
    }

    #[test]
    fn slot_size() {
        let n = core::mem::size_of::<Decoder>();
        std::println!("decoder slot: {n} B");
        assert!(n <= BUDGET);
    }

    /// The other slots: Off takes audio and does nothing; DSC and AFSK decode nothing from silence.
    #[test]
    fn other_slots_on_silence() {
        let mut hits = 0;
        for mut d in [Decoder::Off, Decoder::dsc(), Decoder::afsk()] {
            d.push(&[0; 2400], |_| hits += 1);
        }
        assert_eq!(hits, 0);
    }

    /// DEC-4: a text page longer than the event log's field keeps its first [`PAGE_TEXT`] characters.
    #[test]
    fn long_page_cut_to_the_field() {
        extern crate std;
        use std::vec::Vec;
        let text: Vec<u8> = (0..(PAGE_TEXT + 18) as u8).map(|i| b'A' + i % 26).collect();
        let mut words = Vec::new();
        upocsag::encode::encode(42, 3, upocsag::encode::Content::Alpha(&text), |w| words.push(w));
        let mut d: upocsag::decode::Decoder = upocsag::decode::Decoder::new();
        d.baud = 1200;
        let mut got = None;
        for w in words {
            if w == upocsag::SYNC {
                d.sync();
            } else {
                d.word(w, |m| got = Some(Page::from(m)));
            }
        }
        d.end(|m| got = got.or(Some(Page::from(m))));
        let p = got.expect("decoded");
        assert!(!p.numeric);
        assert!(p.truncated);
        assert_eq!(p.text(), &text[..PAGE_TEXT]);
    }
}
