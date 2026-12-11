//! Slow data through the audio receiver. The transmissions are built here from the standard's
//! text (4.1.2, chapter 6, Ap1) with the fixture generator's own scrambler; nothing of the
//! receiver's is used to make them.
#![cfg(feature = "data")]

mod support;

use support::{audio, frame, header, scramble};
use udstar::{Block, Event, Receiver};

const PATTERN: &str = "101010101011010001101000";

fn bits(text: &str) -> Vec<u8> {
    text.bytes().map(|b| b - b'0').collect()
}

/// 4.1.2 h: 32 bits of bit synchronisation, "000100110101111" and a zero.
fn last() -> Vec<u8> {
    let mut out = bits(&"10".repeat(16));
    out.extend(bits("000100110101111"));
    out.push(0);
    out
}

fn finish(air: &mut Vec<u8>) {
    air.extend([0; 72]);
    air.extend(last());
}

/// `frames` voice and data frames. The blocks go out two data frames each from the frame after
/// the pattern; when they run out the data frames say "no data" (0x66).
fn frames(blocks: &[[u8; 6]], frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut seed = 0x1357_9bdfu32;
    let mut halves = blocks
        .iter()
        .flat_map(|b| [[b[0], b[1], b[2]], [b[3], b[4], b[5]]]);
    for frame in 0..frames {
        for _ in 0..72 {
            // The voice bits mean nothing here; they must only not be the data.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            out.push((seed >> 9) as u8 & 1);
        }
        if frame % 21 == 0 {
            out.extend(bits(PATTERN));
        } else {
            let bytes = halves.next().unwrap_or([0x66; 3]);
            let mut data: Vec<u8> = bytes
                .iter()
                .flat_map(|b| (0..8).map(move |i| (b >> i) & 1))
                .collect();
            scramble(&mut data); // from all ones, afresh for every data frame
            out.extend(data);
        }
    }
    out
}

fn block(mini: u8, text: &[u8; 5]) -> [u8; 6] {
    [mini, text[0], text[1], text[2], text[3], text[4]]
}

/// Ten blocks: a message, D-PRS text, a piece of header, a code squelch, and three kinds a
/// listener has no use for.
fn mixture() -> Vec<[u8; 6]> {
    vec![
        block(0x40, b"HELLO"),
        block(0x41, b" FROM"),
        block(0x42, b" THE "),
        block(0x43, b"BENCH"),
        block(0x35, b"$$CRC"),
        block(0x33, b"1A2ff"),
        block(0x66, b"fffff"),
        block(0x55, b"\0\0\0DI"),
        block(0x81, b"FAST!"),
        block(0xc2, b"\x12\x12fff"),
    ]
}

fn wanted(blocks: &[[u8; 6]]) -> Vec<Event> {
    blocks
        .iter()
        .map(|b| {
            Event::Block(Block {
                mini: b[0],
                bytes: [b[1], b[2], b[3], b[4], b[5]],
            })
        })
        .collect()
}

fn receive(pcm: &[i16]) -> Vec<Event> {
    let mut receiver = Receiver::new();
    let mut events = Vec::new();
    for chunk in pcm.chunks(192) {
        receiver.push_events(chunk, |event| events.push(event));
    }
    events
}

#[test]
fn a_transmission_gives_its_header_its_blocks_and_its_end() {
    let blocks = mixture();
    let mut air = frame(&header());
    air.extend(frames(&blocks, 30));
    finish(&mut air);
    let events = receive(&audio(&air, 2, 9000.0, 0.0, 0.0, 0.0, false));
    let mut expected = wanted(&blocks);
    expected.extend(wanted(&[[0x66; 6]; 4]));
    expected.push(Event::End);
    assert!(matches!(events[0], Event::Header(h) if &h.source == b"TEST    "));
    assert_eq!(&events[1..], expected);
    // The plain header interface is unchanged by the stream that follows.
    let mut receiver = Receiver::new();
    let mut headers = 0;
    receiver.push(&audio(&air, 2, 9000.0, 0.0, 0.0, 0.0, false), |_| {
        headers += 1
    });
    assert_eq!(headers, 1);
}

#[test]
fn the_place_is_kept_through_clock_error_offset_polarity_and_noise() {
    // Five cycles of the pattern, 2.1 seconds: 200 parts per million is two samples of drift
    // between one pattern and the next, so the place must also be kept between patterns.
    let mut blocks = Vec::new();
    for cycle in 0..5u8 {
        for mut b in mixture() {
            if b[0] == 0x33 {
                b[1] = b'0' + cycle;
            }
            blocks.push(b);
        }
    }
    let mut air = frame(&header());
    air.extend(frames(&blocks, 105));
    finish(&mut air);
    let mut expected = wanted(&blocks);
    expected.push(Event::End);
    for (offset, ppm, inverted) in [
        (0, 0.0, false),
        (1, 100.0, true),
        (3, -100.0, false),
        (4, 200.0, false),
        (2, -200.0, true),
    ] {
        let events = receive(&audio(&air, offset, 6000.0, 700.0, 900.0, ppm, inverted));
        assert!(
            matches!(events[0], Event::Header(h) if h.inverted == inverted),
            "{offset} {ppm}"
        );
        assert_eq!(
            &events[1..],
            expected,
            "offset {offset}, {ppm} ppm, inverted {inverted}"
        );
    }
}

#[test]
fn a_listener_who_missed_the_header_finds_the_pattern() {
    let blocks: Vec<[u8; 6]> = (0..40u8)
        .map(|n| {
            block(
                0x35,
                &[b'A' + n % 26, b'0' + n / 10, b'0' + n % 10, b'x', b'y'],
            )
        })
        .collect();
    let mut air = frames(&blocks, 84);
    finish(&mut air);
    for (skip, inverted) in [(40 * 96, false), (15 * 96 + 50, true)] {
        // From the middle of the first cycle: its blocks had no pattern before them here.
        let events = receive(&audio(&air[skip..], 3, 7000.0, 0.0, 300.0, 50.0, inverted));
        let first = if skip >= 21 * 96 { 20 } else { 10 };
        let mut expected = vec![Event::Gap];
        expected.extend(wanted(&blocks[first..]));
        expected.push(Event::End);
        assert_eq!(events, expected, "from bit {skip}");
    }
}

#[test]
fn nothing_comes_from_noise_or_from_a_stretch_that_lost_its_place() {
    let mut seed = 0x0bad_5eedu32;
    let mut noise = |n: usize| -> Vec<i16> {
        (0..n)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed >> 16) as i16 / 3
            })
            .collect()
    };
    assert_eq!(receive(&noise(24_000 * 60)), []);
    // A transmission that is cut off in the middle of a cycle and followed by noise: the blocks
    // of the complete cycles, nothing of the cut one, and the end once two patterns are missing.
    let blocks: Vec<[u8; 6]> = (0..30u8)
        .map(|n| block(0x40 + n % 4, &[b'a' + n; 5]))
        .collect();
    let mut air = frame(&header());
    air.extend(frames(&blocks, 2 * 21 + 12));
    let mut pcm = audio(&air, 0, 8000.0, 0.0, 0.0, 0.0, false);
    pcm.truncate(pcm.len() - 24);
    pcm.extend(noise(24_000 * 2));
    let events = receive(&pcm);
    let mut expected = wanted(&blocks[..20]);
    expected.push(Event::Gap);
    expected.push(Event::End);
    assert_eq!(&events[1..], expected);
}

#[test]
fn filtered_handset_model_recovers_header_and_complete_slow_data() {
    let blocks: Vec<_> = (0..5).flat_map(|_| mixture()).collect();
    let mut air = frame(&header());
    air.extend(frames(&blocks, 105));
    finish(&mut air);
    let mut expected = wanted(&blocks);
    expected.push(Event::End);
    let mut failures = 0;
    for (offset, ppm, inverted, level, noise, corners) in [
        (0, 0.0, false, 500.0, 2.0, [1.0; 3]),
        (1, 100.0, true, 1000.0, 2.0, [1.0; 3]),
        (2, -100.0, false, 125.0, 8.0, [1.0; 3]),
        (3, 200.0, true, 500.0, 2.0, [1.0; 3]),
        (4, -200.0, false, 500.0, 2.0, [1.0; 3]),
        (0, 0.0, true, 500.0, 2.0, [0.8; 3]),
        (2, 100.0, false, 1000.0, 2.0, [1.25; 3]),
        (3, -100.0, true, 125.0, 2.0, [1.0, 0.8, 1.0]),
        (4, 0.0, false, 500.0, 2.0, [1.0, 1.25, 1.0]),
        (0, 100.0, true, 1000.0, 2.0, [1.0, 1.0, 0.8]),
        (2, -100.0, false, 500.0, 2.0, [1.0, 1.0, 1.25]),
    ] {
        let pcm = support::radtel_audio(&air, offset, level, noise, ppm, inverted, corners);
        let mut receiver = Receiver::with_audio_path(udstar::AudioPath::Radtel);
        let mut events = Vec::new();
        for chunk in pcm.chunks(173) {
            receiver.push_events(chunk, |e| events.push(e));
        }
        let good_header =
            matches!(events.first(), Some(Event::Header(h)) if h.source == *b"TEST    ");
        let good_data = good_header && events[1..] == expected;
        eprintln!("case {offset} {ppm} {level}: header {good_header}, exact {good_data}, events {}, matches {}", events.len(), events.iter().skip(1).zip(&expected).filter(|(a,b)| a == b).count());
        if !good_data {
            failures += 1;
            for (i, (a, b)) in events.iter().skip(1).zip(&expected).enumerate() {
                if a != b {
                    eprintln!("mismatch {i}: {a:?}, expected {b:?}");
                }
            }
        }
    }
    assert_eq!(failures, 0);
}

#[test]
fn a_block_cut_by_the_last_frame_is_not_reported() {
    // The transmission ends after the first half of the third block: the last frame's pattern
    // stands where the second half would have been.
    let blocks = mixture();
    for data_frames in [5, 6, 7] {
        let mut air = frame(&header());
        air.extend(frames(&blocks, data_frames));
        // The last frame replaces the data field of the final frame.
        air.truncate(air.len() - 24);
        air.extend(last());
        let events = receive(&audio(&air, 1, 9000.0, 0.0, 0.0, 0.0, false));
        let whole = (data_frames - 2) / 2;
        let mut expected = wanted(&blocks[..whole]);
        expected.push(Event::End);
        assert_eq!(&events[1..], expected, "{data_frames} frames");
    }
}

#[test]
fn one_missing_sync_reports_a_gap_before_recovered_blocks() {
    let blocks: Vec<_> = (0..3).flat_map(|_| mixture()).collect();
    let mut air = frame(&header());
    let start = air.len();
    air.extend(frames(&blocks, 63));
    air[start + 21 * 96 + 72..start + 22 * 96].fill(0);
    finish(&mut air);
    let events = receive(&audio(&air, 0, 8000.0, 0.0, 0.0, 0.0, false));
    let mut expected = vec![Event::Gap];
    expected.extend(wanted(&blocks[10..]));
    expected.push(Event::End);
    assert!(matches!(events[0], Event::Header(_)));
    assert_eq!(&events[1..], expected);
}

#[test]
fn unconfirmed_late_entry_does_not_release_data_on_end() {
    let mut air = frames(&mixture(), 10);
    finish(&mut air);
    assert_eq!(
        receive(&audio(&air, 1, 8000.0, 0.0, 0.0, 0.0, false)),
        [Event::Gap, Event::End]
    );
}

#[test]
fn last_pattern_inside_voice_bits_is_not_an_end() {
    let blocks = mixture();
    let mut air = frame(&header());
    let start = air.len();
    air.extend(frames(&blocks, 21));
    air[start + 3 * 96 + 24..start + 4 * 96 - 24].copy_from_slice(&last());
    finish(&mut air);
    let events = receive(&audio(&air, 2, 9000.0, 0.0, 0.0, 0.0, false));
    let mut expected = wanted(&blocks);
    expected.push(Event::End);
    assert_eq!(&events[1..], expected);
}

#[test]
fn handset_path_is_bounded_on_extremes_noise_silence_and_reset() {
    let mut receiver = Receiver::with_audio_path(udstar::AudioPath::Radtel);
    let mut events = Vec::new();
    for value in [i16::MIN, i16::MAX, 0] {
        for _ in 0..250 {
            receiver.push_events(&[value; 192], |e| events.push(e));
        }
    }
    let mut seed = 0x19a0_4321u32;
    for chunk in 0..7500 {
        let mut pcm = [0; 192];
        for (i, sample) in pcm.iter_mut().enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *sample = if chunk < 500 {
                if i & 1 == 0 {
                    i16::MIN
                } else {
                    i16::MAX
                }
            } else {
                (seed >> 16) as i16
            };
        }
        receiver.push_events(&pcm, |e| events.push(e));
    }
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::Header(_) | Event::Block(_))));
    let blocks = mixture();
    let mut air = frame(&header());
    air.extend(frames(&blocks, 21));
    finish(&mut air);
    let pcm = support::radtel_audio(&air, 3, 500.0, 2.0, 0.0, false, [1.0; 3]);
    receiver.reset();
    receiver.push_events(&pcm[..5000], |_| {});
    receiver.reset();
    events.clear();
    receiver.push_events(&[0; 24_000], |e| events.push(e));
    assert!(events.is_empty());
    receiver.push_events(&pcm, |e| events.push(e));
    assert!(matches!(events.first(), Some(Event::Header(h)) if h.source == *b"TEST    "));
    let mut expected = wanted(&blocks);
    expected.push(Event::End);
    assert_eq!(&events[1..], expected);
    events.clear();
    receiver.push_events(&[0; 48_000], |e| events.push(e));
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::Header(_) | Event::Block(_))));
    events.clear();
    let next_pcm = support::radtel_audio(&air, 1, 125.0, 2.0, 50.0, true, [1.0; 3]);
    receiver.push_events(&next_pcm, |e| events.push(e));
    assert!(matches!(events.first(), Some(Event::Header(h)) if h.inverted));
    assert_eq!(&events[1..], expected);
}

#[test]
fn repeated_header_parser_checks_every_byte() {
    let bytes = header();
    assert_eq!(
        udstar::Header::from_bytes(&bytes).unwrap().source,
        *b"TEST    "
    );
    for at in 0..41 {
        let mut corrupt = bytes;
        corrupt[at] ^= 1;
        assert!(udstar::Header::from_bytes(&corrupt).is_none());
    }
}

#[test]
fn handset_reacquires_after_inter_call_noise_without_reset() {
    let blocks: Vec<_> = (0..3).flat_map(|_| mixture()).collect();
    let mut air = frame(&header());
    air.extend(frames(&blocks, 63));
    finish(&mut air);
    let mut expected = wanted(&blocks);
    expected.push(Event::End);
    for noise_peak in [64, 256, 1024, 8192, 32767] {
        let mut receiver = Receiver::with_audio_path(udstar::AudioPath::Radtel);
        let mut seed = 0x7913_1234u32;
        for (level, inverted) in [(500.0, true), (125.0, false)] {
            let mut events = Vec::new();
            for _ in 0..500 {
                let mut noise = [0; 192];
                for value in &mut noise {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    *value = (((seed >> 16) as i16 as i32) * noise_peak / 32768) as i16;
                }
                receiver.push_events(&noise, |e| events.push(e));
            }
            assert!(!events
                .iter()
                .any(|e| matches!(e, Event::Header(_) | Event::Block(_))));
            events.clear();
            let pcm = support::radtel_audio(&air, 3, level, 2.0, 100.0, inverted, [1.0; 3]);
            receiver.push_events(&pcm, |e| events.push(e));
            assert!(
                matches!(events.first(), Some(Event::Header(h)) if h.inverted == inverted),
                "noise {noise_peak}, level {level}"
            );
            assert_eq!(&events[1..], expected, "noise {noise_peak}, level {level}");
        }
    }
}

#[test]
fn handset_late_entry_can_learn_without_a_radio_header() {
    let blocks: Vec<_> = (0..3).flat_map(|_| mixture()).collect();
    let mut air = frames(&blocks, 63);
    finish(&mut air);
    for inverted in [false, true] {
        let pcm = support::radtel_audio(&air, 2, 125.0, 2.0, -100.0, inverted, [1.0; 3]);
        let mut receiver = Receiver::with_audio_path(udstar::AudioPath::Radtel);
        let mut events = Vec::new();
        receiver.push_events(&pcm, |e| events.push(e));
        let mut expected = vec![Event::Gap];
        expected.extend(wanted(&blocks));
        expected.push(Event::End);
        assert_eq!(events, expected);
    }
}
