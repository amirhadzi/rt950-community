#![cfg(feature = "payload")]
mod common;
use common::*;
use uc4fm::{Frame, Header, Receiver};

// Independent test encoder: Boolean shift register and explicit row/column
// traversal, rather than the production decoder's indexing and integer PN.
fn voice_wire(bits: [u8; 49], flips: &[usize]) -> Vec<u8> {
    let mut code = Vec::new();
    for bit in &bits[..27] {
        code.extend([*bit; 3]);
    }
    code.extend(&bits[27..]);
    code.push(0);
    for &at in flips {
        code[at] ^= 1;
    }
    let mut pn = [true, true, true, false, false, true, false, false, true];
    for bit in &mut code {
        *bit ^= u8::from(pn[8]);
        let next = pn[8] ^ pn[4];
        pn.rotate_right(1);
        pn[0] = next;
    }
    let mut wire = Vec::new();
    for col in 0..26 {
        for row in 0..4 {
            wire.push(code[row * 26 + col]);
        }
    }
    wire
}

fn payload(raw: [u8; 4], bits: [[u8; 49]; 5], bad_crc: bool) -> Vec<u8> {
    let mut symbols = frame(raw, bad_crc);
    let mut wire = Vec::new();
    for (unit, voice) in bits.into_iter().enumerate() {
        // Distinct DCH contents must never leak into the voice units.
        wire.extend((0..40).map(|i| ((i + unit) % 3 == 0) as u8));
        wire.extend(voice_wire(voice, &[]));
    }
    for (i, pair) in wire.chunks_exact(2).enumerate() {
        symbols[120 + i] = pair[0] * 2 + pair[1];
    }
    symbols
}

fn voices() -> [[u8; 49]; 5] {
    core::array::from_fn(|unit| core::array::from_fn(|i| ((i * 7 + unit * 11) % 13 < 6) as u8))
}

fn header() -> Header {
    let mut rx = Receiver::new();
    let mut out = None;
    rx.push(
        &rectangular(&frame([0x60, 5, 2, 0], false), 2400, 0, false),
        |h| out = Some(h),
    );
    out.unwrap()
}

fn with_wire(wire: &[u8]) -> Frame {
    let mut out = Frame {
        header: header(),
        raw: [0; 120],
    };
    for (i, &bit) in wire.iter().enumerate() {
        let at = 280 + i;
        out.raw[at / 8] |= bit << (7 - at % 8);
    }
    out
}

#[test]
fn vd2_bit_order_and_single_triplet_errors() {
    for i in 0..49 {
        let mut bits = [0; 49];
        bits[i] = 1;
        let unit = with_wire(&voice_wire(bits, &[])).vd2_voice(0).unwrap();
        assert_eq!(unit.bits, bits, "vocoder bit {i}");
        assert_eq!(unit.corrected, 0);
        assert!(unit.pad_ok);
    }
    let bits = voices()[3];
    for position in 0..81 {
        let unit = with_wire(&voice_wire(bits, &[position]))
            .vd2_voice(0)
            .unwrap();
        assert_eq!(unit.bits, bits);
        assert_eq!(unit.corrected, 1);
        assert!(unit.pad_ok);
    }
    // Majority code cannot identify two errors. The tail has no protection.
    let unit = with_wire(&voice_wire(bits, &[0, 1, 81, 103]))
        .vd2_voice(0)
        .unwrap();
    assert_eq!(unit.bits[0], bits[0] ^ 1);
    assert_eq!(unit.bits[27], bits[27] ^ 1);
    assert_eq!(unit.corrected, 1);
    assert!(!unit.pad_ok);
}

#[test]
fn only_communication_vd2_units_are_exposed() {
    let mut packet = with_wire(&voice_wire([0; 49], &[]));
    assert!(packet.vd2_voice(5).is_none());
    assert!(packet.vd2_voice(usize::MAX).is_none());
    for fi in [0, 2, 3] {
        packet.header.frame_type = fi;
        assert!(packet.vd2_voice(0).is_none());
    }
    packet.header.frame_type = 1;
    for dt in [0, 1, 3] {
        packet.header.data_type = dt;
        assert!(packet.vd2_voice(0).is_none());
    }
}

#[test]
fn complete_frame_bits_and_five_ordered_units() {
    let expected = voices();
    let symbols = payload([0x60, 5, 2, 0], expected, false);
    for inverted in [false, true] {
        for chunk in [1, 17, 192, 2400] {
            let pcm = shaped(&symbols, 2300., 3000., inverted, 0.4, 250., 100.);
            let mut receiver = Receiver::new();
            let mut frames = Vec::new();
            for part in pcm.chunks(chunk) {
                receiver.push_frames(part, |f| frames.push(f));
            }
            assert_eq!(frames.len(), 1, "polarity {inverted}, chunk {chunk}");
            // Sync allows two errors and FICH is corrected independently.
            // The exported wire bits are not rewritten with corrected data.
            assert_eq!(&frames[0].raw[30..], &packed(&symbols)[30..]);
            assert_eq!(frames[0].header.raw, [0x60, 5, 2, 0]);
            assert_eq!(frames[0].header.inverted, inverted);
            for (i, bits) in expected.iter().enumerate() {
                let voice = frames[0].vd2_voice(i).unwrap();
                assert_eq!(&voice.bits, bits);
                assert!(voice.pad_ok);
                assert_eq!(voice.corrected, 0);
            }
        }
    }
}

#[test]
fn voice_phase_selection_across_fractional_timing_and_clock_drift() {
    let expected = voices();
    let symbols = payload([0x60, 5, 2, 0], expected, false);
    for inverted in [false, true] {
        for offset in [0., 1.1, 2.3, 3.6, 4.8] {
            for ppm in [-100., 0., 100.] {
                let pcm = shaped(&symbols, 2400., -1500., inverted, offset, ppm, 80.);
                let mut receiver = Receiver::new();
                let mut frames = Vec::new();
                for chunk in pcm.chunks(192) {
                    receiver.push_frames(chunk, |f| frames.push(f));
                }
                assert_eq!(frames.len(), 1, "offset {offset}, ppm {ppm}");
                for (i, bits) in expected.iter().enumerate() {
                    assert_eq!(
                        &frames[0].vd2_voice(i).unwrap().bits,
                        bits,
                        "polarity {inverted}, offset {offset}, ppm {ppm}, unit {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn truncation_and_retune_never_reuse_payload() {
    let symbols = payload([0x60, 5, 2, 0], voices(), false);
    let pcm = shaped(&symbols, 2400., 0., false, 0., 0., 0.);
    for end in [100, 650, 900, 1500, 2300, 2400] {
        let mut receiver = Receiver::new();
        receiver.push_frames(&pcm[..end], |_| panic!("truncated at {end}"));
        receiver.reset();
        receiver.push_frames(&pcm[end..], |_| panic!("payload survived retune at {end}"));
        receiver.reset();
        let mut complete = 0;
        receiver.push_frames(&pcm, |_| complete += 1);
        assert_eq!(complete, 1);
    }
}

#[test]
fn consecutive_frames_and_crc_rejection() {
    let mut symbols = payload([0x20, 5, 2, 0], voices(), false); // Header, not speech.
    symbols.extend(payload([0x60, 5, 2, 0], voices(), true));
    symbols.extend(payload([0x60, 5, 2, 0], voices(), false));
    symbols.extend(payload([0xa0, 5, 2, 0], voices(), false));
    let pcm = shaped(&symbols, 2400., 0., false, 0., 0., 0.);
    let mut receiver = Receiver::new();
    let mut frames = Vec::new();
    for chunk in pcm.chunks(1) {
        receiver.push_frames(chunk, |f| frames.push(f));
    }
    assert_eq!(
        frames
            .iter()
            .map(|f| f.header.frame_type)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(frames[0].vd2_voice(0).is_none());
    assert_eq!(frames[1].vd2_voice(4).unwrap().bits, voices()[4]);
    assert!(frames[2].vd2_voice(0).is_none());
    assert!(receiver.stats().crc_failures > 0);
}

#[test]
fn shortened_predecessor_does_not_hide_the_next_sync() {
    for fi in [0x20, 0x60] {
        let first = payload([fi, 5, 2, 0], voices(), false);
        // A broken stream contains a new frame before the old payload ends.
        // Exercise several boundaries without relying on captured data.
        for symbols_before_restart in [240, 320, 399, 440] {
            let mut symbols = first[..symbols_before_restart].to_vec();
            symbols.extend(payload([0x60, 5, 2, 0], voices(), false));
            symbols.extend(payload([0x60, 0x0d, 2, 0], voices(), false));
            let pcm = shaped(&symbols, 2400., 0., false, 0.4, 0., 0.);
            let mut receiver = Receiver::new();
            let mut frames = Vec::new();
            for chunk in pcm.chunks(17) {
                receiver.push_frames(chunk, |f| frames.push(f));
            }
            assert_eq!(receiver.stats().fich_valid, 3);
            assert_eq!(
                frames.len(),
                2,
                "FI {fi}, boundary {symbols_before_restart}"
            );
            assert_eq!(frames[0].header.raw, [0x60, 5, 2, 0]);
            assert_eq!(frames[1].header.raw, [0x60, 0x0d, 2, 0]);
            for frame in frames {
                for i in 0..5 {
                    assert_eq!(frame.vd2_voice(i).unwrap().bits, voices()[i]);
                }
            }
        }
    }
}
