#![cfg(feature = "codec")]
use std::{boxed::Box, mem::size_of};
use umvoice::{DecodeStatus, State, FRAME_SAMPLES};

#[test]
fn staged_preparation_matches_synchronous_history_and_call_bound() {
    let mut a = Box::<State>::new_uninit();
    let mut b = Box::<State>::new_uninit();
    let old = State::init_in_place(&mut a, 71);
    let staged = State::init_in_place(&mut b, 71);
    let mut maximum = 0;
    for pitch in (0..128).chain((0..128).rev()) {
        let input = bits(pitch);
        let mut expected = [0; FRAME_SAMPLES];
        let status = old.decode_pcm(&input, &mut expected);
        let start = staged.begin_staged(&input);
        let mut result = start.err();
        let mut calls = 0;
        while result.is_none() {
            assert!(calls < umvoice::MAX_STAGED_ADVANCES);
            result = staged.advance();
            calls += 1;
        }
        maximum = maximum.max(calls);
        assert_eq!(result, Some(status));
        let mut actual = [123; FRAME_SAMPLES];
        assert_eq!(staged.publish_pcm(&mut actual), status);
        assert_eq!(actual, expected);
        assert_eq!(state_bytes(staged), state_bytes(old));
    }
    assert_eq!(maximum, umvoice::MAX_STAGED_ADVANCES);
}

#[test]
fn every_preparation_and_harmonic_boundary_preserves_backpressure_and_reset() {
    let mut a = Box::<State>::new_uninit();
    let mut b = Box::<State>::new_uninit();
    let staged = State::init_in_place(&mut a, 17);
    let fresh = State::init_in_place(&mut b, 17);
    let mut expected = [0; FRAME_SAMPLES];
    fresh.decode_pcm(&bits(64), &mut expected);
    for boundary in 0..=umvoice::MAX_STAGED_ADVANCES {
        staged.reset(17);
        staged.begin_staged(&bits(119)).unwrap();
        for _ in 0..boundary { staged.advance(); }
        let snapshot = state_bytes(staged).to_vec();
        assert_eq!(staged.begin_staged(&bits(0)), Err(DecodeStatus::NumericalFault));
        assert_eq!(staged.begin(&bits(0)), Err(DecodeStatus::NumericalFault));
        assert_eq!(state_bytes(staged), snapshot);
        if boundary < umvoice::MAX_STAGED_ADVANCES {
            let mut premature = [123; FRAME_SAMPLES];
            assert_eq!(staged.publish_pcm(&mut premature), DecodeStatus::NumericalFault);
            assert_eq!(premature, [0; FRAME_SAMPLES]);
            assert_eq!(state_bytes(staged), snapshot);
        }
        staged.reset(17);
        staged.begin_staged(&bits(64)).unwrap();
        let mut result = None;
        for _ in 0..umvoice::MAX_STAGED_ADVANCES {
            result = staged.advance();
            if result.is_some() { break; }
        }
        assert_eq!(result, Some(DecodeStatus::Decoded));
        let mut actual = [0; FRAME_SAMPLES];
        staged.publish_pcm(&mut actual);
        assert_eq!(actual, expected);
        assert_eq!(state_bytes(staged), state_bytes(fresh));
    }
}

fn bits(pitch: u8) -> [u8; 49] {
    let mut out = [0; 49];
    out[4] = 1; // V/UV index 16: exercise the per-instance unvoiced RNG.
    for (shift, index) in [39, 38, 37, 3, 2, 1, 0].into_iter().enumerate() {
        out[index] = (pitch >> shift) & 1;
    }
    out
}

fn sequence(seed: u32) -> Vec<f32> {
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, seed);
    let mut pcm = [0.0; FRAME_SAMPLES];
    let mut result = Vec::new();
    for pitch in [64, 119, 32, 0, 48, 64, 119, 64] {
        assert_eq!(state.decode(&bits(pitch), &mut pcm), DecodeStatus::Decoded);
        assert!(pcm.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        result.extend_from_slice(&pcm);
    }
    result
}

#[test]
fn fixed_size_and_in_place_initialization() {
    assert_eq!(size_of::<State>(), 4140);
    let mut storage = Box::<State>::new_uninit();
    let address = storage.as_mut_ptr();
    let state = State::init_in_place(&mut storage, 1);
    assert_eq!(state as *mut State, address);
    let mut pcm = [f32::NAN; FRAME_SAMPLES];
    assert_eq!(state.decode(&bits(64), &mut pcm), DecodeStatus::Decoded);
    assert!(pcm.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    assert!(pcm.iter().any(|&x| x != 0.0));
}

#[test]
fn instances_have_independent_deterministic_randomness() {
    let expected = sequence(123);
    assert_eq!(expected, sequence(123));
    assert!(
        expected != sequence(456),
        "different seeds must affect unvoiced synthesis"
    );
    let jobs: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| sequence(123)))
        .collect();
    for job in jobs {
        assert_eq!(expected, job.join().unwrap());
    }
}

#[test]
fn reset_repeats_the_initial_output() {
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, 9);
    let mut first = [0.0; FRAME_SAMPLES];
    let mut later = [0.0; FRAME_SAMPLES];
    state.decode(&bits(64), &mut first);
    for _ in 0..10 {
        state.decode(&bits(119), &mut later);
    }
    state.reset(9);
    state.decode(&bits(64), &mut later);
    assert_eq!(first, later);
}

#[test]
fn invalid_bits_erasures_and_tones_silence_all_output() {
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, 1);
    for (input, expected) in [
        ([255; 49], DecodeStatus::InvalidBits),
        (bits(120), DecodeStatus::Erasure),
        (bits(123), DecodeStatus::Erasure),
        (bits(126), DecodeStatus::UnsupportedTone),
        (bits(127), DecodeStatus::UnsupportedTone),
    ] {
        let mut output = [f32::NAN; FRAME_SAMPLES];
        assert_eq!(state.decode(&input, &mut output), expected);
        assert_eq!(output, [0.0; FRAME_SAMPLES]);
    }
    let mut output = [0.0; FRAME_SAMPLES];
    assert_eq!(state.decode(&bits(64), &mut output), DecodeStatus::Decoded);
}

#[test]
fn pcm_matches_documented_float_scale_without_temporary_state() {
    let mut a = Box::<State>::new_uninit();
    let mut b = Box::<State>::new_uninit();
    let floats = State::init_in_place(&mut a, 17);
    let integers = State::init_in_place(&mut b, 17);
    let mut x = [0.0; FRAME_SAMPLES];
    let mut y = [0; FRAME_SAMPLES];
    for pitch in [119, 0, 64, 48, 80, 64] {
        assert_eq!(
            floats.decode(&bits(pitch), &mut x),
            integers.decode_pcm(&bits(pitch), &mut y)
        );
        for (a, b) in x.iter().zip(y) {
            assert_eq!((a * 32768.0) as i16, b);
        }
    }
}

#[test]
fn every_pitch_and_deterministic_corruption_stays_bounded() {
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, 1);
    let mut output = [0.0; FRAME_SAMPLES];
    for pitch in 0..128 {
        state.decode(&bits(pitch), &mut output);
    }
    let mut random = 0x1234_5678u32;
    for _ in 0..512 {
        let mut input = [0; 49];
        for bit in &mut input {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            *bit = (random & 1) as u8;
        }
        state.decode(&input, &mut output);
        assert!(output.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
}

#[test]
fn staged_output_is_atomic_and_matches_whole_units() {
    let mut a = Box::<State>::new_uninit();
    let mut b = Box::<State>::new_uninit();
    let whole = State::init_in_place(&mut a, 17);
    let staged = State::init_in_place(&mut b, 17);
    let mut random = 0x950u32;
    for n in 0..640 {
        let input = if n < 128 {
            bits(n as u8)
        } else {
            let mut input = [0; 49];
            for bit in &mut input {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                *bit = (random & 1) as u8;
            }
            input
        };
        let mut expected = [0; FRAME_SAMPLES];
        let expected_status = whole.decode_pcm(&input, &mut expected);
        let mut output = [1234; FRAME_SAMPLES];
        match staged.begin(&input) {
            Err(status) => {
                assert_eq!(status, expected_status);
                assert_eq!(expected, [0; FRAME_SAMPLES]);
                assert_eq!(staged.publish_pcm(&mut output), expected_status);
                assert_eq!(output, expected);
            }
            Ok(()) => {
                let mut completed = false;
                for _ in 0..14 {
                    match staged.step_pcm(&mut output) {
                        None => assert_eq!(output, [1234; FRAME_SAMPLES]),
                        Some(status) => {
                            assert_eq!(status, expected_status);
                            assert_eq!(output, expected);
                            completed = true;
                            break;
                        }
                    }
                }
                assert!(completed, "at most fourteen four-harmonic steps");
            }
        }
    }
}

#[test]
fn reset_cancels_every_partial_stage_and_idle_steps_mute() {
    for stop_after in 0..=14 {
        let mut a = Box::<State>::new_uninit();
        let mut b = Box::<State>::new_uninit();
        let state = State::init_in_place(&mut a, 9);
        let fresh = State::init_in_place(&mut b, 9);
        let mut output = [1234; FRAME_SAMPLES];
        assert_eq!(state.begin(&bits(119)), Ok(()));
        for step in 0..stop_after {
            assert_eq!(
                state.step_pcm(&mut output),
                (step == 13).then_some(DecodeStatus::Decoded)
            );
        }
        state.reset(9);
        assert_eq!(
            state.step_pcm(&mut output),
            Some(DecodeStatus::NumericalFault)
        );
        assert_eq!(output, [0; FRAME_SAMPLES]);
        let mut expected = [0; FRAME_SAMPLES];
        assert_eq!(
            state.decode_pcm(&bits(64), &mut output),
            DecodeStatus::Decoded
        );
        assert_eq!(
            fresh.decode_pcm(&bits(64), &mut expected),
            DecodeStatus::Decoded
        );
        assert_eq!(output, expected);
    }
}

#[test]
fn pending_replacement_preserves_work_and_invalid_starts_publish_silence() {
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, 1);
    let mut fresh_storage = Box::<State>::new_uninit();
    let fresh = State::init_in_place(&mut fresh_storage, 1);
    let mut expected_pcm = [0; FRAME_SAMPLES];
    assert_eq!(fresh.decode_pcm(&bits(119), &mut expected_pcm), DecodeStatus::Decoded);
    for stop_after in 0..=14 {
        state.reset(1);
        assert_eq!(state.begin(&bits(119)), Ok(()));
        let mut output = [1234; FRAME_SAMPLES];
        for step in 0..stop_after {
            assert_eq!(state.advance(), (step == 13).then_some(DecodeStatus::Decoded));
        }
        let retained = state_bytes(state);
        assert_eq!(state.begin(&bits(64)), Err(DecodeStatus::NumericalFault));
        assert_eq!(state_bytes(state), retained);
        for _ in stop_after..14 { state.advance(); }
        assert_eq!(state.publish_pcm(&mut output), DecodeStatus::Decoded);
        assert_eq!(output, expected_pcm);
    }
    for (input, expected) in [
        ([255; 49], DecodeStatus::InvalidBits),
        (bits(120), DecodeStatus::Erasure),
        (bits(126), DecodeStatus::UnsupportedTone),
    ] {
        assert_eq!(state.begin(&input), Err(expected));
        let mut output = [1234; FRAME_SAMPLES];
        assert_eq!(
            state.step_pcm(&mut output),
            Some(expected)
        );
        assert_eq!(output, [0; FRAME_SAMPLES]);
    }
    let mut output = [1234; FRAME_SAMPLES];
    assert_eq!(state.begin(&bits(119)), Ok(()));
    for _ in 0..14 {
        state.step_pcm(&mut output);
    }
    assert!(output.iter().any(|&x| x != 0));
    assert_eq!(
        state.step_pcm(&mut output),
        Some(DecodeStatus::NumericalFault)
    );
    assert_eq!(output, [0; FRAME_SAMPLES]);
}

fn state_bytes(state: &State) -> Vec<u8> {
    // SAFETY: init_in_place initializes every byte, including progress/padding.
    unsafe { std::slice::from_raw_parts((state as *const State).cast(), size_of::<State>()) }.to_vec()
}

#[test]
fn lookahead_retains_ready_output_and_status_without_mutating_playback_slots() {
    let mut a = Box::<State>::new_uninit();
    let mut b = Box::<State>::new_uninit();
    let whole = State::init_in_place(&mut a, 17);
    let ahead = State::init_in_place(&mut b, 17);
    for input in [bits(119), bits(64), [255; 49], bits(120), bits(126), bits(0)] {
        let mut expected = [0; FRAME_SAMPLES];
        let expected_status = whole.decode_pcm(&input, &mut expected);
        let begun = ahead.begin(&input);
        if begun.is_ok() {
            let retained = state_bytes(ahead);
            let mut premature = [1234; FRAME_SAMPLES];
            assert_eq!(ahead.publish_pcm(&mut premature), DecodeStatus::NumericalFault);
            assert_eq!(premature, [0; FRAME_SAMPLES]);
            assert_eq!(state_bytes(ahead), retained, "premature publication preserves work");
            let mut ready = false;
            for _ in 0..14 {
                if let Some(status) = ahead.advance() {
                    assert_eq!(status, expected_status);
                    ready = true;
                    break;
                }
            }
            assert!(ready);
        } else {
            assert_eq!(begun, Err(expected_status));
        }
        let retained = state_bytes(ahead);
        for _ in 0..20 {
            assert_eq!(ahead.advance(), Some(expected_status));
            assert_eq!(ahead.begin(&bits(64)), Err(DecodeStatus::NumericalFault));
            assert_eq!(state_bytes(ahead), retained, "backpressure changes no samples, history or RNG");
        }
        let mut output = [1234; FRAME_SAMPLES];
        assert_eq!(ahead.publish_pcm(&mut output), expected_status);
        assert_eq!(output, expected);
        assert_eq!(state_bytes(ahead), state_bytes(whole), "publication restores wrapper-equivalent state");
        let idle = state_bytes(ahead);
        assert_eq!(ahead.publish_pcm(&mut output), DecodeStatus::NumericalFault);
        assert_eq!(output, [0; FRAME_SAMPLES]);
        assert_eq!(state_bytes(ahead), idle, "duplicate publication does not erase history");
    }
}

#[test]
fn reset_cancels_work_ready_speech_and_ready_silence() {
    for stop_after in 0..=14 {
        let mut storage = Box::<State>::new_uninit();
        let state = State::init_in_place(&mut storage, 1);
        state.begin(&bits(119)).unwrap();
        for _ in 0..stop_after { state.advance(); }
        state.reset(1);
        let mut output = [1234; FRAME_SAMPLES];
        assert_eq!(state.publish_pcm(&mut output), DecodeStatus::NumericalFault);
        assert_eq!(output, [0; FRAME_SAMPLES]);
    }
    let mut storage = Box::<State>::new_uninit();
    let state = State::init_in_place(&mut storage, 1);
    assert_eq!(state.begin(&[255; 49]), Err(DecodeStatus::InvalidBits));
    state.reset(1);
    assert_eq!(state.advance(), Some(DecodeStatus::NumericalFault));
    let mut output = [1234; FRAME_SAMPLES];
    assert_eq!(state.publish_pcm(&mut output), DecodeStatus::NumericalFault);
    assert_eq!(output, [0; FRAME_SAMPLES]);
}
