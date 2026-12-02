//! What the tests share: a random source, pages as plain values, and a phase's worth of every kind of page.
#![allow(dead_code)]

use uflex::encode::{self, Content, Msg};
use uflex::{decode, Address, Demodulator, Event, FrameInfo, Kind, Mode, Phase, Receiver, Summary, WORDS};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn gauss(&mut self) -> f64 {
        let u1 = ((self.next() >> 11) as f64 / (1u64 << 53) as f64).max(1e-300);
        let u2 = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
}

pub const MODES: [Mode; 4] = [Mode::S1600L2, Mode::S1600L4, Mode::S3200L2, Mode::S3200L4];
/// The first long address's capcode.
pub const LONG: u64 = 2_101_249;
/// Sync 1 and the frame information word: 144 symbols at 1600 a second.
pub const SYNC: usize = 144;

#[derive(Debug, PartialEq, Clone)]
pub struct Got {
    pub phase: char,
    pub capcode: Option<u64>,
    pub kind: Kind,
    pub text: String,
    pub fragment: Option<(u8, bool, u8)>,
    pub number: Option<u8>,
    pub checked: Option<bool>,
    pub errors: u8,
    pub truncated: bool,
}

pub fn got(p: &decode::Page) -> Got {
    Got {
        phase: p.at.phase.letter(),
        capcode: p.address.capcode(),
        kind: p.kind,
        text: String::from_utf8_lossy(p.text).into_owned(),
        fragment: p.fragment.map(|f| (f.number, f.more, f.message)),
        number: p.number,
        checked: p.checked,
        errors: p.errors,
        truncated: p.truncated,
    }
}

#[derive(Default)]
pub struct Heard {
    pub frames: Vec<FrameInfo>,
    pub pages: Vec<Got>,
    pub phases: Vec<Summary>,
}

impl Heard {
    pub fn take(&mut self, e: Event) {
        match e {
            Event::Frame(f) => self.frames.push(f),
            Event::Page(p) => self.pages.push(got(p)),
            Event::Phase(s) => self.phases.push(s),
        }
    }
}

/// Symbols through a receiver.
pub fn hear<const P: usize, const N: usize>(rx: &mut Receiver<P, N>, levels: &[u8]) -> Heard {
    let mut h = Heard::default();
    for &l in levels {
        rx.push(l, |e| h.take(e));
    }
    h
}

/// Audio through a demodulator.
pub fn hear_audio(rate: u32, samples: &[i16]) -> Heard {
    let mut h = Heard::default();
    let mut rx: Demodulator = Demodulator::new(rate);
    for &x in samples {
        rx.push(x, |e| h.take(e));
    }
    h
}

pub fn addr(capcode: u64) -> Address {
    Address::from_capcode(capcode).expect("a capcode an address has")
}

pub fn send(mode: Mode, cycle: u8, frame: u8, phases: &[[u32; WORDS]]) -> Vec<u8> {
    let mut v = Vec::new();
    encode::frame(mode, cycle, frame, phases, |l| v.push(l));
    v
}

/// A phase's worth of every kind of page, to one-word and long addresses; `k` makes the addresses differ between
/// phases.
pub fn traffic(k: u64) -> Vec<Msg<'static>> {
    vec![
        Msg { address: addr(1000 + k), content: Content::alpha(b"FLEX TEST PAGE 123") },
        Msg { address: addr(LONG + 70_000 * k + 5), content: Content::alpha(b"to a long address") },
        Msg { address: addr(2000 + k), content: Content::Numeric(b"0123456789") },
        Msg { address: addr(LONG + 9 + k), content: Content::Numeric(b"555-0199 U [12]") },
        Msg { address: addr(3000 + k), content: Content::Numbered { number: 17, text: b"4155550100" } },
        Msg { address: addr(4000 + k), content: Content::Tone },
        Msg { address: addr(LONG + 123_456 + k), content: Content::Tone },
        Msg { address: addr(5000 + k), content: Content::Short(b"911") },
        Msg { address: addr(LONG + 40_000 + k), content: Content::Short(b"12345678") },
    ]
}

/// What [`traffic`] should come out as.
pub fn wanted(k: u64, phase: Phase) -> Vec<Got> {
    let page = |capcode: u64, kind: Kind, text: &str| Got {
        phase: phase.letter(),
        capcode: Some(capcode),
        kind,
        text: text.into(),
        fragment: None,
        number: None,
        checked: None,
        errors: 0,
        truncated: false,
    };
    let whole = Some((3, false, 0));
    vec![
        Got { fragment: whole, checked: Some(true), ..page(1000 + k, Kind::Alpha, "FLEX TEST PAGE 123") },
        Got { fragment: whole, checked: Some(true), ..page(LONG + 70_000 * k + 5, Kind::Alpha, "to a long address") },
        Got { checked: Some(true), ..page(2000 + k, Kind::Numeric, "0123456789") },
        Got { checked: Some(true), ..page(LONG + 9 + k, Kind::Numeric, "555-0199 U [12]") },
        Got { checked: Some(true), number: Some(17), ..page(3000 + k, Kind::Numeric, "4155550100") },
        page(4000 + k, Kind::Tone, ""),
        page(LONG + 123_456 + k, Kind::Tone, ""),
        page(5000 + k, Kind::Numeric, "911"),
        page(LONG + 40_000 + k, Kind::Numeric, "12345678"),
    ]
}

/// A frame of [`traffic`] in every phase of `mode`, and what should be heard.
pub fn busy(mode: Mode, cycle: u8, frame: u8) -> (Vec<u8>, Vec<Got>) {
    let phases: Vec<_> = (0..mode.phases().len()).map(|k| encode::phase(&traffic(k as u64)).expect("it fits")).collect();
    let want = mode.phases().iter().enumerate().flat_map(|(k, &p)| wanted(k as u64, p)).collect();
    (send(mode, cycle, frame, &phases), want)
}
