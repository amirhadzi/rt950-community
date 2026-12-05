mod common;

use common::*;
use uc4fm::{Header, Receiver};

fn decode(pcm: &[i16], chunk: usize) -> (Vec<Header>, uc4fm::Stats) {
    let mut receiver = Receiver::new();
    let mut headers = Vec::new();
    for samples in pcm.chunks(chunk) {
        receiver.push(samples, |h| headers.push(h));
    }
    (headers, receiver.stats())
}

#[test]
fn published_sync_and_golay_basis_vectors() {
    // Appendix A gives these systematic generator rows; they independently
    // check the polynomial encoder used to build our synthetic RF fixtures.
    assert_eq!(golay(1), 0x0018eb);
    assert_eq!(golay(2), 0x00293e);
    assert_eq!(golay(0x800), 0x800c75);
    assert_eq!(
        &packed(&frame([0; 4], false))[..5],
        &[0xd4, 0x71, 0xc9, 0x63, 0x4d]
    );
    assert_eq!(crc([0; 4]), 0xffff);
    // Appendix B impulse response, G1 then G2.
    assert_eq!(
        convolution(&[true, false, false, false, false]),
        [3, 1, 1, 2, 3]
    );
}

#[test]
fn fixed_fich_wire_vector() {
    // Independently calculated using the published generator matrix and
    // Python binascii.crc_hqx, then frozen here. This is our synthetic vector,
    // not a claimed Yaesu-published complete frame or a captured transmission.
    const AIR: [u8; 25] = [
        0x18, 0xdf, 0xc2, 0xfc, 0x4c, 0xc5, 0xd7, 0x73, 0x7c, 0x44, 0x97, 0xbd, 0x8a, 0x6f, 0xe4,
        0x21, 0x47, 0xf5, 0x06, 0xe8, 0xf0, 0xd0, 0x79, 0x4f, 0xfc,
    ];
    let raw = [0x62, 0x9d, 0x56, 0xa5];
    assert_eq!(crc(raw), 0x307b);
    assert_eq!(packed(&fich(raw, false)), AIR);
    let mut pairs = frame(raw, false);
    for (i, &byte) in AIR.iter().enumerate() {
        for dibit in 0..4 {
            pairs[20 + i * 4 + dibit] = (byte >> (6 - 2 * dibit)) & 3;
        }
    }
    let (headers, _) = decode(&shaped(&pairs, 2000., -3000., true, 0.5, 0., 300.), 1);
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].raw, raw);
}

#[test]
fn all_modes_and_fields() {
    for mode in 0..4 {
        let raw = [0x62, 0x9d, 0x54 | mode, 0xa5];
        let (headers, _) = decode(&rectangular(&frame(raw, false), 2000, 9000, false), 80);
        assert_eq!(headers.len(), 1, "mode {mode}");
        let h = headers[0];
        assert_eq!(h.raw, raw);
        assert_eq!(
            (h.frame_type, h.data_type, h.frame_number, h.frame_total),
            (1, mode, 3, 5)
        );
        assert_eq!(
            (h.block_number, h.block_total, h.callsign_type, h.call_mode),
            (2, 2, 2, 0)
        );
        assert!(h.narrow && h.internet);
        assert_eq!(h.routing, 2);
        assert!(!h.squelch_enabled);
        assert_eq!(h.squelch_code, 37);
    }
}

#[test]
fn shaped_signal_polarity_dc_gain_timing_and_clock_error() {
    let raw = [0x60, 0x05, 0x02, 0x00];
    for inverted in [false, true] {
        for offset in [0., 0.4, 1.7, 2.5, 3.8, 4.9] {
            for (unit, dc) in [(900., 0.), (1800., 7000.), (5000., -6000.)] {
                let pcm = shaped(
                    &frame(raw, false),
                    unit,
                    dc,
                    inverted,
                    offset,
                    250.,
                    unit * 0.25,
                );
                let (headers, stats) = decode(&pcm, 80);
                assert_eq!(
                    headers.len(),
                    1,
                    "polarity={inverted}, offset={offset}, unit={unit}, {stats:?}"
                );
                assert_eq!(headers[0].raw, raw);
                assert_eq!(headers[0].inverted, inverted);
            }
        }
    }
}

#[test]
fn chunk_boundaries_and_consecutive_frames() {
    let a = [0x20, 0x05, 0x02, 0];
    let b = [0x60, 0x0d, 0x02, 0];
    let c = [0xa0, 0x05, 0x02, 0];
    let pairs = [frame(a, false), frame(b, false), frame(c, false)].concat();
    let pcm = shaped(&pairs, 2400., -1200., true, 1.4, -250., 900.);
    let expected = decode(&pcm, pcm.len());
    assert_eq!(
        expected.0.iter().map(|h| h.raw).collect::<Vec<_>>(),
        [a, b, c]
    );
    for chunk in [1, 2, 3, 5, 7, 79, 80, 81, 127, 2399] {
        assert_eq!(decode(&pcm, chunk), expected, "chunk={chunk}");
    }
}

#[test]
fn rejects_bad_crc_even_when_all_error_correction_is_valid() {
    let raw = [0x60, 0x05, 0x02, 0];
    let (headers, stats) = decode(
        &shaped(&frame(raw, true), 2400., 0., false, 0., 0., 100.),
        80,
    );
    assert!(headers.is_empty());
    assert!(stats.crc_failures > 0, "{stats:?}");
}

#[test]
fn corrects_golay_errors_after_convolutional_decoding() {
    let raw = [0x60, 0x05, 0x02, 0];
    let mut bits = information(raw, false);
    // Three errors per codeword, including data and check bits, followed by
    // clean convolutional coding: exercises Golay separately from Viterbi.
    for word in 0..4 {
        for bit in [1, 10, 19] {
            bits[word * 24 + bit] ^= true;
        }
    }
    let mut pairs = frame(raw, false);
    pairs[20..120].copy_from_slice(&interleave(&bits));
    let (headers, _) = decode(&shaped(&pairs, 2400., 0., false, 0., 0., 0.), 80);
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].raw, raw);
    assert_eq!(headers[0].golay_corrected, 12);
}

#[test]
fn corrects_on_air_symbol_errors() {
    let raw = [0x60, 0x05, 0x02, 0];
    let mut pairs = frame(raw, false);
    for index in [29, 53, 87, 111] {
        pairs[index] ^= 3;
    }
    let (headers, _) = decode(&rectangular(&pairs, 2400, 0, false), 80);
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].raw, raw);
    assert!(headers[0].convolution_cost > 0);
}

#[test]
fn rejects_uncorrectable_golay_and_recovers_on_next_frame() {
    let raw = [0x60, 5, 2, 0];
    let mut bits = information(raw, false);
    for bit in [0, 1, 2, 3] {
        bits[bit] ^= true;
    }
    let mut pairs = frame(raw, false);
    pairs[20..120].copy_from_slice(&interleave(&bits));
    pairs.extend(frame(raw, false));
    let (headers, stats) = decode(&shaped(&pairs, 2400., 0., false, 0., 0., 0.), 80);
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].raw, raw);
    assert!(stats.fec_failures > 0, "{stats:?}");
}

#[test]
fn silence_noise_truncation_and_reset_never_emit_partial_metadata() {
    let mut receiver = Receiver::new();
    receiver.push(&[0; 24000], |_| panic!("silence decoded"));
    let mut state = 0x9812f304u32;
    let noise: Vec<_> = (0..240000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as i16
        })
        .collect();
    receiver.push(&noise, |_| panic!("noise decoded"));
    assert_eq!(receiver.stats().fich_valid, 0);
    let pcm = rectangular(&frame([0x60, 5, 2, 0], false), 2400, 0, false);
    for end in [1, 80, 99, 100, 200, 400, 550] {
        receiver.reset();
        receiver.push(&pcm[..end], |_| panic!("truncation decoded at {end}"));
        receiver.reset();
        receiver.push(&[0; 800], |_| panic!("partial frame survived reset"));
        assert_eq!(receiver.stats().fich_valid, 0);
    }
    // A later complete frame must recover after noise and a reset.
    let mut count = 0;
    receiver.push(&pcm, |_| count += 1);
    assert_eq!(count, 1);
}

#[test]
fn memory_and_candidate_work_are_bounded() {
    assert!(
        std::mem::size_of::<Receiver>()
            <= if cfg!(feature = "payload") {
                2304
            } else {
                2048
            },
        "receiver: {} bytes",
        std::mem::size_of::<Receiver>()
    );
    let mut pairs = Vec::new();
    for _ in 0..50 {
        pairs.extend(frame([0x60, 5, 2, 0], true));
    }
    let (_, stats) = decode(&rectangular(&pairs, 2400, 0, false), 80);
    assert!(stats.fec_attempts > 0);
    // Every attempted candidate requires 100 incoming symbols in one lane;
    // the scheduler also enforces 101+ PCM samples per failed decode.
    assert!(stats.fec_attempts <= stats.samples / 100 + 1, "{stats:?}");
    eprintln!(
        "receiver={} bytes; candidate workload: {stats:?}",
        std::mem::size_of::<Receiver>()
    );
}
