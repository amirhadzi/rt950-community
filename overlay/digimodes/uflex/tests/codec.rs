//! The codeword and its checks, sync 1, addresses, and encode-decode round trips of whole frames at every speed.
//!
//! Everything here is checked against this crate's own encoder and the published layouts it was written from.
//! No recording of a live FLEX signal has been through it yet.

mod common;
use common::*;
use uflex::encode::{self, Content, Msg};
use uflex::{code, decode, modem, Address, At, Class, Mode, Phase, PhaseState, Receiver, SYNC_CODES, WORDS};

#[test]
fn fixed_phase_1600_receives_all_sample_offsets_and_rejects_bad_headers() {
    let (levels, expected) = busy(Mode::S1600L2, 7, 28);
    let run = |levels: &[u8], start: usize, invert: bool| {
        let mut rx = uflex::Fixed1600::<256>::new();
        let mut heard = Heard::default();
        for _ in 0..start { rx.push(0, |e| heard.take(e)); }
        for &level in levels {
            let x = if (level >= 2) ^ invert { 8500 } else { -8500 };
            for _ in 0..15 { rx.push(x, |e| heard.take(e)); }
        }
        for _ in 0..30 { rx.push(0, |e| heard.take(e)); }
        heard
    };
    for start in 0..15 {
        for invert in [false, true] {
            let h = run(&levels, start, invert);
            assert_eq!(h.frames.len(), 1, "offset {start}, polarity {invert}");
            assert_eq!((h.frames[0].cycle, h.frames[0].frame, h.frames[0].inverted), (7, 28, invert));
            assert_eq!(h.pages, expected);
        }
    }
    // Flip four bits in the final 16 sync bits, or three within the BCH-protected FIW.
    for errors in [&[96, 100, 104, 108][..], &[113, 117, 121][..]] {
        let mut damaged = levels.clone();
        for &bit in errors { damaged[bit] = 3 - damaged[bit]; }
        let h = run(&damaged, 4, false);
        assert!(h.frames.is_empty() && h.pages.is_empty());
    }
}

/// The codeword as the published description has it: the first bit sent is the top term of a polynomial of 31,
/// the generator divides it, and the 32nd bit makes the parity even. Worked out here without the crate's code.
#[test]
fn codeword_is_bch_31_21_first_bit_first() {
    let mut rng = Rng(1);
    for _ in 0..200 {
        let info = (rng.next() & 0x1F_FFFF) as u32;
        let cw = code::encode(info);
        assert_eq!(cw & code::INFO, info, "the information bits come first, as they are");
        assert_eq!(cw.count_ones() % 2, 0, "even parity over the 32 bits");
        let mut rem = 0u32;
        for i in 0..31 {
            rem = rem << 1 | ((cw >> i) & 1);
            if rem & 0x400 != 0 {
                rem ^= 0x769;
            }
        }
        assert_eq!(rem, 0, "x^10 + x^9 + x^8 + x^6 + x^5 + x^3 + 1 divides the first 31 bits");
        assert_eq!(code::correct(cw), Some((info, 0)));
        for i in 0..32 {
            assert_eq!(code::correct(cw ^ 1 << i), Some((info, 1)));
            for j in i + 1..32 {
                assert_eq!(code::correct(cw ^ 1 << i ^ 1 << j), Some((info, 2)), "bits {i} {j}");
                // three errors are never corrected into something else
                if j + 1 < 32 {
                    assert_eq!(code::correct(cw ^ 1 << i ^ 1 << j ^ 1 << (j + 1)), None, "bits {i} {j} {}", j + 1);
                }
            }
        }
    }
    // the idle words are codewords
    assert_eq!(code::encode(0), 0);
    assert_eq!(code::encode(code::INFO), u32::MAX);
}

#[test]
fn four_bit_check() {
    let mut rng = Rng(2);
    for _ in 0..1000 {
        let w = code::with_check(rng.next() as u32);
        assert!(w <= code::INFO && code::checked(w));
        for i in 0..21 {
            assert!(!code::checked(w ^ 1 << i), "a wrong bit {i} is caught");
        }
    }
}

/// The five mode patterns are 8 bits apart from each other, and from each other's complements: a set made to be
/// told apart, which they would not be if one were misremembered.
#[test]
fn sync_patterns_are_far_apart() {
    for (i, &(a, _)) in SYNC_CODES.iter().enumerate() {
        for &(b, _) in &SYNC_CODES[i + 1..] {
            assert_eq!((a ^ b).count_ones(), 8, "{a:04X} {b:04X}");
            assert_eq!((a ^ !b).count_ones(), 8, "{a:04X} and {b:04X} inverted");
        }
    }
    for mode in MODES {
        assert!(SYNC_CODES.iter().any(|&(_, m)| m == mode), "{mode:?} has a pattern");
    }
}

#[test]
fn addresses_and_capcodes() {
    assert_eq!(addr(1), Address { first: 0x8001, second: None });
    assert_eq!(addr(1_933_312), Address { first: 0x1E_0000, second: None });
    assert_eq!(addr(LONG), Address { first: 1, second: Some(0x1F_FFFE) });
    assert_eq!(addr(LONG + 0x8000), Address { first: 1, second: Some(0x1F_FFFD) });
    assert_eq!(addr(LONG + 0x7FFF), Address { first: 0x8000, second: Some(0x1F_FFFE) });
    // the temporary addresses a group call uses
    assert_eq!(addr(2_029_568).class(), Class::Temporary);
    assert_eq!(addr(2_029_583).class(), Class::Temporary);
    // no address: zero, the second words of long addresses, the gap below the long ones
    for c in [0, 1_933_313, 1_998_848, 2_031_615, 2_068_480, LONG - 1] {
        assert_eq!(Address::from_capcode(c), None, "{c}");
    }
    let mut rng = Rng(3);
    for _ in 0..10_000 {
        let c = match rng.next() % 3 {
            0 => 1 + rng.next() % 1_933_312,
            1 => LONG + rng.next() % 1_000_000,
            _ => LONG + rng.next() % (0x8000 * 0x8000),
        };
        assert_eq!(addr(c).capcode(), Some(c));
        assert_eq!(addr(c).second.is_some(), c >= LONG);
    }
    // each range of the address word table
    for (word, class) in [
        (0, Class::Idle),
        (1, Class::Long1),
        (0x8000, Class::Long1),
        (0x8001, Class::Short),
        (0x1E_0000, Class::Short),
        (0x1E_0001, Class::Long3),
        (0x1E_8001, Class::Long4),
        (0x1F_0001, Class::Reserved),
        (0x1F_2800, Class::InfoService),
        (0x1F_6800, Class::Network),
        (0x1F_7800, Class::Temporary),
        (0x1F_7810, Class::Operator),
        (0x1F_7820, Class::Reserved),
        (0x1F_7FFF, Class::Long2),
        (0x1F_FFFE, Class::Long2),
        (0x1F_FFFF, Class::Idle),
    ] {
        assert_eq!(decode::class(word), class, "{word:06X}");
    }
}

/// Every kind of page in every phase, at every speed, two frames back to back after some noise.
#[test]
fn every_mode_round_trips() {
    let mut rng = Rng(4);
    for mode in MODES {
        let mut levels: Vec<u8> = (0..500).map(|_| if rng.next() & 1 == 0 { 0 } else { 3 }).collect();
        let (first, want) = busy(mode, 3, 126);
        assert_eq!(first.len(), SYNC + mode.baud() as usize * 1785 / 1000, "{mode:?}: 1.875 s");
        levels.extend(&first);
        levels.extend(busy(mode, 3, 127).0);
        let mut rx: Receiver = Receiver::new();
        let h = hear(&mut rx, &levels);
        let frames: Vec<_> = h.frames.iter().map(|f| (f.mode, f.cycle, f.frame, f.inverted, f.corrected)).collect();
        assert_eq!(frames, [(mode, 3, 126, false, 0), (mode, 3, 127, false, 0)], "{mode:?}");
        assert_eq!(h.pages, [want.clone(), want].concat(), "{mode:?}");
        assert_eq!(h.phases.len(), 2 * mode.phases().len());
        for s in &h.phases {
            assert_eq!((s.state, s.pages, s.lost, s.bad_words, s.corrected), (PhaseState::Read, 9, 0, 0, 0), "{mode:?} {s:?}");
        }
        assert_eq!(rx.rate(), (1600, 2), "back at sync 1's speed after the frame");
    }
}

/// A receiver whose discriminator is the other way up hears the same.
#[test]
fn either_polarity() {
    for mode in MODES {
        let (levels, want) = busy(mode, 14, 0);
        let upside_down: Vec<u8> = levels.iter().map(|l| 3 - l).collect();
        let mut rx: Receiver = Receiver::new();
        let h = hear(&mut rx, &upside_down);
        assert!(h.frames[0].inverted, "{mode:?}");
        assert_eq!(h.pages, want, "{mode:?}");
    }
}

/// Sync 1 with bits wrong: two in each copy of the mode pattern and three in the 32 between them still sync; a
/// fourth wrong bit there doesn't.
#[test]
fn sync_with_errors() {
    for mode in MODES {
        let (clean, want) = busy(mode, 0, 1);
        let mut levels = clean.clone();
        for i in [33, 47, 50, 63, 79, 80, 95] {
            levels[i] = 3 - levels[i];
        }
        let mut rx: Receiver = Receiver::new();
        assert_eq!(hear(&mut rx, &levels).pages, want, "{mode:?}");
        levels[70] = 3 - levels[70];
        let mut rx: Receiver = Receiver::new();
        assert!(hear(&mut rx, &levels).frames.is_empty(), "{mode:?}: four wrong in the marker");
    }
}

#[test]
fn no_sync_in_noise() {
    let mut rng = Rng(5);
    let mut rx: Receiver = Receiver::new();
    let levels: Vec<u8> = (0..2_000_000).map(|_| (rng.next() >> 33) as u8 & 3).collect();
    let h = hear(&mut rx, &levels);
    assert!(h.frames.is_empty() && h.pages.is_empty() && h.phases.is_empty());
}

/// 1600 bit/s: two wrong bits in every codeword of the frame, then a burst of 16 symbols, are all corrected. A
/// burst of 24 in a block of idle words costs that block's eight codewords and no page.
#[test]
fn errors_and_bursts_at_1600() {
    let (clean, want) = busy(Mode::S1600L2, 7, 64);
    let data = SYNC + 40; // sync 2 is 40 symbols at 1600
    let mut levels = clean.clone();
    for block in 0..11 {
        for row in 0..8 {
            let column = (block * 3 + row * 5) % 32;
            for c in [column, (column + 7) % 32] {
                let i = data + block * 256 + c * 8 + row;
                levels[i] = 3 - levels[i];
            }
        }
    }
    let mut rx: Receiver = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!(h.pages, want);
    assert_eq!((h.phases[0].bad_words, h.phases[0].corrected), (0, 176));

    let mut levels = clean.clone();
    for l in &mut levels[data + 3 * 256 + 37..][..16] {
        *l = 3 - *l;
    }
    let mut rx: Receiver = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!(h.pages, want);
    assert_eq!((h.phases[0].bad_words, h.phases[0].corrected), (0, 16));

    let mut levels = clean;
    for l in &mut levels[data + 10 * 256 + 100..][..24] {
        *l = 3 - *l;
    }
    let mut rx: Receiver = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!(h.pages, want);
    assert_eq!(h.phases[0].bad_words, 8);
}

/// 6400 bit/s: a symbol read as the level next to it has one wrong bit (the levels are Gray coded), which the
/// code corrects.
#[test]
fn level_slips_at_6400() {
    let (mut levels, want) = busy(Mode::S3200L4, 2, 9);
    let data = SYNC + 80;
    let mut slipped = 0;
    for k in (0..5632).filter(|k| k % 512 == 5 || k % 512 == 261) {
        let l = &mut levels[data + k];
        *l = if *l == 0 { 1 } else { *l - 1 };
        slipped += 1;
    }
    let mut rx: Receiver = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!(h.pages, want);
    assert_eq!(h.phases.iter().map(|s| s.bad_words as u32).sum::<u32>(), 0);
    assert_eq!(h.phases.iter().map(|s| s.corrected as u32).sum::<u32>(), slipped);
}

/// A long message in pieces: each is reported with its place, and only the first opens with the signature.
#[test]
fn fragments() {
    let pieces: [(&[u8], u8, bool); 3] = [(b"FIRST PIECE, ", 3, true), (b"the middle, ", 0, true), (b"and the end.", 1, false)];
    let mut rx: Receiver<1> = Receiver::new();
    for (n, &(text, fragment, more)) in pieces.iter().enumerate() {
        let msg = Msg { address: addr(123_456), content: Content::Alpha { text, fragment, more, number: 42 } };
        let h = hear(&mut rx, &send(Mode::S1600L2, 0, n as u8, &[encode::phase(&[msg]).unwrap()]));
        assert_eq!(h.pages.len(), 1);
        assert_eq!(h.pages[0].text.as_bytes(), text);
        assert_eq!((h.pages[0].fragment, h.pages[0].checked), (Some((fragment, more, 42)), Some(true)));
    }
}

/// A message word that arrives as a different valid codeword passes the code but not the message's own check;
/// one that can't be corrected is counted and the check left alone.
#[test]
fn message_checks() {
    let at = At { mode: Mode::S1600L2, cycle: 0, frame: 0, phase: Phase::A };
    let run = |words: &[u32; WORDS], spoil: &dyn Fn(&mut [u32; WORDS])| {
        let mut cw = words.map(code::encode);
        spoil(&mut cw);
        let (mut text, mut pages) = ([0u8; 64], Vec::new());
        let sum = decode::phase(&mut cw, at, &mut text, |p| pages.push(got(p)));
        (pages, sum)
    };
    for content in [Content::alpha(b"CHECK ME PLEASE"), Content::Numeric(b"0123456789012345"), Content::Numbered { number: 5, text: b"271828" }] {
        for long in [false, true] {
            let words = encode::phase(&[Msg { address: addr(if long { LONG + 77 } else { 77 }), content }]).unwrap();
            let (pages, sum) = run(&words, &|_| {});
            assert_eq!((pages[0].checked, pages[0].errors, sum.bad_words), (Some(true), 0, 0), "{content:?}");
            // the first message word: after the vector on a one-word address, in the second vector word on a long one
            let w = if long { 4 } else { 3 };
            let (pages, _) = run(&words, &|cw| cw[w] = code::encode(words[w] ^ 1 << 12));
            assert_eq!(pages[0].checked, Some(false), "{content:?} long {long}: word {w} changed");
            let (pages, _) = run(&words, &|cw| cw[w + 1] = code::encode(words[w + 1] ^ 1 << 3));
            assert_eq!(pages[0].checked, Some(false), "{content:?} long {long}: word {} changed", w + 1);
            let (pages, sum) = run(&words, &|cw| cw[w + 1] ^= 0b111);
            assert_eq!((pages[0].checked, pages[0].errors, sum.bad_words), (None, 1, 1), "{content:?} long {long}");
        }
    }
}

/// A vector or an address that can't be read loses its page and no other.
#[test]
fn lost_words_lose_one_page() {
    let at = At { mode: Mode::S1600L2, cycle: 0, frame: 0, phase: Phase::A };
    let words = encode::phase(&traffic(0)).unwrap();
    let want = wanted(0, Phase::A);
    let hear = |word: usize| {
        let mut cw = words.map(code::encode);
        cw[word] ^= 0b111;
        let (mut text, mut pages) = ([0u8; 64], Vec::new());
        let sum = decode::phase(&mut cw, at, &mut text, |p| pages.push(got(p)));
        (pages, sum)
    };
    // 13 address words from word 1, their vectors from word 14: a word, and the page that goes with it
    for (word, lost) in [(1, 0), (14, 0), (2, 1), (3, 1), (15, 1), (4, 2), (17, 2), (13, 8), (25, 8)] {
        let (pages, sum) = hear(word);
        let mut left = want.clone();
        left.remove(lost);
        assert_eq!(pages, left, "word {word}");
        assert_eq!((sum.pages, sum.lost, sum.bad_words), (8, 1, 1), "word {word}");
    }
    // A long address's second vector word holds message bits only. Here they are the last five of eight digits:
    // the page comes with the three the vector itself has.
    let (pages, sum) = hear(26);
    assert_eq!((pages.len(), pages[8].text.as_str(), sum.lost), (9, "123", 0));
    assert_eq!(pages[..8], want[..8]);
    // the block information word: the whole phase
    let mut cw = words.map(code::encode);
    cw[0] ^= 0b111;
    let mut text = [0u8; 64];
    let sum = decode::phase(&mut cw, at, &mut text, |_| panic!("no page"));
    assert_eq!(sum.state, PhaseState::Unreadable);
}

/// A receiver with room for fewer phases than the frame has reports the ones it keeps.
#[test]
fn fewer_phases_kept() {
    let (levels, want) = busy(Mode::S3200L4, 1, 2);
    let mut rx: Receiver<1> = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!(h.pages, want[..9]);
    assert_eq!(h.phases.len(), 1);
    let mut rx: Receiver<2> = Receiver::new();
    assert_eq!(hear(&mut rx, &levels).pages, want[..18], "A and B of the four");
    let (levels, want) = busy(Mode::S3200L2, 1, 2);
    let mut rx: Receiver<2> = Receiver::new();
    assert_eq!(hear(&mut rx, &levels).pages, want, "both phases of 3200");
}

/// The speed asked for follows the frame: 1600 on two levels to the end of the frame information word, the
/// frame's own from there to its last block.
#[test]
fn rate_follows_the_frame() {
    for mode in MODES {
        let (levels, _) = busy(mode, 0, 0);
        let mut rx: Receiver = Receiver::new();
        for (i, &l) in levels.iter().enumerate() {
            assert_eq!(rx.rate(), if i < SYNC { (1600, 2) } else { (mode.baud(), mode.levels()) }, "{mode:?} symbol {i}");
            rx.push(l, |_| {});
        }
        assert_eq!(rx.rate(), (1600, 2));
    }
}

/// A hardware modem that syncs on the 32-bit marker hands over what follows it: the rest of sync 1 names the
/// mode. Either polarity, the modem saying which matched.
#[test]
fn after_a_hardware_marker() {
    for mode in MODES {
        let (levels, want) = busy(mode, 9, 99);
        // 32 bits of dotting, the mode pattern, then the marker's 32
        let after = &levels[32 + 16 + 32..];
        let mut rx: Receiver = Receiver::new();
        rx.marker(false);
        let h = hear(&mut rx, after);
        assert_eq!((h.frames[0].mode, h.frames[0].cycle, h.frames[0].frame), (mode, 9, 99));
        assert_eq!(h.pages, want, "{mode:?}");
        let upside_down: Vec<u8> = after.iter().map(|l| 3 - l).collect();
        rx.marker(true);
        assert_eq!(hear(&mut rx, &upside_down).pages, want, "{mode:?} inverted");
    }
    // not a mode pattern after the marker: back to looking
    let mut rx: Receiver = Receiver::new();
    rx.marker(false);
    assert!(hear(&mut rx, &[0; 200]).frames.is_empty());
}

/// The longest message a frame holds, 84 words of text after its header, and one too long for the buffer.
#[test]
fn a_full_frame_and_a_small_buffer() {
    let text: Vec<u8> = (0..251).map(|i| b'A' + (i % 26) as u8).collect();
    let words = encode::phase(&[Msg { address: addr(42), content: Content::alpha(&text) }]).expect("88 words exactly");
    assert!(encode::phase(&[Msg { address: addr(42), content: Content::alpha(&[b'x'; 252]) }]).is_none(), "one more doesn't fit");
    let levels = send(Mode::S1600L2, 0, 0, &[words]);
    let mut rx: Receiver<1> = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!((h.pages[0].text.as_bytes(), h.pages[0].truncated, h.pages[0].checked), (&text[..], false, Some(true)));
    let mut rx: Receiver<1, 100> = Receiver::new();
    let h = hear(&mut rx, &levels);
    assert_eq!((h.pages[0].text.as_bytes(), h.pages[0].truncated), (&text[..100], true));
}

/// A phase with nothing in it, and a frame of them.
#[test]
fn idle_phases() {
    let empty = encode::phase(&[]).unwrap();
    let mut rx: Receiver = Receiver::new();
    let h = hear(&mut rx, &send(Mode::S3200L4, 0, 0, &[empty; 4]));
    assert!(h.pages.is_empty());
    assert_eq!(h.phases.iter().map(|s| (s.state, s.pages, s.bad_words)).collect::<Vec<_>>(), [(PhaseState::Read, 0, 0); 4]);
    // all-zero and all-one words, as a transmitter with nothing to say may send
    for fill in [0, code::INFO] {
        let h = hear(&mut rx, &send(Mode::S1600L2, 0, 0, &[[fill; WORDS]]));
        assert_eq!(h.phases[0].state, PhaseState::Idle);
    }
}

/// Words that pass the code but mean nothing, and noise after a good sync: no page is trusted to make sense, but
/// nothing reads outside the frame.
#[test]
fn nonsense_never_panics() {
    let mut rng = Rng(6);
    let at = At { mode: Mode::S3200L4, cycle: 0, frame: 0, phase: Phase::D };
    let mut pages = 0;
    for round in 0..4000 {
        let mut words = [0u32; WORDS];
        for w in &mut words {
            *w = rng.next() as u32 & code::INFO;
            if rng.next() & 1 == 0 {
                *w = code::with_check(*w);
            }
        }
        // a block information word that passes its check, with a short address field now and then
        words[0] = code::with_check(if round % 3 == 0 { words[0] & !0xF000 } else { words[0] });
        let mut cw = words.map(code::encode);
        if round % 5 == 0 {
            for w in &mut cw {
                *w = rng.next() as u32;
            }
        }
        let mut text = [0u8; 40];
        let sum = decode::phase(&mut cw, at, &mut text, |p| {
            pages += 1;
            assert!(p.text.len() <= 40 && p.vector < 8);
            let _ = (p.address.capcode(), p.address.class());
        });
        assert!(sum.pages as usize + sum.lost as usize <= WORDS);
    }
    assert!(pages > 1000, "the parser was exercised: {pages} pages");

    for mode in MODES {
        let phases: Vec<[u32; WORDS]> = (0..mode.phases().len()).map(|_| core::array::from_fn(|_| rng.next() as u32 & code::INFO)).collect();
        let mut levels = send(mode, 5, 5, &phases);
        levels.extend((0..3000).map(|_| (rng.next() >> 40) as u8 & 3));
        let mut rx: Receiver = Receiver::new();
        let h = hear(&mut rx, &levels);
        assert_eq!(h.frames.len(), 1, "{mode:?}");
        assert_eq!(h.phases.len(), mode.phases().len());
    }
}

/// What a two-level modem hands over after syncing on a frame's sync part, on word "A" or on the marker after
/// its pattern: read whichever way round its bytes come and whichever way up the signal is, for every mode, with
/// bit errors, and not mistaken for FLEX when it isn't.
#[test]
fn modem_capture() {
    let pack = |l: &[u8]| -> Vec<u8> { l.chunks(8).map(|c| c.iter().fold(0, |b, &l| b << 1 | (l >= 2) as u8)).collect() };
    assert_eq!(modem::SYNC_1600, [0x78, 0xF3, 0x59, 0x39]);
    assert_eq!(modem::SYNC_1600_INVERTED, modem::SYNC_1600.map(|b| !b));
    assert_eq!(modem::MARKER, [0x59, 0x39, 0x55, 0x55]);
    for mode in MODES {
        let (levels, _) = busy(mode, 9, 77);
        // 32 bits of dotting, then word "A": the modem's preamble and sync word; the sync part is 144 symbols
        // at 1600 a second whatever the mode
        let pattern = SYNC_CODES.iter().find(|c| c.1 == mode).unwrap().0;
        assert_eq!(pack(&levels[..32]), [0xAA; 4]);
        assert_eq!(pack(&levels[32..64]), modem::sync_word(pattern, false));
        assert_eq!(pack(&levels[48..80]), modem::MARKER);
        let two = mode == Mode::S1600L2;
        // the 32 bytes after word "A": to the end of the frame information word they are the sync part
        let after = if two { pack(&levels[64..64 + 256]) } else { [pack(&levels[64..SYNC]), vec![0x5A; 22]].concat() };
        if two {
            println!("CAPTURE {}", after.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
        }
        let good = modem::Capture {
            after_marker: false,
            swapped: false,
            inverted: false,
            mode,
            tail_errors: 0,
            tail_bits: 48,
            frame: Some((9, 77, 0)),
            sync2_errors: two.then_some(0),
        };
        assert_eq!(modem::capture(&after), Some(good), "{mode:?}");
        assert!(good.is_flex());
        let swapped: Vec<u8> = after.chunks(2).flat_map(|p| [p[1], p[0]]).collect();
        assert_eq!(modem::capture(&swapped), Some(modem::Capture { swapped: true, ..good }), "{mode:?}");
        let inverted: Vec<u8> = after.iter().map(|b| !b).collect();
        assert_eq!(modem::capture(&inverted), Some(modem::Capture { inverted: true, ..good }), "{mode:?}");
        let both: Vec<u8> = swapped.iter().map(|b| !b).collect();
        assert_eq!(modem::capture(&both), Some(modem::Capture { swapped: true, inverted: true, ..good }), "{mode:?}");
        // after the marker: the same bytes without the 16 bits of dotting
        let marker = modem::Capture { after_marker: true, tail_bits: 32, ..good };
        assert_eq!(modem::capture(&after[2..]), Some(marker), "{mode:?}");
        let swapped: Vec<u8> = after[2..].chunks(2).flat_map(|p| [p[1], p[0]]).collect();
        assert_eq!(modem::capture(&swapped), Some(modem::Capture { swapped: true, ..marker }), "{mode:?}");
        // two wrong bits before the frame information word, two in it
        let mut noisy = after.clone();
        for (i, bit) in [(1, 0x10), (4, 0x01), (6, 0x80), (9, 0x02)] {
            noisy[i] ^= bit;
        }
        let read = modem::capture(&noisy).unwrap();
        assert_eq!(read, modem::Capture { tail_errors: 2, frame: Some((9, 77, 2)), ..good }, "{mode:?}");
        assert!(read.is_flex());
        // only as far as the frame information word, and not that far
        assert_eq!(modem::capture(&after[..10]), Some(modem::Capture { sync2_errors: None, ..good }));
        assert_eq!(modem::capture(&after[..7]), None);
    }
    // noise is not FLEX
    let mut rng = Rng(21);
    for _ in 0..20_000 {
        let noise: Vec<u8> = (0..32).map(|_| rng.next() as u8).collect();
        assert!(!modem::capture(&noise).unwrap().is_flex());
    }
}

#[path = "codec/soft_word.rs"]
mod soft_word;
