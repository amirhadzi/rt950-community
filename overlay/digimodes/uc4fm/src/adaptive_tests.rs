use super::*;
use std::vec::Vec;
#[path = "../tests/common/mod.rs"]
mod fixtures;

#[test]
fn division_free_scalar_gate_preserves_integer_floor_boundaries() {
    let original =
        |c: i64, v: i64| v >= SCALAR_VARIANCE * 16 * 16 && c * c >= v * SCALAR_VARIANCE * 85 / 100;
    // Full i16 histories imply v <= 400*32768². The covariance bound
    // follows directly from c = sum((20*SYNC[i]-12) * sample[i]).
    // The transformed products remain well below i64::MAX over this domain.
    let vmax = 400i64 * 32768 * 32768;
    assert!(vmax * 9928 < i64::MAX);
    let cmax = SYNC
        .iter()
        .map(|&s| (20 * i64::from(s) - 12).abs())
        .sum::<i64>()
        * 32768;
    assert!(5 * (cmax * cmax + 1) < i64::MAX);
    let mut seed = 0x9500_f123_9876_5432u64;
    for _ in 0..100_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let variance = (seed % (vmax as u64 + 1)) as i64;
        let threshold = variance * SCALAR_VARIANCE * 85 / 100;
        let root = (threshold as f64).sqrt() as i64;
        for c in root.saturating_sub(2)..=root + 2 {
            for sign in [-1, 1] {
                assert_eq!(
                    scalar_candidate(c * sign, variance),
                    original(c * sign, variance)
                );
            }
        }
    }
    for variance in SCALAR_VARIANCE * 16 * 16 - 4..=SCALAR_VARIANCE * 16 * 16 + 4 {
        for c in 34_000..36_000 {
            assert_eq!(scalar_candidate(c, variance), original(c, variance));
        }
    }
}

#[test]
fn paired_fir_is_exact_for_extremes_impulses_and_every_ring_position() {
    assert!(FILTER.iter().eq(FILTER.iter().rev()));
    assert_eq!(
        FILTER.iter().map(|&x| i32::from(x).abs()).sum::<i32>(),
        24980
    );
    assert!(24980i64 * 32768 < i64::from(i32::MAX));
    let mut receiver = AdaptiveReceiver::new();
    let mut history = [0i16; 31];
    let mut at = 0;
    let mut seed = 0x09_50_95_00u32;
    for index in 0..100_000 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let sample = match index / 31 {
            0 => i16::MIN,
            1 => i16::MAX,
            2 => {
                if index % 2 == 0 {
                    i16::MIN
                } else {
                    i16::MAX
                }
            }
            3..=33 => {
                if index % 31 == index / 31 - 3 {
                    i16::MAX
                } else {
                    0
                }
            }
            _ => seed as i16,
        };
        history[at] = sample;
        at = (at + 1) % 31;
        let reference: i64 = FILTER
            .iter()
            .enumerate()
            .map(|(i, &c)| i64::from(history[(at + i) % 31]) * i64::from(c))
            .sum();
        assert_eq!(
            receiver.filter_sample(sample),
            (reference / (16384 * 8)) as i16
        );
        assert_eq!(usize::from(receiver.filter_at), at);
        assert_eq!(receiver.filter, history);
    }
}

#[test]
fn shared_coarse_statistics_match_independent_full_window_sums() {
    let mut search = Search::new();
    let mut seed = 0x9500_1234u32;
    for tick in 0..100_000 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let sample = match tick / 100 {
            0 => i16::MIN,
            1 => i16::MAX,
            2 => {
                if tick % 2 == 0 {
                    i16::MIN
                } else {
                    i16::MAX
                }
            }
            _ => seed as i16,
        };
        let phase = search.push(sample);
        if search.filled[phase] < 20 {
            continue;
        }
        let history = search.history(phase);
        let sum: i64 = history[2..].iter().map(|&x| i64::from(x)).sum();
        let energy: i64 = history[2..].iter().map(|&x| i64::from(x).pow(2)).sum();
        let dot: i64 = SYNC[2..]
            .iter()
            .zip(&history[2..])
            .map(|(&s, &y)| i64::from(s) * i64::from(y))
            .sum();
        let reference = (18 * energy - sum * sum, 18 * dot - 12 * sum);
        let actual =
            search.coarse_statistics(phase, &[history[0], history[1]], Search::dot(&history));
        assert_eq!(actual, reference, "phase={phase}, tick={tick}");
        assert_eq!(
            adaptive_fit::coarse(actual.0, actual.1),
            reference.0 >= 1764 * 16 * 16
                && reference.1 * reference.1 * 10 >= reference.0 * 1764 * 7
        );
    }
}

#[test]
fn shared_history_phase_and_scalar_age_survive_clock_wrap() {
    for initial in [0, u32::MAX - 3, u32::MAX - 100] {
        let mut search = Search::new();
        search.time = initial;
        let mut observed = Vec::new();
        for index in 0..411usize {
            let value = index as i16 - 205;
            observed.push(value);
            assert_eq!(search.push(value), index % 5);
            for phase in 0..5 {
                let values: Vec<_> = observed
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| i % 5 == phase)
                    .map(|(_, v)| *v)
                    .collect();
                assert_eq!(search.filled[phase], values.len().min(20) as u8);
                if values.len() < 20 {
                    assert!(search.scalar(phase, &search.history(phase)).is_none());
                    continue;
                }
                let last = &values[values.len() - 20..];
                assert_eq!(search.history(phase), last);
                assert_eq!(search.sums[phase], last.iter().map(|&x| i32::from(x)).sum());
                assert_eq!(
                    search.energies[phase],
                    last.iter().map(|&x| i64::from(x).pow(2)).sum()
                );
                let distance = (index % 5 + 5 - phase) % 5;
                assert_eq!(
                    search.end_time(phase),
                    initial.wrapping_add((index + 1 - distance) as u32)
                );
            }
        }
        search.reset();
        assert_eq!(search.time, 0);
        assert_eq!(search.next, 0);
        assert_eq!(search.filled, [0; 5]);
    }
    let mut cohort = Cohort::new();
    cohort.scalar(u32::MAX - 2);
    for age in 0..5 {
        cohort.expire_scalar((u32::MAX - 2).wrapping_add(age));
        assert!(cohort.scalar_valid);
    }
    cohort.expire_scalar(2);
    assert!(!cohort.scalar_valid);
    // A full later timestamp cycle cannot resurrect the expired qualifier.
    cohort.seed(u32::MAX - 2);
    assert!(!cohort.legacy);
}

fn held(start: u32, adaptive: bool) -> AdaptiveReceiver {
    let mut receiver = AdaptiveReceiver::new();
    let header = Header::new([0x60, 3, 2, 0], false, 0, 0, 0);
    if adaptive {
        let mut frame = Mlse::new();
        frame.start = start;
        frame.complete = true;
        frame.header_valid = true;
        frame.header = header;
        frame.raw.fill(0xa5);
        receiver.capture = Capture::Mlse(frame);
    } else {
        let Capture::Legacy(legacy) = &mut receiver.capture else {
            unreachable!()
        };
        legacy.header = header;
        legacy.header_valid = true;
        legacy.payload_mask = 1;
        legacy.lanes[0].wire.symbols = 480;
        legacy.lanes[0].wire.bytes.fill(0xa5);
        legacy.lanes[0].finished_at = start.wrapping_add(2395) as u8;
    }
    receiver.search.time = start.wrapping_add(2395);
    receiver
}

#[test]
fn both_paths_commit_only_after_99_observed_samples_and_reset_discards_hold() {
    for adaptive in [false, true] {
        for start in [1, u32::MAX - 2200] {
            let mut receiver = held(start, adaptive);
            let mut frames = Vec::new();
            receiver.push_timed_frames(&[], |f| frames.push(f));
            assert!(frames.is_empty());
            receiver.push_timed_frames(&[0; 98], |f| frames.push(f));
            assert!(frames.is_empty());
            receiver.push_timed_frames(&[0], |f| frames.push(f));
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].sync_sample, start);
            assert_eq!(frames[0].adaptive, adaptive);
            receiver.push_timed_frames(&[0; 300], |f| frames.push(f));
            assert_eq!(frames.len(), 1);

            let mut receiver = held(start, adaptive);
            receiver.cohort.seed(receiver.search.time);
            receiver.reset();
            receiver.push_timed_frames(&[0; 3000], |_| panic!("reset released a held frame"));
            assert_eq!(receiver.stats().fich_valid, 0);
            assert!(!receiver.cohort.active);
            assert!(receiver.fec.idle());
        }
    }
}

#[test]
fn successor_boundary_uses_selected_payload_last_sample() {
    for adaptive in [false, true] {
        for start in [1, u32::MAX - 2200] {
            for delta in [-1i32, 0, 1] {
                let mut receiver = held(start, adaptive);
                let mut frames = Vec::new();
                receiver.search.time = start.wrapping_add(2494);
                receiver.release_for_sync(
                    start.wrapping_add(2395).wrapping_add_signed(delta),
                    &mut |f| frames.push(f),
                );
                // These are the same replacement and ordering used by both
                // real admission paths before the deadline publication call.
                receiver.capture = Capture::Legacy(Legacy::new());
                receiver.publish_complete(&mut |f| frames.push(f));
                assert_eq!(frames.len(), usize::from(delta > 0));
                assert_eq!(
                    receiver.adaptive_stats().overlap_withheld,
                    u16::from(delta <= 0)
                );
            }
        }
    }
}

#[test]
fn admission_on_exact_publication_tick_cancels_before_callback() {
    for adaptive in [false, true] {
        for start in [1, u32::MAX - 2200] {
            let mut receiver = held(start, adaptive);
            // All five phase histories contain an original synthetic sync
            // channel. The next observed sample advances phase0; phase1 then
            // ends at deadline-4, so its sync starts exactly at old payload F.
            for i in 0..20 {
                let value = 200 * i16::from(SYNC[i])
                    - if i > 0 {
                        120 * i16::from(SYNC[i - 1])
                    } else {
                        0
                    }
                    - if i > 1 {
                        80 * i16::from(SYNC[i - 2])
                    } else {
                        0
                    };
                for _ in 0..5 {
                    receiver.search.push(value);
                }
            }
            let deadline = start.wrapping_add(2494);
            receiver.search.time = deadline.wrapping_sub(1);
            receiver.cohort.seed = deadline.wrapping_sub(4);
            receiver.cohort.deadline = deadline;
            receiver.cohort.active = true;
            let mut frames = Vec::new();
            receiver.push_timed_frames(&[0], |f| frames.push(f));
            assert!(
                frames.is_empty(),
                "old frame escaped at the admission boundary"
            );
            assert_eq!(receiver.adaptive_stats().overlap_withheld, 1);
            let Capture::Mlse(next) = &receiver.capture else {
                panic!("sync was not admitted")
            };
            assert_eq!(next.start, start.wrapping_add(2395));
            assert_eq!(next.received, 0);
        }
    }
}

#[test]
fn late_range_error_discards_all_provisional_symbols() {
    let mut receiver = AdaptiveReceiver::new();
    let mut frame = Mlse::new();
    let history = core::array::from_fn(|i| 6000 + 16 * i16::from(SYNC[i]));
    frame.fit = Fit::from_sync(&history).unwrap();
    frame.decoder.begin(&frame.fit.model().unwrap(), 7).unwrap();
    frame.produced = 90;
    frame.received = 153;
    frame.header_valid = true;
    frame.header = Header::new([0x60, 3, 2, 0], false, 0, 0, 0);
    receiver.capture = Capture::Mlse(frame);
    receiver.push_timed_frames(&[0], |_| panic!("invalid frame published"));
    assert_eq!(receiver.adaptive_stats().range_rejected, 1);
    assert!(receiver.fec.idle());
    assert!(matches!(receiver.capture, Capture::Legacy(_)));
    receiver.push_timed_frames(&[0; 3000], |_| panic!("partial frame survived rejection"));
}

#[test]
fn idle_fec_preserves_candidate_delay_and_resumes_after_idle() {
    let mut receiver = AdaptiveReceiver::new();
    for _ in 0..100 {
        receiver.service_fec(&mut |_| panic!("idle FEC emitted a header"));
    }
    assert!(receiver.fec.idle());
    assert_eq!(receiver.stats.fec_attempts, 0);
    let Capture::Legacy(legacy) = &mut receiver.capture else {
        unreachable!()
    };
    legacy.lanes[2].flags = READY;
    for remaining in (1..=4).rev() {
        receiver.service_fec(&mut |_| panic!("FEC started before phase selection"));
        assert!(receiver.fec.idle());
        assert_eq!(receiver.stats.fec_attempts, 0);
        let Capture::Legacy(legacy) = &receiver.capture else {
            unreachable!()
        };
        assert_eq!(legacy.candidate_wait, remaining);
    }
    receiver.service_fec(&mut |_| panic!("incomplete FICH emitted a header"));
    assert!(!receiver.fec.idle());
    assert_eq!(receiver.stats.fec_attempts, 1);
    for _ in 0..110 {
        receiver.service_fec(&mut |_| {});
    }
    assert!(receiver.fec.idle());
    assert_eq!(receiver.stats.fec_attempts, 1);
}

#[test]
fn current_ring_statistics_match_materialized_window() {
    let mut search = Search::new();
    search.time = u32::MAX - 200;
    let mut rng = 0x173a_f592u32;
    for n in 0..100_000 {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        let sample = match n % 19 {
            0 => i16::MIN,
            1 => i16::MAX,
            _ => rng as i16,
        };
        let phase = search.push(sample);
        let history = search.history(phase);
        assert_eq!(search.current_dot(), Search::dot(&history));
        assert_eq!(search.current_pair(), [history[0], history[1]]);
    }
}

#[test]
fn actual_waveforms_are_chunk_and_timestamp_wrap_equivalent() {
    let symbols = [
        fixtures::frame([0x60, 3, 2, 0], false),
        fixtures::frame([0x60, 3, 1, 0], false),
    ]
    .concat();
    for phase in 0..5 {
        for echo in [false, true] {
            let mut pcm = fixtures::shaped(&symbols, 2400., 0., false, phase as f64, 0., 0.);
            if echo {
                pcm = (0..pcm.len())
                    .map(|i| {
                        ([8, -5, -4]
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
                            / 8) as i16
                    })
                    .collect();
            }
            pcm.extend([0; 160]);
            let mut reference = AdaptiveReceiver::new();
            let mut expected = Vec::new();
            reference.push_timed_frames(&pcm, |f| expected.push(f));
            assert_eq!(expected.len(), 2);
            for origin in [u32::MAX - 10, u32::MAX - 2450] {
                let mut receiver = AdaptiveReceiver::new();
                receiver.search.time = origin;
                let mut got = Vec::new();
                for part in pcm.chunks(7) {
                    receiver.push_timed_frames(part, |f| got.push(f));
                }
                assert_eq!(got.len(), expected.len());
                for (got, expected) in got.iter().zip(&expected) {
                    assert_eq!(got.frame, expected.frame);
                    assert_eq!(got.sync_sample, expected.sync_sample.wrapping_add(origin));
                }
                assert_eq!(receiver.stats(), reference.stats());
                assert!(got[1].frame.vd2_voice(0).is_none());
            }
        }
    }
}
