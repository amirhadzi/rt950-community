//! One phase of a frame: its 88 codewords to pages.
//!
//! The words in order: the block information word (where the fields start), the address field, the vector field
//! (one vector word for each address word, in the same order), the message field, then idle words. An address is
//! one word or two (a long address); its vector says what kind of page it is and where its message words are. On
//! a long address the vector takes two words too, and the second of them is the message's first word.
//!
//! Field layouts are from Motorola's published FLEXchip data sheet (MC68175, appendices A and B). The block
//! information word's layout and the 4-bit check rule are as open FLEX decoders have long used them.

use crate::{code, Mode, Phase, WORDS};

/// The 16 numeric characters. A is spare (shown as a space), B is "U" for urgent, C is the space that also fills
/// the last word, then hyphen and brackets.
pub const NUMERIC: &[u8; 16] = b"0123456789 U -][";

/// What a long address adds to its two words to make its capcode.
const LONG_BASE: u64 = 2_068_480;

/// Where a page was heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub mode: Mode,
    /// 0 to 14: a cycle is four minutes, fifteen to the hour.
    pub cycle: u8,
    /// 0 to 127 within the cycle.
    pub frame: u8,
    pub phase: Phase,
}

/// What range an address word is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// No address: all zeros or all ones.
    Idle,
    /// The first word of a long address.
    Long1,
    /// A one-word address: the usual kind.
    Short,
    /// The second word of a long address.
    Long3,
    /// The second word of a long address.
    Long4,
    /// One-word addresses kept back.
    Reserved,
    InfoService,
    Network,
    /// One of the 16 addresses a short instruction lends to a group for one frame.
    Temporary,
    Operator,
    /// The first word of a long address, or the second after a [`Class::Long1`] word.
    Long2,
}

/// The range a 21-bit address word is in.
pub const fn class(word: u32) -> Class {
    match word & code::INFO {
        0 | 0x1F_FFFF => Class::Idle,
        0x00_0001..=0x00_8000 => Class::Long1,
        0x00_8001..=0x1E_0000 => Class::Short,
        0x1E_0001..=0x1E_8000 => Class::Long3,
        0x1E_8001..=0x1F_0000 => Class::Long4,
        0x1F_0001..=0x1F_27FF => Class::Reserved,
        0x1F_2800..=0x1F_67FF => Class::InfoService,
        0x1F_6800..=0x1F_77FF => Class::Network,
        0x1F_7800..=0x1F_780F => Class::Temporary,
        0x1F_7810..=0x1F_781F => Class::Operator,
        0x1F_7820..=0x1F_7FFE => Class::Reserved,
        _ => Class::Long2,
    }
}

/// A pager address as sent: one 21-bit word, or two for a long address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub first: u32,
    pub second: Option<u32>,
}

impl Address {
    pub const fn class(&self) -> Class {
        class(self.first)
    }

    /// The number a pager is known by. One-word addresses count from 1 at the first short address. Long addresses
    /// whose second word is a [`Class::Long2`] word start at 2,101,249; the other long sets have no capcode here
    /// (`None`), their rule not being in the sources this was written from.
    pub fn capcode(&self) -> Option<u64> {
        match self.second {
            None => (self.first > 0x8000).then(|| (self.first - 0x8000) as u64),
            Some(s) if matches!((class(self.first), class(s)), (Class::Long1, Class::Long2)) => {
                Some(self.first as u64 + ((0x1F_FFFF - (s & code::INFO) as u64) << 15) + LONG_BASE)
            }
            Some(_) => None,
        }
    }

    /// The address a capcode stands for; `None` for a number no address has.
    pub fn from_capcode(capcode: u64) -> Option<Address> {
        if capcode <= 0x1F_7FFE - 0x8000 {
            let first = capcode as u32 + 0x8000;
            let one = !matches!(class(first), Class::Idle | Class::Long1 | Class::Long2 | Class::Long3 | Class::Long4);
            return one.then_some(Address { first, second: None });
        }
        let c = capcode.checked_sub(LONG_BASE).filter(|&c| c > 0)?;
        let first = (c - 1) % 0x8000 + 1;
        let k = (c - first) / 0x8000;
        (1..=0x8000).contains(&k).then(|| Address { first: first as u32, second: Some(0x1F_FFFF - k as u32) })
    }
}

/// What a page carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Nothing: the pager just beeps.
    Tone,
    /// Digits ([`NUMERIC`]): a short message held in the vector itself, or a standard, special-format or numbered
    /// numeric message ([`Page::vector`] says which).
    Numeric,
    /// 7-bit characters.
    Alpha,
    /// HEX or binary data: reported, not decoded.
    Binary,
    /// A secure message: reported, not decoded.
    Secure,
    /// A short instruction lending temporary address `temporary` (0 to 15) to this address for frame `frame`: how
    /// a group call is set up.
    Assign { temporary: u8, frame: u8 },
    /// Any other short instruction.
    Instruction,
}

/// An alphanumeric message's place among its fragments. A long message is sent in pieces, frames apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fragment {
    /// 3 on a message's first fragment, then 0, 1, 2, 0 and so on.
    pub number: u8,
    /// More fragments of this message follow in later frames.
    pub more: bool,
    /// The message's number, 0 to 63: the same on all its fragments.
    pub message: u8,
}

impl Fragment {
    pub const fn first(&self) -> bool {
        self.number == 3
    }
}

/// A received page.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    pub at: At,
    pub address: Address,
    /// Index of the first address word in this phase, in the range 0 to 87.
    pub word_index: u8,
    /// Sent among the frame's priority addresses.
    pub priority: bool,
    pub kind: Kind,
    /// The vector's type bits, 0 to 7: 3 standard numeric, 4 special format, 7 numbered; 5 alphanumeric.
    pub vector: u8,
    /// Digits or characters, fill taken off the end. Characters are as sent, control characters included.
    pub text: &'a [u8],
    /// Alphanumeric pages only.
    pub fragment: Option<Fragment>,
    /// A numbered numeric page's message number.
    pub number: Option<u8>,
    /// Whether the message's own check sum held; `None` for a page with no message words, or with a word that
    /// could not be corrected.
    pub checked: Option<bool>,
    /// Message words that could not be corrected; their bits are in the text as received.
    pub errors: u8,
    /// The text was longer than the buffer; its end is missing.
    pub truncated: bool,
}

/// What became of a phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseState {
    /// Nothing sent in it.
    Idle,
    /// Its block information word was read and its pages reported.
    Read,
    /// Its block information word could not be read: whatever it carried is lost.
    Unreadable,
}

/// One phase of a frame, after its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub phase: Phase,
    pub state: PhaseState,
    /// Pages reported.
    pub pages: u8,
    /// Addresses whose address or vector word could not be used.
    pub lost: u8,
    /// Codewords of the 88 that could not be corrected.
    pub bad_words: u8,
    /// Bit errors corrected in the others.
    pub corrected: u16,
}

/// Where a page's message words are: `n` words from `start`, but on a long address the first is `first` (the
/// second vector word) and `start` is where the second one is.
#[derive(Clone, Copy)]
struct Words {
    first: Option<usize>,
    start: usize,
    n: usize,
}

impl Words {
    fn at(&self, k: usize) -> usize {
        match self.first {
            Some(f) if k == 0 => f,
            Some(_) => self.start + k - 1,
            None => self.start + k,
        }
    }

    /// The words are all in the frame, and after the vector at word `vector`.
    fn fit(&self, vector: usize) -> bool {
        let by_start = self.first.is_none() || self.n > 1;
        self.n > 0 && self.at(0) < WORDS && self.at(self.n - 1) < WORDS && (!by_start || self.start > vector)
    }

    fn bad(&self, bad: u128) -> u8 {
        (0..self.n).filter(|&k| (bad >> self.at(k)) & 1 != 0).count() as u8
    }
}

struct Text<'a> {
    buf: &'a mut [u8],
    len: usize,
    truncated: bool,
}

impl Text<'_> {
    fn put(&mut self, c: u8) {
        if self.len < self.buf.len() {
            self.buf[self.len] = c;
            self.len += 1;
        } else {
            self.truncated = true;
        }
    }

    fn trim(&mut self, fill: impl Fn(u8) -> bool) {
        while self.len > 0 && fill(self.buf[self.len - 1]) {
            self.len -= 1;
        }
    }
}

/// A numeric message's digits: its words' bits in the order sent, `skip` header bits, then 4 bits a digit.
fn numeric(cw: &[u32; WORDS], m: Words, skip: usize, t: &mut Text) {
    let (mut digit, mut pos) = (0, 0);
    for k in 0..m.n {
        let w = cw[m.at(k)];
        for b in 0..21 {
            if pos >= skip {
                digit |= ((w >> b) & 1) << ((pos - skip) % 4);
                if (pos - skip) % 4 == 3 {
                    t.put(NUMERIC[digit as usize]);
                    digit = 0;
                }
            }
            pos += 1;
        }
    }
}

/// A numeric message's 6-bit check: 4 bits in the vector (`low`), 2 at the start of the first word.
fn numeric_check(cw: &[u32; WORDS], m: Words, low: u32) -> bool {
    let first = cw[m.at(0)];
    let sum: u32 = (0..m.n).map(|k| code::groups(if k == 0 { first & !3 } else { cw[m.at(k)] })).sum();
    let sum = sum & 0xFF;
    let sum = (sum & 0x3F) + (sum >> 6);
    !sum & 0x3F == (low | (first & 3) << 4)
}

/// An alphanumeric fragment's characters: three to a word after the header word. A message's first fragment
/// opens with a 7-bit signature, which is not text.
fn alpha(cw: &[u32; WORDS], m: Words, first_fragment: bool, t: &mut Text) {
    for k in 1..m.n {
        let w = cw[m.at(k)];
        for c in 0..3 {
            if k > 1 || c > 0 || !first_fragment {
                t.put(((w >> (7 * c)) & 0x7F) as u8);
            }
        }
    }
}

/// An alphanumeric fragment's 10-bit check, in its header word.
fn alpha_check(cw: &[u32; WORDS], m: Words) -> bool {
    let header = cw[m.at(0)];
    let sum: u32 = (0..m.n).map(|k| code::groups(if k == 0 { header & !0x3FF } else { cw[m.at(k)] })).sum();
    !sum & 0x3FF == header & 0x3FF
}

/// One phase's codewords, as received (bit 0 first), to its pages. The codewords are corrected in place and left
/// as their 21 information bits. `text` is where a page's characters are put while `found` looks at it.
pub fn phase<const N: usize>(cw: &mut [u32; WORDS], at: At, text: &mut [u8; N], found: impl FnMut(&Page)) -> Summary {
    let (mut bad, mut corrected) = (0u128, 0u16);
    for (i, w) in cw.iter_mut().enumerate() {
        match code::correct(*w) {
            Some((info, n)) => {
                *w = info;
                corrected += n as u16;
            }
            None => {
                *w &= code::INFO;
                bad |= 1 << i;
            }
        }
    }
    phase_info(cw, bad, corrected, at, text, found)
}

/// Walk the fields after error correction. A set bit in `bad` marks an unusable information word.
pub(crate) fn phase_info(cw: &[u32; WORDS], bad: u128, corrected: u16, at: At, text: &mut [u8], mut found: impl FnMut(&Page)) -> Summary {
    let ok = |i: usize| i < WORDS && (bad >> i) & 1 == 0;
    let mut sum = Summary { phase: at.phase, state: PhaseState::Unreadable, pages: 0, lost: 0, bad_words: bad.count_ones() as u8, corrected };

    // The block information word: i4 to i7 how many of the first addresses are priority ones, i8 and i9 how many
    // more information words follow it, i10 to i15 the word the vector field starts at.
    let biw = cw[0];
    if !ok(0) {
        return sum;
    }
    if biw == 0 || biw == code::INFO {
        sum.state = PhaseState::Idle;
        return sum;
    }
    let (first, vectors) = (1 + ((biw >> 8) & 3) as usize, ((biw >> 10) & 0x3F) as usize);
    if !code::checked(biw) || vectors < first {
        return sum;
    }
    sum.state = PhaseState::Read;
    let priority = ((biw >> 4) & 0xF) as usize;

    let mut i = first;
    while i < vectors {
        // address word a, its vector word j
        let (a, j) = (i, vectors + (i - first));
        i += 1;
        if j >= WORDS {
            break;
        }
        if !ok(a) {
            sum.lost += 1;
            continue;
        }
        let mut address = Address { first: cw[a], second: None };
        match class(cw[a]) {
            // nothing, or the second word of a long address whose first was lost
            Class::Idle | Class::Long3 | Class::Long4 => continue,
            c @ (Class::Long1 | Class::Long2) => {
                if i < vectors && !ok(i) {
                    i += 1;
                    sum.lost += 1;
                    continue;
                }
                let pair = i < vectors && matches!((c, class(cw[i])), (Class::Long1, Class::Long2) | (_, Class::Long3 | Class::Long4));
                if !pair {
                    continue;
                }
                address.second = Some(cw[i]);
                i += 1;
            }
            _ => {}
        }
        let v = cw[j];
        if !ok(j) || !code::checked(v) {
            sum.lost += 1;
            continue;
        }

        // The vector: i4 to i6 its type; for a message, i7 to i13 the word it starts at and the rest its length.
        let long = address.second.is_some();
        let vector = ((v >> 4) & 7) as u8;
        let m = Words { first: long.then_some(j + 1), start: ((v >> 7) & 0x7F) as usize, n: 0 };
        let mut t = Text { buf: &mut text[..], len: 0, truncated: false };
        let mut page = Page {
            at,
            address,
            word_index: a as u8,
            priority: a - first < priority,
            kind: Kind::Tone,
            vector,
            text: &[],
            fragment: None,
            number: None,
            checked: None,
            errors: 0,
            truncated: false,
        };
        match vector {
            // Short message or tone only. Type 0 (i7, i8) has three digits in the vector; a long address has five
            // more in its second vector word.
            2 => {
                if (v >> 7) & 3 == 0 {
                    for d in 0..3 {
                        t.put(NUMERIC[((v >> (9 + 4 * d)) & 0xF) as usize]);
                    }
                    if long && ok(j + 1) {
                        for d in 0..5 {
                            t.put(NUMERIC[((cw[j + 1] >> (4 * d)) & 0xF) as usize]);
                        }
                    }
                    t.trim(|c| c == b' ');
                    if t.len > 0 {
                        page.kind = Kind::Numeric;
                    }
                }
            }
            // Numeric: i14 to i16 one less than the number of words, i17 to i20 four of the six check bits. The
            // first word opens with the other two; a numbered message then has its number, 6 bits, and two flags.
            3 | 4 | 7 => {
                let m = Words { n: ((v >> 14) & 7) as usize + 1, ..m };
                if !m.fit(j) {
                    sum.lost += 1;
                    continue;
                }
                page.kind = Kind::Numeric;
                page.errors = m.bad(bad);
                if vector == 7 {
                    page.number = Some(((cw[m.at(0)] >> 2) & 0x3F) as u8);
                }
                numeric(cw, m, if vector == 7 { 10 } else { 2 }, &mut t);
                t.trim(|c| c == b' ');
                if page.errors == 0 {
                    page.checked = Some(numeric_check(cw, m, (v >> 17) & 0xF));
                }
            }
            // Alphanumeric: i14 to i20 the number of words, the header word included. The header: i0 to i9 the
            // fragment's check, i10 more to come, i11 and i12 the fragment number, i13 to i18 the message number.
            5 => {
                let m = Words { n: ((v >> 14) & 0x7F) as usize, ..m };
                if !m.fit(j) {
                    sum.lost += 1;
                    continue;
                }
                let h = cw[m.at(0)];
                let fragment = Fragment { number: ((h >> 11) & 3) as u8, more: (h >> 10) & 1 != 0, message: ((h >> 13) & 0x3F) as u8 };
                page.kind = Kind::Alpha;
                page.fragment = Some(fragment);
                page.errors = m.bad(bad);
                alpha(cw, m, fragment.first(), &mut t);
                t.trim(|c| c == 0x03 || c == 0);
                if page.errors == 0 {
                    page.checked = Some(alpha_check(cw, m));
                }
            }
            6 => page.kind = Kind::Binary,
            0 => page.kind = Kind::Secure,
            // Short instruction: i7 to i9 its type; type 0 lends temporary address i17 to i20 for frame i10 to
            // i16.
            _ => {
                page.kind = if (v >> 7) & 7 == 0 {
                    Kind::Assign { temporary: ((v >> 17) & 0xF) as u8, frame: ((v >> 10) & 0x7F) as u8 }
                } else {
                    Kind::Instruction
                };
            }
        }
        let (len, truncated) = (t.len, t.truncated);
        page.text = &text[..len];
        page.truncated = truncated;
        sum.pages += 1;
        found(&page);
    }
    sum
}
