//! Signals (MENU 0 3 9; a personal build's tool, the `hacker` feature): what is on the active slot's frequency,
//! receive only. Its level over the last 15 s and each burst heard there (when, how long, how strong, and whether
//! they come at a steady interval); * turns to a Morse reader for idents in FM audio. MENU opens the amplitude
//! pulse analyser, which keeps only aggregate measurements. While the screen is open the watch pauses, and on the
//! Morse or digital text page the receiver's audio feeds that reader (APRS waits, as for SSTV).

use super::lists::*;
use super::hf::{decoder_name, DigitalSource, DigitalText, DIGITAL_ROWS};
use super::shared::*;
use super::{Cx, Hints, View};
use crate::chan::ChannelStore;
use crate::keys::{KeyEvent, Press};
use crate::{App, RadioCmd, Screen};
use ferrite_core::bursts::{Burst, Bursts};
use ferrite_core::decoders::HfDigital;
use ferrite_core::freq::{mhz, Freq10};
use ferrite_core::keys::Key;
use ferrite_core::morse::Over;
use ferrite_core::msg::LiveAll;
use ferrite_core::pulse::{Pattern, Summary, MIN_WIDTH_US, SAMPLE_US};
use ferrite_ui::assets::*;
use ferrite_ui::gfx::*;
use ferrite_ui::panel::Panel;
use ferrite_ui::text::Buf;
use ferrite_ui::widgets as w;
use ufmt::uwrite;

mod survey;

/// The trace: columns, how long each is, and its box.
const COLS: usize = 60;
const COL_MS: u32 = 250;
const COL_W: i32 = 4;
const TRACE_Y: i32 = 44;
const TRACE_H: i32 = 64;
/// The trace's lowest and highest level, dBm.
const LOW: i32 = -130;
const HIGH: i32 = -40;
/// A column's level is stored as dBm + 160; the top bit says a burst was on.
const BIAS: i16 = 160;
const BURST: u8 = 0x80;
/// The list's first row (of [`ROW1_H`]) under the trace, and the rows shown.
const FIRST: usize = 4;
const VIS: u16 = 7;
/// Morse overs kept, newest first.
const OVERS: usize = 6;
/// A slot no chip listens to reads this ([`ferrite_core::msg::SlotLive::rssi_raw`]).
const NOT_READ: i16 = -121;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Signals {
    /// Bounded channel survey, entered with 6 from Levels.
    pub survey: bool,
    /// Full survey counters instead of the channel waterfall; # switches without stopping acquisition.
    pub survey_details: bool,
    /// The Morse reader's page.
    pub morse: bool,
    /// The pulse analyser page.
    pub pulses: bool,
    /// Digital text from the active FM/NFM slot; Off on the other pages.
    digital: HfDigital,
    reverse: bool,
    /// The list's top row.
    pub top: u8,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

/// What the screen knows, kept while it is closed (until the frequency changes).
pub struct State {
    #[cfg(all(feature = "hacker", not(all(target_os = "none", any(feature = "bench", feature = "radio-game")))))]
    pub(crate) air_run: Option<super::repeaters::airports::Run>,
    survey: survey::Session,
    /// The screen is up (the watch paused).
    open: bool,
    /// The slot and frequency the lists are for.
    on: (u8, Freq10),
    pub bursts: Bursts,
    /// A ring: column `n % COLS` is the next to be filled.
    trace: [u8; COLS],
    /// Columns filled since the trace started, and its starts.
    n: u32,
    starts: u8,
    /// When the column being filled began, and its highest level so far (0: nothing read).
    col_at: u32,
    col_max: u8,
    /// The last whole column's level, for the line under the trace.
    now: u8,
    /// `n` as last drawn, and `starts`.
    drawn: (u32, u8),
    overs: [Option<(Over, u32)>; OVERS],
    /// The reader's tone (Hz) and whether it is keyed.
    tone: (u16, bool),
    pulse_target: Option<(u8, Freq10)>,
    pulse_run: u8,
    pulse_ready: bool,
    pulse_summary: Option<Summary>,
    pub(crate) digital_text: DigitalText,
    #[cfg(feature = "dv-metadata")]
    digital_route: u32,
    #[cfg(feature = "dv-metadata")]
    digital_mode: ferrite_core::digital::RxMode,
}

impl State {
    pub const fn new() -> Self {
        State {
            #[cfg(all(feature = "hacker", not(all(target_os = "none", any(feature = "bench", feature = "radio-game")))))]
            air_run: None,
            survey: survey::Session::new(),
            open: false,
            on: (0, 0),
            bursts: Bursts::new(),
            trace: [0; COLS],
            n: 0,
            starts: 0,
            col_at: 0,
            col_max: 0,
            now: 0,
            drawn: (0, 0),
            overs: [None; OVERS],
            tone: (0, false),
            pulse_target: None,
            pulse_run: 0,
            pulse_ready: false,
            pulse_summary: None,
            digital_text: DigitalText::new(),
            #[cfg(feature = "dv-metadata")]
            digital_route: 0,
            #[cfg(feature = "dv-metadata")]
            digital_mode: ferrite_core::digital::RxMode::Dstar,
        }
    }

    /// The trace from its start.
    fn restart(&mut self, now: u32) {
        self.trace.fill(0);
        (self.n, self.col_at, self.col_max, self.now) = (0, now, 0, 0);
        self.starts = self.starts.wrapping_add(1);
        self.tone = (0, false);
    }

    /// A level read at `now` (None: the slot isn't listened to).
    fn level(&mut self, now: u32, dbm: Option<i16>) {
        // whole columns passed since the last reading, at most a screen of them
        let mut n = now.wrapping_sub(self.col_at) / COL_MS;
        if n as usize > COLS {
            (n, self.col_at) = (COLS as u32, now.wrapping_sub(COLS as u32 * COL_MS));
        }
        for _ in 0..n {
            self.trace[self.n as usize % COLS] = self.col_max;
            self.now = self.col_max & !BURST;
            self.n = self.n.wrapping_add(1);
            self.col_max = 0;
            self.col_at = self.col_at.wrapping_add(COL_MS);
        }
        let Some(v) = dbm else { return };
        self.bursts.feed(now, v);
        let b = if self.bursts.on() { BURST } else { 0 };
        let lv = (v + BIAS).clamp(1, 127) as u8;
        self.col_max = (self.col_max & !BURST).max(lv) | self.col_max & BURST | b;
    }

    fn overs(&self) -> impl Iterator<Item = &(Over, u32)> {
        self.overs.iter().flatten()
    }

    /// The last level read, dBm.
    pub fn now(&self) -> Option<i16> {
        (self.now != 0).then_some(self.now as i16 - BIAS)
    }
}

pub fn open(_app: &mut App) -> Screen {
    Screen::Signals(Signals::default())
}

/// A received field without its padding: "..." until it has been received (zero bytes until then).
#[cfg(any(feature = "c4fm-data", feature = "dstar-data"))]
fn station_field(field: &[u8]) -> &[u8] {
    if field[0] == 0 {
        return b"...";
    }
    &field[..field.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1)]
}

/// Shared position rows for the receive-only station pages. Positions arrive in millionths of a degree.
#[cfg(any(feature = "c4fm-data", feature = "dstar-data"))]
#[inline(never)]
fn station_position(lat: i32, lon: i32, here: Option<crate::data::Pos>, put: &mut impl FnMut(&[u8])) {
    if !(-90_000_000..=90_000_000).contains(&lat) || !(-180_000_000..=180_000_000).contains(&lon) { return; }
    let there = crate::data::Pos { lat: lat * 10, lon: lon * 10 };
    let mut b = Buf::<48>::new();
    for (v, positive, negative) in [(lat, 'N', 'S'), (lon, 'E', 'W')] {
        let thousandths = v.unsigned_abs() / 1000;
        let f = thousandths % 1000;
        let _ = uwrite!(b, "{}.{}{}{} ", thousandths / 1000, if f < 10 { "00" } else if f < 100 { "0" } else { "" }, f,
            if v < 0 { negative } else { positive });
    }
    put(b"\n"); put(b.as_bytes()); put(&grid(there));
    if let Some(here) = here {
        let (m, bearing) = dist_bearing(here, there);
        let mut d = Buf::<12>::new();
        dist_text(m, &mut d);
        b.clear();
        let _ = uwrite!(b, "\n{} {} {} deg", Txt(d.as_bytes()), compass_name(bearing), bearing);
        put(b.as_bytes());
    }
}

impl App {
    /// The screen's memory, once at start-up.
    pub fn signals_attach(&mut self, s: &'static mut State) {
        self.signals = Some(s);
    }

    /// What the screen shows (nothing, before it is attached).
    fn sig(&self) -> &State {
        static NONE: State = State::new();
        self.signals.as_deref().unwrap_or(&NONE)
    }

    /// Every turn: the level of the active slot read into the trace and the burst list while the screen is up. (The
    /// watch pauses then: [`App::watch_mask`].)
    #[inline(never)] // a frame of its own, off the UI task's
    pub(crate) fn signals_tick(&mut self, live: &LiveAll) {
        self.survey_tick(live);
        let up = matches!(self.screen, Screen::Signals(_));
        let (a, now) = (self.active, self.now);
        let on = (a, self.slots[a as usize].freq());
        let pulse = self.signals_pulses().then(|| (a, self.tuned_cfg(a).rx_of(self.tuned_freq(a))));
        let digital = self.slot_digital_config().map(DigitalSource::Slot);
        #[cfg(feature = "dv-metadata")]
        let (route, mode) = self.slot_digital_config()
            .filter(|_| matches!(live.mode, ferrite_core::msg::ModeLive::Off) && !live.tx.keyed)
            .and_then(|(mode, slot, freq, _)| ferrite_core::digital::RxMode::from_decoder(mode)
                .map(|mode| (ferrite_core::audioout::slot_source(slot, freq), mode)))
            .unwrap_or((0, ferrite_core::digital::RxMode::Dstar));
        let surveying = matches!(self.screen, Screen::Signals(Signals { survey: true, .. }));
        let Some(s) = self.signals.as_deref_mut() else { return };
        s.digital_text.forget_changed_slot(digital);
        #[cfg(feature = "dv-metadata")]
        if route != s.digital_route || mode != s.digital_mode {
            s.digital_route = route;
            s.digital_mode = mode;
            self.out.push(RadioCmd::DigitalRx { source: route, mode });
        }
        let turned = up != s.open;
        // the watch is this slot alone while the screen is up: told again when another slot becomes active
        let moved = up && s.open && on.0 != s.on.0;
        if turned {
            s.open = up;
            // back on the same frequency: the list stays; the floor and the trace are read again
            s.bursts.resume();
            s.restart(now);
        }
        if up {
            if on != s.on {
                // in place: a whole State built on the stack would deepen the UI task's
                s.on = on;
                s.bursts.clear();
                s.overs.fill(None);
                s.restart(now);
            }
            let v = live.slots[a as usize].rssi_raw;
            if !surveying { s.level(now, (v != NOT_READ).then_some(v)); }
        }
        if turned || moved {
            self.out.push(RadioCmd::Watch(self.watch_mask()));
        }
        if pulse != self.sig().pulse_target {
            self.pulse_restart(pulse);
        }
    }

    /// The watch is paused for this screen.
    pub(crate) fn signals_open(&self) -> bool {
        self.sig().open
    }

    /// The Morse page is up: the DSP task's decoder slot is the reader's.
    pub fn signals_morse(&self) -> bool {
        matches!(self.screen, Screen::Signals(Signals { morse: true, .. }))
    }

    fn signals_rx_freq(&self) -> Freq10 {
        let slot = self.active;
        let dial = self.tuned_cfg(slot).rx_of(self.tuned_freq(slot));
        dial.saturating_add_signed(i32::from(self.slot(slot).clar) * 10)
    }

    /// The selected FM audio decoder, slot, receive frequency (10 Hz), and RTTY tone reversal.
    pub fn slot_digital_config(&self) -> Option<(HfDigital, u8, Freq10, bool)> {
        let Screen::Signals(s) = self.screen else { return None };
        if s.digital == HfDigital::Off || self.slot_off(self.active) || self.radio.keyed.is_some() || self.radio.data_keyed {
            return None;
        }
        // The metadata receiver never enables APRS, scheduled beacons, KISS or paging.
        // Ask the operator to leave those modes first; preserve every stored setting.
        if s.digital.metadata() && (self.set.aprs_mode || self.set.tracker || self.set.kiss_on() || self.set.pocsag_on || self.low_power()) {
            return None;
        }
        let cfg = self.tuned_cfg(self.active);
        let freq = self.signals_rx_freq();
        (matches!(cfg.mode, 0 | 1) && freq >= mhz(30)).then_some((s.digital, self.active, freq, s.reverse))
    }

    /// A byte returned for the current slot decoding session.
    pub fn slot_decoded_byte(&mut self, byte: u8) {
        if let Some(config) = self.slot_digital_config() {
            if config.0.metadata() { return; }
            if let Some(s) = self.signals.as_deref_mut() {
                s.digital_text.push(DigitalSource::Slot(config), byte);
            }
        }
    }

    fn slot_decoded_lines(&self) -> impl Iterator<Item = &[u8]> {
        let config = self.slot_digital_config().map(DigitalSource::Slot);
        (0..DIGITAL_ROWS).map(move |row| self.sig().digital_text.row(config, row))
    }

    /// One header or assembled station snapshot from the current receive session. The firmware
    /// checks the session and route generation before calling; the app checks the mode again.
    #[cfg(feature = "dv-metadata")]
    pub fn slot_decoded_metadata(&mut self, metadata: ferrite_core::digital::Metadata) {
        self.slot_decoded_from(metadata, None);
    }

    /// The same, with this radio's own position (its fix, or the fixed position standing in for one) for the
    /// distance and bearing to a station that sends where it is.
    #[cfg(feature = "dv-metadata")]
    pub fn slot_decoded_from(&mut self, metadata: ferrite_core::digital::Metadata, _here: Option<crate::data::Pos>) {
        use ferrite_core::digital::Metadata;
        let Some(config) = self.slot_digital_config().filter(|c| c.0 == metadata.mode()) else { return };
        let Some(s) = self.signals.as_deref_mut() else { return };
        let source = DigitalSource::Slot(config);
        s.digital_text.clear();
        let mut put = |bytes: &[u8]| {
            for &b in bytes {
                s.digital_text.push(source, if matches!(b, b' '..=b'~' | b'\n') { b } else { b'?' });
            }
        };
        match metadata {
            #[cfg(feature = "dstar-data")]
            Metadata::DstarCall(call) => {
                let safe = |b: u8| if b == b'\n' { b'?' } else { b };
                let from = call.source.map(safe);
                let to = call.destination.map(safe);
                let message = call.message.map(safe);
                put(station_field(&from)); put(b" > "); put(station_field(&to));
                put(b"\n");
                put(if call.message == [0; 20] { b"Waiting for text" } else { station_field(&message) });
                if let Some((lat, lon)) = call.position {
                    station_position(lat, lon, _here, &mut put);
                }
            }
            Metadata::Dstar(header) => {
                // Fixed-width fields are data, not text controls. Never allow a received
                // newline or escape to change the layout or the terminal readback.
                let safe = |b: u8| if matches!(b, b' '..=b'~') { b } else { b'?' };
                put(b"SRC "); put(&header.source.map(safe)); put(b"/"); put(&header.suffix.map(safe));
                put(b"\nDST "); put(&header.destination.map(safe));
                put(b"\nR1 "); put(&header.rpt1.map(safe));
                put(b"\nR2 "); put(&header.rpt2.map(safe));
            }
            Metadata::C4fm(header) => {
                let mut b = Buf::<96>::new();
                let _ = uwrite!(b, "FICH ");
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                put(b.as_bytes());
                for value in header.raw { put(&[HEX[(value >> 4) as usize], HEX[(value & 15) as usize]]); }
                b.clear();
                let _ = uwrite!(b, "\nFI {} DT {} CM {}\nFN {}/{} BN {}/{}\nSQL {}", header.frame_type, header.data_type, header.call_mode,
                    header.frame_number, header.frame_total, header.block_number, header.block_total, header.squelch_code);
                put(b.as_bytes());
            }
            // "M0ABC > ALL", "DN via GB7XYZ", "51.507N 0.128W IO91wm", "12.3 km NE 45 deg": each line when known.
            #[cfg(feature = "c4fm-data")]
            Metadata::C4fmCall(call) => {
                // As for D-STAR: a received newline is data and never changes the layout.
                let [from, to, via] = [call.source, call.destination, call.downlink].map(|f| f.map(|b| if b == b'\n' { b'?' } else { b }));
                put(station_field(&from));
                put(b" > ");
                // a group call's asterisks, also ahead of the sender's ID in radio ID mode
                put(if to[0] == b'*' { b"ALL" } else { station_field(&to) });
                put(b"\n");
                put([&b"V/D1"[..], b"Data", b"DN", b"VW"][usize::from(call.data_type & 3)]);
                if via[0] != 0 && !station_field(&via).is_empty() {
                    put(b" via ");
                    put(station_field(&via));
                }
                if let Some((lat, lon)) = call.position {
                    station_position(lat, lon, _here, &mut put);
                }
            }
        }
    }

    /// The amplitude pulse measurement page is up.
    pub fn signals_pulses(&self) -> bool {
        matches!(self.screen, Screen::Signals(Signals { pulses: true, .. }))
    }

    fn pulse_restart(&mut self, target: Option<(u8, Freq10)>) {
        let Some(s) = self.signals.as_deref_mut() else { return };
        s.pulse_target = target;
        s.pulse_run = s.pulse_run.wrapping_add(1);
        s.pulse_ready = false;
        s.pulse_summary = None;
        let (slot, freq) = target.unwrap_or_default();
        self.out.push(RadioCmd::Pulse { slot, freq, run: s.pulse_run });
    }

    /// The Radio task (or the simulator) reports a status change or the latest burst for this session.
    pub fn pulse_result(&mut self, run: u8, ready: bool, summary: Option<Summary>) {
        if !self.signals_pulses() {
            return;
        }
        if let Some(s) = self.signals.as_deref_mut().filter(|s| s.pulse_run == run && s.pulse_target.is_some()) {
            s.pulse_ready = ready;
            if summary.is_some() {
                s.pulse_summary = summary;
            }
        }
    }

    /// An over the reader read.
    #[inline(never)]
    pub fn morse_heard(&mut self, o: &Over) {
        let now = self.now;
        if let Some(s) = self.signals.as_deref_mut() {
            s.overs.copy_within(0..OVERS - 1, 1);
            s.overs[0] = Some((*o, now));
        }
    }

    /// The reader's tone (Hz) and whether it is keyed, from the DSP task.
    pub fn morse_tone(&mut self, hz: u16, keyed: bool) {
        if let Some(s) = self.signals.as_deref_mut() {
            s.tone = (hz, keyed);
        }
    }
}

/// A burst's length: "340 ms", "12 s", "3 min".
fn len_text(ms: u32, b: &mut Buf<12>) {
    if ms < 10_000 {
        let _ = uwrite!(b, "{} ms", ms / 10 * 10);
    } else {
        age_text(ms / 1000, b);
    }
}

/// An interval: "Every 30.1 s", "Every 450 s", "Every 12 min".
fn every_text(ms: u32, b: &mut Buf<16>) {
    if ms < 100_000 {
        let _ = uwrite!(b, "Every {}.{} s", ms / 1000, ms % 1000 / 100);
    } else if ms < 600_000 {
        let _ = uwrite!(b, "Every {} s", ms / 1000);
    } else {
        let mut t = Buf::<12>::new();
        age_text(ms / 1000, &mut t);
        let _ = uwrite!(b, "Every {}", Txt(t.as_bytes()));
    }
}

/// A column's height, px.
fn height(v: u8) -> i32 {
    match v & !BURST {
        0 => 0,
        v => ((v as i32 - BIAS as i32 - LOW) * TRACE_H / (HIGH - LOW)).clamp(1, TRACE_H),
    }
}

fn column(lcd: &mut impl Panel, i: usize, v: u8, cursor: bool) {
    let (x, h) = (i as i32 * COL_W, height(v));
    if cursor {
        // where the next column goes: a line to tell new from old
        lcd.fill(x, TRACE_Y, COL_W, TRACE_H, DIM);
        return;
    }
    lcd.fill(x, TRACE_Y, COL_W, TRACE_H - h, SURFACE);
    if h > 0 {
        lcd.fill(x, TRACE_Y + TRACE_H - h, COL_W - 1, h, if v & BURST != 0 { GREEN } else { SUB });
        lcd.fill(x + COL_W - 1, TRACE_Y + TRACE_H - h, 1, h, SURFACE);
    }
}

impl Signals {
    #[inline(never)]
    fn head(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        let a = app.active as usize;
        let mut f = Buf::<16>::new();
        let freq = if self.digital != HfDigital::Off {
            app.signals_rx_freq()
        } else {
            app.sig().pulse_target.filter(|_| self.pulses).map_or(app.sig().on.1, |(_, f)| f)
        };
        mhz_text(freq, &mut f);
        let (mut l, mut r) = (Buf::<24>::new(), Buf::<24>::new());
        let _ = uwrite!(l, "{} {} MHz", w::LETTERS[a] as char, Txt(f.as_bytes()));
        if self.digital != HfDigital::Off {
            r.set(decoder_name(self.digital));
        } else if self.pulses {
            r.set(b"Pulses");
        } else if self.morse {
            match app.sig().tone {
                _ if !cx.live.slots[a].squelch_open => r.set(b"Squelch closed"),
                (hz, true) => {
                    let _ = uwrite!(r, "{} Hz", hz);
                }
                _ => r.set(b"Listening"),
            }
        } else if cx.live.slots[a].rssi_raw == NOT_READ {
            r.set(b"Not listening");
        } else {
            let n = app.sig().bursts.count;
            let _ = uwrite!(r, "{} burst{}", n, if n == 1 { "" } else { "s" });
        }
        app.list_head(lcd, l.as_bytes(), r.as_bytes());
    }

    #[inline(never)]
    fn levels(self, app: &mut App, lcd: &mut impl Panel) {
        // the trace: whole when the page is new or it started again, else the columns filled since
        let (n, starts, drawn) = (app.sig().n, app.sig().starts, app.sig().drawn);
        let whole = app.drawn.hash[R_ROW] == 0 || starts != drawn.1 || n.wrapping_sub(drawn.0) >= COLS as u32;
        if app.dirty(R_ROW, Mix::new().h(&n).h(&starts).get() | 1) {
            let col = n as usize % COLS;
            let mut i = if whole { (col + 1) % COLS } else { drawn.0 as usize % COLS };
            while i != col {
                column(lcd, i, app.sig().trace[i], false);
                i = (i + 1) % COLS;
            }
            column(lcd, col, 0, true);
            if let Some(s) = app.signals.as_deref_mut() {
                s.drawn = (n, starts);
            }
        }
        // the line under it: the floor, the level now, the interval
        let (mut fl, mut now, mut ev) = (Buf::<16>::new(), Buf::<16>::new(), Buf::<16>::new());
        if let Some(f) = app.sig().bursts.floor() {
            let _ = uwrite!(fl, "Floor {}", f);
        }
        if let Some(v) = app.sig().now() {
            let _ = uwrite!(now, "Now {}", v);
        }
        if let Some(e) = app.sig().bursts.every_ms() {
            every_text(e, &mut ev);
        }
        if app.dirty(R_ROW + 1, Mix::new().h(&fl.as_bytes()).h(&now.as_bytes()).h(&ev.as_bytes()).get()) {
            let (y0, y1, base) = (TRACE_Y + TRACE_H + 3, TRACE_Y + TRACE_H + 21, TRACE_Y + TRACE_H + 16);
            w::field(lcd, 8, 74, y0, y1, base, fl.as_bytes(), const { &w::st(&UI_12, SUB, BG, Align::Left) });
            w::field(lcd, 86, 58, y0, y1, base, now.as_bytes(), const { &w::st(&UI_12, TEXT, BG, Align::Left) });
            w::field(lcd, 146, 86, y0, y1, base, ev.as_bytes(), const { &w::st(&UI_12B, GREEN, BG, Align::Right) });
        }
        let (n, on, t) = (app.sig().bursts.list().len(), app.sig().bursts.on(), app.now);
        let cur = Cursor { sel: u16::MAX, top: (self.top as u16).min((n as u16).saturating_sub(VIS)) };
        let rows = cur.rows(n as u16, VIS, &ALL, |row, i| {
            let b: Burst = app.sig().bursts.list()[i as usize];
            let (mut name, mut len, mut v) = (Buf::<20>::new(), Buf::<12>::new(), Buf::<24>::new());
            if i == 0 && on {
                name.set(b"Now");
            } else {
                let mut a = Buf::<12>::new();
                age_text(t.wrapping_sub(b.at) / 1000, &mut a);
                let _ = uwrite!(name, "{} ago", Txt(a.as_bytes()));
            }
            len_text(b.ms, &mut len);
            let _ = uwrite!(v, "{}  {} dBm", Txt(len.as_bytes()), b.peak);
            app.row1(lcd, FIRST + row, name.as_bytes(), v.as_bytes(), i == 0 && on, false, false);
        });
        app.rows_end(lcd, FIRST + rows, FIRST as u16 + VIS, ROW1_H);
        let more = cur.more(n as u16, VIS, rows, &ALL);
        app.scroll_cue(lcd, (FIRST, VIS as usize), LIST_Y + FIRST as i32 * ROW1_H, VIS as i32 * ROW1_H, more, cur.top as u32, VIS as u32, n as u32);
        if n == 0 {
            app.empty(lcd, b"No bursts yet", b"10 dB over the floor counts");
        }
    }

    #[inline(never)]
    fn reader(self, app: &mut App, lcd: &mut impl Panel) {
        let n = app.sig().overs().count();
        let t = app.now;
        for k in 0..n {
            let Some((o, at)) = app.sig().overs[k] else { break };
            let (mut sub, mut age, mut ago) = (Buf::<24>::new(), Buf::<12>::new(), Buf::<16>::new());
            let _ = uwrite!(sub, "{} wpm \u{b7} {} Hz", o.wpm, o.hz);
            age_text(t.wrapping_sub(at) / 1000, &mut age);
            let _ = uwrite!(ago, "{} ago", Txt(age.as_bytes()));
            app.row2(lcd, k, &Row2 { title: o.text(), sub: sub.as_bytes(), sub_right: ago.as_bytes(), ..Default::default() });
        }
        app.rows_end(lcd, n, ROWS2, ROW2_H);
        if n == 0 {
            app.empty(lcd, b"No Morse yet", b"Reads idents in the audio");
        }
    }

    #[inline(never)]
    fn digital_reader(self, app: &mut App, lcd: &mut impl Panel) {
        let tone: &[u8] = match self.digital {
            HfDigital::Rtty if self.reverse => b"2295/2125 Hz",
            HfDigital::Rtty => b"2125/2295 Hz",
            HfDigital::Psk31 => b"1500 Hz",
            #[cfg(all(feature = "dv-metadata", not(feature = "dstar-data")))]
            HfDigital::Dstar => b"D-STAR header",
            #[cfg(feature = "dstar-data")]
            HfDigital::Dstar => b"D-STAR data",
            #[cfg(all(feature = "dv-metadata", not(all(feature = "c4fm-data", not(feature = "c4fm-speech")))))]
            HfDigital::C4fm => b"C4FM FICH",
            #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
            HfDigital::C4fm => b"C4FM station",
            HfDigital::Off => return,
        };
        let label: &[u8] = if self.digital.metadata() { b"CRC checked" } else if self.digital == HfDigital::Rtty { b"Mark / space" } else { b"Audio tone" };
        // Short D-STAR text has no checksum. Do not present it as CRC-validated.
        #[cfg(feature = "dstar-data")]
        let label: &[u8] = if self.digital == HfDigital::Dstar { b"Receive only" } else { label };
        app.row1(lcd, 0, label, tone, false, false, false);
        if app.slot_digital_config().is_none() {
            app.empty(lcd, b"Receiver unavailable", if self.digital.metadata() { b"FM slot; APRS / KISS off" } else { b"Use an active VHF/UHF FM slot" });
        } else if app.slot_decoded_lines().all(|line| line.is_empty()) {
            if self.digital.metadata() {
                let hint: &[u8] = b"Metadata only; no voice audio";
                #[cfg(feature = "c4fm-speech")]
                let hint: &[u8] = if self.digital == HfDigital::C4fm {
                    b"Experimental DN speech"
                } else {
                    hint
                };
                #[cfg(all(feature = "c4fm-data", not(feature = "c4fm-speech")))]
                let hint: &[u8] = if self.digital == HfDigital::C4fm { b"Callsign, position; no voice" } else { hint };
                #[cfg(feature = "dstar-data")]
                let hint: &[u8] = if self.digital == HfDigital::Dstar { b"Callsign, text, GPS; no voice" } else { hint };
                let waiting: &[u8] = b"Waiting for a valid header";
                #[cfg(feature = "dstar-data")]
                let waiting: &[u8] = if self.digital == HfDigital::Dstar { b"Waiting for valid data" } else { waiting };
                app.empty(lcd, waiting, hint);
            } else {
                app.empty(lcd, b"Waiting for text", b"Listening for tones in FM audio");
            }
        } else {
            let version = app.sig().digital_text.version;
            if app.dirty(R_ROW + 1, Mix::new().n(version).get()) {
                for (i, line) in app.slot_decoded_lines().enumerate() {
                    let y = 90 + 23 * i as i32;
                    w::field(lcd, 12, 216, y - 14, y + 4, y, line, const { &w::st(&UI_12, TEXT, BG, Align::Left) });
                }
            }
        }
    }

    #[inline(never)]
    fn analyser(self, app: &mut App, lcd: &mut impl Panel) {
        let mut b = Buf::<16>::new();
        let _ = uwrite!(b, "{} ms", SAMPLE_US / 1000);
        app.row1(lcd, 0, b"Sample period", b.as_bytes(), false, false, false);
        b.clear();
        let _ = uwrite!(b, "{} ms", MIN_WIDTH_US / 1000);
        app.row1(lcd, 1, b"Shortest width", b.as_bytes(), false, false, false);
        let status: &[u8] = if app.sig().pulse_ready { b"Listening" } else { b"Waiting" };
        app.row1(lcd, 2, b"Receiver", status, false, false, false);
        let Some(s) = app.sig().pulse_summary else {
            app.empty(lcd, b"No pulses measured", b"Measures changes in RF level");
            return;
        };
        b.clear();
        let _ = uwrite!(b, "{}", s.pulses);
        app.row1(lcd, 3, b"Pulses", b.as_bytes(), false, false, false);
        widths(s.on_us, &mut b);
        app.row1(lcd, 4, b"On widths", b.as_bytes(), false, false, false);
        widths(s.gap_us, &mut b);
        app.row1(lcd, 5, b"Gap widths", b.as_bytes(), false, false, false);
        b.clear();
        let _ = uwrite!(b, "{}", s.other);
        app.row1(lcd, 6, b"Other widths", b.as_bytes(), false, false, false);
        app.row1(lcd, 7, b"Pattern", pattern(s.pattern), false, false, false);
    }
}

fn widths([lo, hi]: [u16; 2], b: &mut Buf<16>) {
    b.clear();
    if lo == 0 {
        b.set(b"-");
        return;
    }
    let _ = uwrite!(b, "{}.{}", lo / 1000, lo % 1000 / 100);
    if hi != 0 {
        let _ = uwrite!(b, "/{}.{}", hi / 1000, hi % 1000 / 100);
    }
    b.push(b" ms");
}

fn pattern(p: Pattern) -> &'static [u8] {
    match p {
        Pattern::Mixed => b"Unclear",
        Pattern::Width => b"Variable width",
        Pattern::Gap => b"Variable gap",
        Pattern::Regular => b"Regular timing",
    }
}

const ALL: fn(u16) -> bool = |_| true;

impl View for Signals {
    fn name(self) -> &'static str {
        "Signals"
    }

    fn key(self, app: &mut App, e: KeyEvent, store: &impl ChannelStore) {
        if self.survey {
            survey::key(app, self, e);
            return;
        }
        use Press::*;
        match (e.key, e.press) {
            (Key::Digit(7), Short) if !self.pulses && !self.morse && self.digital == HfDigital::Off => {
                app.open(super::nav::Dest::RxQuality);
            }
            (Key::Digit(6), Short) if !self.pulses && !self.morse && self.digital == HfDigital::Off => {
                app.screen = Screen::Signals(Signals { survey: true, ..Signals::default() });
            }
            (Key::Up | Key::Down, Short | Repeat) => self.knob(app, if e.key == Key::Up { -1 } else { 1 }, store),
            (Key::Digit(5), Short) if !self.pulses && !self.morse => {
                let digital = self.digital.next_slot();
                app.screen = Screen::Signals(Signals { digital, ..Signals::default() });
            }
            (Key::Star, Short) if self.digital == HfDigital::Rtty => app.screen = Screen::Signals(Signals { reverse: !self.reverse, ..self }),
            (Key::Star, Short) if !self.pulses && self.digital == HfDigital::Off => app.screen = Screen::Signals(Signals { morse: !self.morse, ..Signals::default() }),
            (Key::Menu, Short) if !self.morse && self.digital == HfDigital::Off => app.screen = Screen::Signals(Signals { pulses: !self.pulses, ..Signals::default() }),
            (Key::Hash, Short) => {
                if self.pulses {
                    app.pulse_restart(app.sig().pulse_target);
                } else if let Some(s) = app.signals.as_deref_mut() {
                    if self.digital != HfDigital::Off {
                        s.digital_text.clear();
                    } else if self.morse {
                        s.overs.fill(None);
                    } else {
                        s.bursts.clear();
                    }
                }
                app.screen = Screen::Signals(Signals { top: 0, ..self });
            }
            (Key::Exit, Short) => app.back(),
            _ => {}
        }
    }

    fn knob(self, app: &mut App, d: i32, _: &impl ChannelStore) {
        if self.survey {
            survey::knob(app, self, d);
            return;
        }
        if !self.morse && !self.pulses && self.digital == HfDigital::Off {
            let max = (app.sig().bursts.list().len() as i32 - VIS as i32).max(0);
            app.screen = Screen::Signals(Signals { top: (self.top as i32 + d).clamp(0, max) as u8, ..self });
        }
    }

    fn render(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        if self.survey {
            survey::render(app, self, lcd);
            return;
        }
        // An empty page's note and its results share their place, so each gets a fresh content area.
        let st = app.sig();
        let empty = if self.digital != HfDigital::Off {
            app.slot_decoded_lines().all(|line| line.is_empty())
        } else if self.pulses { st.pulse_summary.is_none() } else if self.morse { st.overs().next().is_none() } else { st.bursts.list().is_empty() };
        app.page(lcd, (self.morse, self.pulses, self.digital, self.reverse, empty));
        self.head(app, lcd, cx);
        if self.digital != HfDigital::Off {
            self.digital_reader(app, lcd);
        } else if self.pulses {
            self.analyser(app, lcd);
        } else if self.morse {
            self.reader(app, lcd);
        } else {
            self.levels(app, lcd);
        }
    }

    fn hints(self, app: &App) -> Hints {
        Hints::new(if self.survey {
            if app.survey_running() {
                if self.survey_details { &[("MENU", "Stop"), ("#", "Waterfall"), ("BACK", "Levels")] }
                else { &[("MENU", "Stop"), ("#", "Stats"), ("BACK", "Levels")] }
            } else if self.survey_details { &[("MENU", "Start"), ("#", "Waterfall"), ("BACK", "Levels")] }
            else { &[("MENU", "Start"), ("#", "Stats"), ("BACK", "Levels")] }
        } else if self.digital == HfDigital::Rtty {
            &[("5", "PSK31"), ("*", "Reverse"), ("#", "Clear")]
        } else if self.digital == HfDigital::Psk31 {
            if cfg!(feature = "dv-metadata") { &[("5", "D-STAR"), ("#", "Clear"), ("BACK", "Back")] }
            else { &[("5", "Levels"), ("#", "Clear"), ("BACK", "Back")] }
        } else if self.digital.metadata() {
            &[("5", "Next"), ("#", "Clear"), ("BACK", "Back")]
        } else if self.pulses {
            &[("MENU", "Levels"), ("#", "Clear"), ("BACK", "Back")]
        } else if self.morse {
            &[("*", "Levels"), ("#", "Clear"), ("BACK", "Back")]
        } else {
            &[("MENU", "Pulses"), ("6", "Survey"), ("*", "Morse")]
        })
    }
}

/// The readback's lines: levels and bursts, Morse overs, or the pulse result.
#[inline(never)]
pub(crate) fn lines(app: &App, s: Signals, put: &mut dyn FnMut(&[u8])) {
    if s.survey {
        let mut line = crate::term::cmd::Line::new();
        for i in 0..=ferrite_core::survey::MAX_CHANNELS {
            if !app.survey_line(i, &mut line) { break; }
            put(line.as_bytes());
            line.clear();
        }
        return;
    }
    let mut b = Buf::<64>::new();
    let st = app.sig();
    if s.digital != HfDigital::Off {
        let _ = uwrite!(b, "signals page=digital mode={} reverse={} enabled={}", Txt(decoder_name(s.digital)), s.reverse as u8, app.slot_digital_config().is_some() as u8);
        put(b.as_bytes());
        for line in app.slot_decoded_lines().filter(|line| !line.is_empty()) {
            b.clear();
            let _ = uwrite!(b, "text \"{}\"", Txt(line));
            put(b.as_bytes());
        }
        return;
    }
    if s.pulses {
        let _ = uwrite!(b, "signals page=pulses ready={} sample_us={} min_us={}", st.pulse_ready as u8, SAMPLE_US, MIN_WIDTH_US);
        put(b.as_bytes());
        if let Some(x) = st.pulse_summary {
            b.clear();
            let _ = uwrite!(b, "pulses n={} other={} on_us={},{} gap_us={},{}", x.pulses, x.other, x.on_us[0], x.on_us[1], x.gap_us[0], x.gap_us[1]);
            put(b.as_bytes());
            b.clear();
            let _ = uwrite!(b, "pattern={}", Txt(pattern(x.pattern)));
            put(b.as_bytes());
        }
        return;
    }
    if s.morse {
        let _ = uwrite!(b, "signals page=morse n={} hz={} key={}", st.overs().count(), st.tone.0, st.tone.1 as u8);
        put(b.as_bytes());
        for (o, at) in st.overs() {
            b.clear();
            let _ = uwrite!(b, "over ago={} wpm={} hz={} \"{}\"", app.now.wrapping_sub(*at) / 1000, o.wpm, o.hz, Txt(o.text()));
            put(b.as_bytes());
        }
        return;
    }
    let _ = uwrite!(
        b,
        "signals page=levels n={} floor={} now={} every={}",
        st.bursts.count,
        st.bursts.floor().unwrap_or(0),
        st.now().unwrap_or(0),
        st.bursts.every_ms().unwrap_or(0)
    );
    put(b.as_bytes());
    for x in st.bursts.list().iter().take(8) {
        b.clear();
        let _ = uwrite!(b, "burst ago={} ms={} dbm={}", app.now.wrapping_sub(x.at) / 1000, x.ms, x.peak);
        put(b.as_bytes());
    }
}
