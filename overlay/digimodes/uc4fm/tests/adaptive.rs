#![cfg(feature = "adaptive")]
mod common;

use common::*;
use uc4fm::{AdaptiveReceiver, AdaptiveStats, Frame, Receiver, Stats, TimedFrame};

fn adaptive(pcm: &[i16], chunk: usize) -> (Vec<TimedFrame>, Stats, AdaptiveStats) {
    let mut receiver = AdaptiveReceiver::new();
    let mut frames = Vec::new();
    for samples in pcm.chunks(chunk) {
        receiver.push_timed_frames(samples, |f| frames.push(f));
    }
    (frames, receiver.stats(), receiver.adaptive_stats())
}

fn legacy(pcm: &[i16]) -> (Vec<Frame>, Stats) {
    let mut receiver = Receiver::new();
    let mut frames = Vec::new();
    receiver.push_frames(pcm, |f| frames.push(f));
    (frames, receiver.stats())
}

fn sequence() -> Vec<u8> {
    (0..7)
        .flat_map(|number| frame([0x60, number << 3 | 6, 2, 0], false))
        .collect()
}

#[test]
fn clean_scalar_frames_and_counters_match_original() {
    let pairs = sequence();
    for inverted in [false, true] {
        for phase in 0..5 {
            for ppm in [-250., 0., 250.] {
                let mut pcm = shaped(
                    &pairs,
                    3500.,
                    1200.,
                    inverted,
                    phase as f64 + 0.2,
                    ppm,
                    100.,
                );
                pcm.extend([1200; 160]);
                let expected = legacy(&pcm);
                assert_eq!(expected.0.len(), 7);
                let actual = adaptive(&pcm, 79);
                assert_eq!(
                    actual.0.iter().map(|f| f.frame).collect::<Vec<_>>(),
                    expected.0,
                    "inverted={inverted}, phase={phase}, ppm={ppm}, diagnostics={:?}",
                    actual.2
                );
                assert_eq!(actual.1, expected.1);
                assert!(actual.0.iter().all(|f| !f.adaptive));
            }
        }
    }
}

#[test]
fn interrupted_voice_header_never_labels_successor_data() {
    let first = frame([0x60, 5, 2, 0], false);
    let next = [0x60, 3, 1, 0];
    for cutoff in 20..480 {
        let pairs = [first[..cutoff].to_vec(), frame(next, false)].concat();
        let mut pcm = shaped(&pairs, 2400., 0., false, 0.4, 0., 0.);
        pcm.extend([0; 160]);
        let (frames, _, _) = adaptive(&pcm, 17);
        assert_eq!(frames.len(), 1, "cutoff={cutoff}");
        for received in frames {
            assert_eq!(received.frame.header.raw, next, "cutoff={cutoff}");
            assert!(received.frame.vd2_voice(0).is_none());
        }
    }
}

#[test]
fn chunk_boundaries_preserve_frames_and_counters() {
    let mut pcm = shaped(&sequence(), 2400., -1200., true, 1.4, -250., 300.);
    pcm.extend([-1200; 160]);
    let expected = adaptive(&pcm, pcm.len());
    assert_eq!(expected.0.len(), 7);
    for chunk in [1, 2, 3, 5, 7, 79, 80, 81, 127, 2399] {
        assert_eq!(adaptive(&pcm, chunk), expected, "chunk={chunk}");
    }
}

// Original synthetic symbol-spaced echo channels. These are not measured
// radio coefficients. No clipping or expected payload is used by the receiver.
fn echo(pcm: &[i16], taps: [i32; 3], divisor: i32) -> Vec<i16> {
    (0..pcm.len())
        .map(|i| {
            let value = taps
                .iter()
                .enumerate()
                .map(|(k, &tap)| {
                    if i >= 5 * k {
                        tap * i32::from(pcm[i - 5 * k])
                    } else {
                        0
                    }
                })
                .sum::<i32>()
                / divisor;
            i16::try_from(value).expect("synthetic waveform must not clip")
        })
        .collect()
}

#[test]
fn original_echo_channels_recover_exact_payloads() {
    let pairs = sequence();
    let expected: Vec<_> = pairs.chunks(480).map(packed).collect();
    for (taps, divisor) in [([8, -5, -4], 8), ([5, -3, -2], 5)] {
        for inverted in [false, true] {
            for phase in 0..5 {
                for ppm in [0.] {
                    let mut pcm = echo(
                        &shaped(&pairs, 3000., 0., inverted, phase as f64, ppm, 0.),
                        taps,
                        divisor,
                    );
                    // Real observed silence permits the final delayed commit.
                    pcm.extend([0; 160]);
                    let (frames, stats, diag) = adaptive(&pcm, 31);
                    assert_eq!(frames.len(),7,"taps={taps:?},phase={phase},ppm={ppm}, inverted={inverted}: {stats:?} {diag:?}");
                    for (frame, wire) in frames.iter().zip(&expected) {
                        assert_eq!(
                            frame.frame.raw.as_slice(),
                            wire,
                            "taps={taps:?},phase={phase},ppm={ppm}, inverted={inverted}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn corrupted_crc_cannot_publish_adaptive_payload() {
    let mut pcm = echo(
        &shaped(&frame([0x60, 5, 2, 0], true), 3000., 0., false, 0., 0., 0.),
        [4, -2, -1],
        4,
    );
    pcm.extend([0; 200]);
    let (frames, stats, diag) = adaptive(&pcm, 1);
    assert!(frames.is_empty());
    assert!(diag.admitted > 0, "{diag:?}");
    assert!(stats.crc_failures > 0, "{stats:?}");
}

#[test]
fn scalar_and_adaptive_successors_cancel_partial_predecessors() {
    let first = frame([0x60, 5, 2, 0], false);
    let next = [0x60, 3, 1, 0];
    for (old_echo, new_echo) in [(false, true), (true, false), (true, true)] {
        for cutoff in [18, 19, 20, 40, 100, 119, 120, 150, 300, 460, 479] {
            let pairs = [first[..cutoff].to_vec(), frame(next, false)].concat();
            let plain = shaped(&pairs, 2400., 0., false, 0., 0., 0.);
            let distorted = echo(&plain, [8, -5, -4], 8);
            let boundary = 40 + cutoff * 5;
            let mut pcm: Vec<_> = plain
                .iter()
                .zip(&distorted)
                .enumerate()
                .map(|(i, (&p, &e))| {
                    if if i < boundary { old_echo } else { new_echo } {
                        e
                    } else {
                        p
                    }
                })
                .collect();
            pcm.extend([0; 160]);
            let (frames, stats, diagnostics) = adaptive(&pcm, 7);
            assert_eq!(
                frames.len(),
                1,
                "old={old_echo} new={new_echo} cutoff={cutoff}: {stats:?} {diagnostics:?}"
            );
            assert_eq!(frames[0].frame.header.raw, next);
            assert!(frames[0].frame.vd2_voice(0).is_none());
        }
    }
}

#[test]
fn fixed_phase_drift_retains_headers_but_does_not_claim_error_free_tail() {
    let pairs = sequence();
    let expected: Vec<_> = pairs.chunks(480).map(packed).collect();
    let mut changed = 0;
    for inverted in [false, true] {
        for phase in 0..5 {
            for ppm in [-250., 250.] {
                let mut pcm = echo(
                    &shaped(&pairs, 2400., 0., inverted, phase as f64, ppm, 0.),
                    [8, -5, -4],
                    8,
                );
                pcm.extend([0; 160]);
                let (frames, _, _) = adaptive(&pcm, 83);
                assert_eq!(frames.len(), 7);
                for (received, wire) in frames.iter().zip(&expected) {
                    assert_eq!(&received.frame.raw[..119], &wire[..119]);
                    let changed_bits = (received.frame.raw[119] ^ wire[119]).count_ones();
                    assert!(
                        changed_bits <= 2,
                        "phase={phase},ppm={ppm},inverted={inverted}"
                    );
                    changed += changed_bits;
                }
            }
        }
    }
    // This fixture deliberately retains the observed limitation. A valid
    // FICH does not detect these unprotected payload differences.
    assert!(changed > 0);
}

#[test]
fn earliest_exact_overlapping_sync_remains_detectable() {
    let sync = &frame([0; 4], false)[..20];
    for shift in 1..18 {
        assert_ne!(&sync[shift..], &sync[..20 - shift]);
    }
    assert_eq!(&sync[18..], &sync[..2]);
    let next = [0x60, 3, 1, 0];
    let pairs = [sync[..18].to_vec(), frame(next, false)].concat();
    for phase in 0..5 {
        let mut pcm = shaped(&pairs, 2400., 0., false, phase as f64, 0., 0.);
        pcm.extend([0; 160]);
        let (frames, _, _) = adaptive(&pcm, 1);
        assert_eq!(frames.len(), 1, "phase={phase}");
        assert_eq!(frames[0].frame.header.raw, next);
    }
}
