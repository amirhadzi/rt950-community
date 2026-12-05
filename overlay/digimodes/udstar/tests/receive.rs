mod support;

use support::{audio, frame, header};
use udstar::{BitReceiver, Header, Receiver};

fn decode_bits(bits: &[u8], inverted: bool) -> (Vec<Header>, udstar::Stats) {
    let mut receiver = BitReceiver::new();
    let decoded = bits
        .iter()
        .filter_map(|&b| receiver.push_soft(if (b != 0) ^ inverted { 100 } else { -100 }))
        .collect();
    (decoded, receiver.stats())
}

fn assert_fields(received: &Header) {
    assert_eq!(received.flags, [0, 0, 0]);
    assert_eq!(&received.rpt1, b"DIRECT  ");
    assert_eq!(&received.rpt2, b"DIRECT  ");
    assert_eq!(&received.destination, b"CQCQCQ  ");
    assert_eq!(&received.source, b"TEST    ");
    assert_eq!(&received.suffix, b"DEMO");
}

#[test]
fn diagram_checks_are_independent_of_receiver() {
    assert_eq!(support::reference_crc(b"123456789"), 0x906e);
    // Manually stepping AP2 for 1,0,1,1 plus its two zero tail bits.
    assert_eq!(
        support::convolution(&[1, 0, 1, 1, 0, 0]),
        [1, 1, 1, 0, 0, 0, 0, 1, 0, 1, 1, 1]
    );
    // AP1's all-ones initialization: first four feedback values are zero; subsequent
    // feedback values give these first three bytes (packed least significant bit first).
    let mut pn = [0u8; 24];
    support::scramble(&mut pn);
    let packed: Vec<u8> = pn
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| b.iter().enumerate().fold(0, |a, (i, x)| a | x << i))
        .collect();
    assert_eq!(packed, [0x70, 0x4f, 0x93]);
}

#[test]
fn header_fields_and_both_polarities() {
    for inverted in [false, true] {
        let (found, stats) = decode_bits(&frame(&header()), inverted);
        assert_eq!(found.len(), 1);
        assert_fields(&found[0]);
        assert_eq!(found[0].inverted, inverted);
        assert_eq!(found[0].corrected_bits, 0);
        assert_eq!((stats.syncs, stats.headers, stats.crc_fail), (1, 1, 0));
    }
}

#[test]
fn every_single_coded_bit_error_is_corrected() {
    let clean = frame(&header());
    for at in 79..clean.len() {
        let mut damaged = clean.clone();
        damaged[at] ^= 1;
        let (found, _) = decode_bits(&damaged, false);
        assert_eq!(found.len(), 1, "wire bit {at}");
        assert_fields(&found[0]);
        assert_eq!(found[0].corrected_bits, 1);
    }
}

#[test]
fn one_sync_error_and_noisy_preamble_are_tolerated() {
    let mut bits = frame(&header());
    for at in [33, 38, 43, 48, 53, 58, 68] {
        bits[at] ^= 1;
    }
    assert_eq!(decode_bits(&bits, false).0.len(), 1);
}

#[test]
fn crc_invalid_and_truncated_frames_never_report_a_station() {
    let valid = frame(&header());
    for length in [0, 32, 64, 78, 79, 200, 738] {
        assert!(decode_bits(&valid[..length], false).0.is_empty());
    }
    let mut invalid = header();
    invalid[29] ^= 1; // encode a perfectly protected header whose CRC is deliberately wrong
    let (found, stats) = decode_bits(&frame(&invalid), false);
    assert!(found.is_empty());
    assert_eq!((stats.syncs, stats.crc_fail), (1, 1));
}

#[test]
fn soft_erasures_and_full_scale_inputs_are_bounded() {
    let bits = frame(&header());
    let mut receiver = BitReceiver::new();
    let mut found = Vec::new();
    for (i, &bit) in bits.iter().enumerate() {
        let sample = if i >= 79 && i % 41 == 0 {
            0
        } else if bit != 0 {
            i16::MAX
        } else {
            i16::MIN
        };
        found.extend(receiver.push_soft(sample));
    }
    assert_eq!(found.len(), 1);
    assert_fields(&found[0]);
}

#[test]
fn reset_discards_an_incomplete_header_and_allows_reacquisition() {
    let bits = frame(&header());
    let mut receiver = BitReceiver::new();
    for &bit in &bits[..300] {
        assert!(receiver
            .push_soft(if bit != 0 { 10 } else { -10 })
            .is_none());
    }
    receiver.reset();
    let found: Vec<_> = bits
        .iter()
        .filter_map(|&bit| receiver.push_soft(if bit != 0 { 10 } else { -10 }))
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(receiver.stats().syncs, 1);
}

#[test]
fn synthetic_audio_all_phases_polarities_and_block_boundaries() {
    let bits = frame(&header());
    for offset in 0..10 {
        for inverted in [false, true] {
            for chunk in [1, 17, 192, 1024] {
                let pcm = audio(&bits, offset, 4000.0, 0.0, 200.0, 0.0, inverted);
                let mut receiver = Receiver::new();
                let mut found = Vec::new();
                for block in pcm.chunks(chunk) {
                    receiver.push(block, |h| found.push(h));
                }
                assert_eq!(
                    found.len(),
                    1,
                    "offset {offset}, inverted {inverted}, chunk {chunk}"
                );
                assert_fields(&found[0]);
                assert_eq!(found[0].inverted, inverted);
                assert_eq!(receiver.stats().headers, 1);
            }
        }
    }
}

#[test]
fn synthetic_audio_gain_dc_noise_and_sample_clock_cases() {
    let bits = frame(&header());
    for (gain, dc, noise) in [
        (8000.0, 300.0, 3000.0),
        (1000.0, -100.0, 250.0),
        (60.0, 0.0, 8.0),
    ] {
        for ppm in [-200.0, 0.0, 200.0] {
            let pcm = audio(&bits, 3, gain, dc, noise, ppm, false);
            let mut receiver = Receiver::new();
            let mut found = Vec::new();
            receiver.push(&pcm, |h| found.push(h));
            assert_eq!(
                found.len(),
                1,
                "gain={gain} dc={dc} noise={noise} ppm={ppm}"
            );
            assert_fields(&found[0]);
        }
    }
}

#[test]
fn repeated_identical_transmissions_are_separate_events() {
    let pcm = audio(&frame(&header()), 0, 2000.0, 0.0, 0.0, 0.0, false);
    let mut receiver = Receiver::new();
    let mut found = Vec::new();
    receiver.push(&pcm, |h| found.push(h));
    receiver.push(&pcm, |h| found.push(h));
    assert_eq!(found.len(), 2);
    assert_eq!(receiver.stats().headers, 2);
    receiver.reset();
    assert_eq!(receiver.stats(), udstar::Stats::default());
}

#[test]
fn noise_dc_and_wrong_rate_do_not_produce_valid_headers() {
    let mut receiver = Receiver::new();
    let mut seed = 42u32;
    let noise: Vec<i16> = (0..240_000)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as i16
        })
        .collect();
    receiver.push(&noise, |_| panic!("noise was reported as a header"));
    for value in [i16::MIN, -1, 0, 1, i16::MAX] {
        receiver.push(&[value; 2000], |_| panic!("DC was reported as a header"));
    }
    let pcm = audio(&frame(&header()), 0, 1000.0, 0.0, 0.0, 1_000_000.0, false);
    receiver.push(&pcm, |_| {
        panic!("wrong-rate signal was reported as a header")
    });
    assert_eq!(receiver.stats().headers, 0);
}

#[test]
fn fixed_storage_budget() {
    assert!(core::mem::size_of::<Receiver>() <= 8 * 1024);
    assert!(core::mem::size_of::<BitReceiver>() <= 1536);
    eprintln!(
        "Receiver={} BitReceiver={} Header={}",
        core::mem::size_of::<Receiver>(),
        core::mem::size_of::<BitReceiver>(),
        core::mem::size_of::<Header>()
    );
}

#[test]
fn audio_crc_truncation_and_gap_reset_do_not_leak_headers() {
    let mut invalid = header();
    invalid[39] ^= 1;
    let pcm = audio(&frame(&invalid), 0, 2000.0, 0.0, 0.0, 0.0, false);
    let mut receiver = Receiver::new();
    receiver.push(&pcm, |_| panic!("invalid header escaped CRC verification"));
    assert!(receiver.stats().crc_fail > 0);
    let valid = audio(&frame(&header()), 0, 2000.0, 0.0, 0.0, 0.0, false);
    receiver.reset();
    receiver.push(&valid[..valid.len() / 2], |_| panic!("truncated header"));
    receiver.reset(); // the transport reports a gap: samples across it must not be joined
    receiver.push(&valid[valid.len() / 2..], |_| {
        panic!("header joined across gap")
    });
    let mut found = Vec::new();
    receiver.push(&valid, |header| found.push(header));
    assert_eq!(found.len(), 1);
}
