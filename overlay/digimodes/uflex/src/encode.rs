//! Pages to a frame's symbols: for testing the receiver, and for a bench generator.
//!
//! [`phase`] lays one phase's pages out as its 88 information words; [`frame`] sends a frame carrying the phases
//! given, as the level of each symbol. Sync 2's content is as the author recalls it (dotting and a 16-bit pattern,
//! then both inverted); [`crate::Receiver`] only counts its symbols.

use crate::decode::{Address, NUMERIC};
use crate::{code, Mode, WORDS};

/// What a page carries.
#[derive(Clone, Copy, Debug)]
pub enum Content<'a> {
    /// Address only: the pager just beeps.
    Tone,
    /// Up to 3 digits in the vector itself (8 on a long address).
    Short(&'a [u8]),
    /// Digits from [`NUMERIC`], up to 41; other characters are sent as spaces.
    Numeric(&'a [u8]),
    /// As [`Content::Numeric`], up to 39, with a message number (0 to 63).
    Numbered { number: u8, text: &'a [u8] },
    /// 7-bit characters. `fragment` is 3 for a whole message or a message's first piece, then 0, 1, 2, 0 for the
    /// pieces after; `more` says another piece follows; `number` (0 to 63) is the same on all of a message's.
    Alpha { text: &'a [u8], fragment: u8, more: bool, number: u8 },
}

impl<'a> Content<'a> {
    /// A whole alphanumeric message.
    pub const fn alpha(text: &'a [u8]) -> Self {
        Content::Alpha { text, fragment: 3, more: false, number: 0 }
    }
}

/// A page to send.
#[derive(Clone, Copy, Debug)]
pub struct Msg<'a> {
    pub address: Address,
    pub content: Content<'a>,
}

/// A numeric character's code. A space is code 12 (the table's other space, 10, is the spare code).
fn digit(c: u8) -> u32 {
    match c {
        b' ' => 12,
        _ => NUMERIC.iter().position(|&d| d == c).unwrap_or(12) as u32,
    }
}

/// A numeric message's words: `skip` header bits (the first two left for the check), 4 bits a digit, spaces to
/// the end of the last word. Returns how many words.
fn numeric(text: &[u8], skip: usize, header: u32, body: &mut [u32; WORDS]) -> usize {
    let n = (skip + 4 * text.len()).div_ceil(21).clamp(1, 8);
    body[0] = header;
    for d in 0..(n * 21 - skip) / 4 {
        let v = text.get(d).map_or(12, |&c| digit(c));
        for b in 0..4 {
            let pos = skip + 4 * d + b;
            body[pos / 21] |= ((v >> b) & 1) << (pos % 21);
        }
    }
    n
}

/// One phase's pages as its 88 information words: the block information word, the addresses, a vector for each
/// address word, the messages, then idle words. `None` if they don't fit, a message is too long for its kind, or
/// a number is out of range.
pub fn phase(msgs: &[Msg]) -> Option<[u32; WORDS]> {
    let addresses: usize = msgs.iter().map(|m| 1 + m.address.second.is_some() as usize).sum();
    let (first, vectors) = (1, 1 + addresses);
    // where the next message word goes
    let mut next = vectors + addresses;
    if next > WORDS || vectors > 0x3F {
        return None;
    }
    let mut w = [0u32; WORDS];
    w[0] = code::with_check((vectors as u32) << 10);
    let mut a = first;
    for m in msgs {
        let j = vectors + (a - first);
        let long = m.address.second.is_some();
        w[a] = m.address.first & code::INFO;
        if let Some(second) = m.address.second {
            w[a + 1] = second & code::INFO;
        }
        a += 1 + long as usize;

        // The message's words (on a long address the first goes into the second vector word), and the vector but
        // for where the message starts.
        let mut body = [0u32; WORDS];
        let (n, vector) = match m.content {
            Content::Tone => (0, 2 << 4 | 1 << 7),
            Content::Short(text) => {
                if text.len() > if long { 8 } else { 3 } {
                    return None;
                }
                let d = |k: usize| text.get(k).map_or(12, |&c| digit(c));
                if long {
                    body[0] = (0..5).fold(0, |v, k| v | d(3 + k) << (4 * k));
                }
                (long as usize, 2 << 4 | d(0) << 9 | d(1) << 13 | d(2) << 17)
            }
            Content::Numeric(text) | Content::Numbered { text, .. } => {
                let (kind, skip, header) = match m.content {
                    Content::Numbered { number, .. } if number < 64 => (7, 10, (number as u32) << 2),
                    Content::Numbered { .. } => return None,
                    _ => (3, 2, 0),
                };
                if skip + 4 * text.len() > 8 * 21 {
                    return None;
                }
                let n = numeric(text, skip, header, &mut body);
                let sum: u32 = body[..n].iter().map(|&x| code::groups(x)).sum::<u32>() & 0xFF;
                let check = !((sum & 0x3F) + (sum >> 6)) & 0x3F;
                body[0] |= check >> 4;
                (n, kind << 4 | (n as u32 - 1) << 14 | (check & 0xF) << 17)
            }
            Content::Alpha { text, fragment, more, number } => {
                if fragment > 3 || number > 63 {
                    return None;
                }
                // 7-bit fields after the header word: the signature first on a first fragment, ETX to fill
                let sign = (fragment == 3) as usize;
                let signature = !text.iter().map(|&c| (c & 0x7F) as u32).sum::<u32>() & 0x7F;
                let n = 1 + (sign + text.len()).div_ceil(3);
                if n > WORDS {
                    return None;
                }
                for f in 0..(n - 1) * 3 {
                    let v = if f < sign { signature } else { text.get(f - sign).map_or(3, |&c| (c & 0x7F) as u32) };
                    body[1 + f / 3] |= v << (7 * (f % 3));
                }
                body[0] = (more as u32) << 10 | (fragment as u32) << 11 | (number as u32) << 13;
                let sum: u32 = body[..n].iter().map(|&x| code::groups(x)).sum();
                body[0] |= !sum & 0x3FF;
                (n, 5 << 4 | (n as u32) << 14)
            }
        };
        let rest = if long { n.saturating_sub(1) } else { n };
        if next + rest > WORDS {
            return None;
        }
        if long {
            w[j + 1] = body[0];
        }
        w[next..next + rest].copy_from_slice(&body[n - rest..n]);
        let start = if n > 0 && !matches!(m.content, Content::Short(_)) { (next as u32) << 7 } else { 0 };
        w[j] = code::with_check(vector | start);
        next += rest;
    }
    // Idle words: all zeros and all ones in turn.
    for (i, x) in w.iter_mut().enumerate().skip(next) {
        *x = if i % 2 == 0 { 0 } else { code::INFO };
    }
    Some(w)
}

fn two(bit: bool) -> u8 {
    if bit {
        3
    } else {
        0
    }
}

/// The level for a four-level symbol's two bits: 00, 01, 11, 10 from the lowest frequency up.
fn four(first: bool, second: bool) -> u8 {
    match (first, second) {
        (false, false) => 0,
        (false, true) => 1,
        (true, true) => 2,
        (true, false) => 3,
    }
}

/// `n` bits of `v` on two levels, the top one first.
fn bits(v: u64, n: u32, out: &mut impl FnMut(u8)) {
    for i in (0..n).rev() {
        out(two((v >> i) & 1 != 0));
    }
}

/// One frame: sync 1, the frame information word, sync 2 and the eleven blocks, as the level (0 to 3) of each
/// symbol. The sync part is 144 symbols at 1600 a second; the rest is at `mode`'s rate. `phases` are the
/// information words of each phase `mode` carries, in [`Mode::phases`]' order ([`phase`] makes them).
///
/// Panics if `phases` is not one for each of the mode's phases, or `cycle` is over 14 or `frame` over 127.
pub fn frame(mode: Mode, cycle: u8, frame: u8, phases: &[[u32; WORDS]], mut out: impl FnMut(u8)) {
    assert!(phases.len() == mode.phases().len() && cycle < 15 && frame < 128, "a phase for each of the mode's, cycle 0 to 14, frame 0 to 127");
    let code = crate::SYNC_CODES.iter().find(|(_, m)| *m == mode).map_or(0, |&(c, _)| c);
    let a = (code as u64) << 16 | (crate::SYNC_MARKER >> 16) as u64;
    bits(0xAAAA_AAAA, 32, &mut out);
    bits(a, 32, &mut out);
    bits(crate::SYNC_MARKER as u64 & 0xFFFF, 16, &mut out);
    bits(!a, 32, &mut out);
    let info = code::encode(code::with_check((cycle as u32) << 4 | (frame as u32) << 8));
    for i in 0..32 {
        out(two((info >> i) & 1 != 0));
    }
    // Sync 2, 25 ms: dotting and a 16-bit pattern, then both inverted.
    let half = mode.baud() as u32 / 80;
    for invert in [0u64, !0] {
        bits(0xAAAA_AAAA ^ invert, half - 16, &mut out);
        bits(0xED84 ^ invert, 16, &mut out);
    }
    let mut cw = [[0u32; WORDS]; 4];
    for (p, words) in phases.iter().enumerate() {
        for (c, &w) in cw[p].iter_mut().zip(words) {
            *c = code::encode(w);
        }
    }
    for block in 0..11 {
        for column in 0..32 {
            for row in 0..8 {
                let b = |p: usize| (cw[p][block * 8 + row] >> column) & 1 != 0;
                match mode {
                    Mode::S1600L2 => out(two(b(0))),
                    Mode::S1600L4 => out(four(b(0), b(1))),
                    Mode::S3200L2 => {
                        out(two(b(0)));
                        out(two(b(1)));
                    }
                    Mode::S3200L4 => {
                        out(four(b(0), b(1)));
                        out(four(b(2), b(3)));
                    }
                }
            }
        }
    }
}
