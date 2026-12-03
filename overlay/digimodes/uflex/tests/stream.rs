use uflex::encode::{self, Content, Msg};
use uflex::stream::{Calibration, Receiver};
use uflex::{Address, Mode};

fn receiver() -> Receiver {
    let mut taps = [0; 33];
    taps[16] = 64;
    Receiver::new(Calibration { taps_q7: taps, bias: 0, samples_per_symbol_q16: 10 << 16 }).unwrap()
}

fn pcm(bad_checksum: bool) -> Vec<i16> {
    pcm_channel(bad_checksum, 0, false)
}

fn pcm_channel(bad_checksum: bool, ppm: i32, inverted: bool) -> Vec<i16> {
    let address = Address::from_capcode(12345).unwrap();
    let mut phase = encode::phase(&[Msg { address, content: Content::alpha(b"STREAM TEST") }]).unwrap();
    if bad_checksum {
        let start = ((phase[2] >> 7) & 127) as usize;
        phase[start] ^= 1; // Still a valid BCH codeword; message checksum must catch it.
    }
    modulate_channel(phase, ppm, inverted)
}

fn modulate_channel(phase: [u32; uflex::WORDS], ppm: i32, inverted: bool) -> Vec<i16> {
    let mut samples = vec![0; 361];
    let start = samples.len();
    let mut symbols = 0u64;
    encode::frame(Mode::S1600L2, 4, 12, &[phase], |level| {
        symbols += 1;
        let clock = (1_000_000 + ppm) as u64;
        let end = (symbols * 10_000_000).div_ceil(clock) as usize;
        let sample = if (level != 0) != inverted { 20_000 } else { -20_000 };
        samples.resize(start + end, sample);
    });
    samples.extend([0; 80]);
    samples
}

#[test]
fn either_polarity_with_modest_clock_error_preserves_complete_pages() {
    // The ordinary dotting/A prefix also produces an opposite-polarity candidate
    // at the 12-error threshold, 48 symbols before the complete true sync. Neither
    // polarity may monopolize acquisition while that earlier candidate is checked.
    let expected = replay(&mut receiver(), &pcm(false), 1);
    assert_eq!((expected.0, expected.1.len()), (1, 1));
    for inverted in [false, true] {
        for ppm in [-100, 0, 100] {
            assert_eq!(replay(&mut receiver(), &pcm_channel(false, ppm, inverted), 137), expected,
                "inverted={inverted}, clock={ppm} ppm");
            assert_eq!(replay(&mut receiver(), &pcm_channel(true, ppm, inverted), 137), (1, Vec::new()),
                "bad body accepted: inverted={inverted}, clock={ppm} ppm");
        }
    }
}

#[test]
fn polarity_is_reacquired_for_each_frame() {
    let expected = replay(&mut receiver(), &pcm(false), 1).1;
    let mut rx = receiver();
    for inverted in [false, true, false, true] {
        assert_eq!(replay(&mut rx, &pcm_channel(false, 0, inverted), 69), (1, expected.clone()));
    }
    rx.reset();
    assert_eq!(replay(&mut rx, &pcm_channel(false, 0, true), 31), (1, expected));
}

fn replay(rx: &mut Receiver, samples: &[i16], chunk: usize) -> (usize, Vec<Vec<u32>>) {
    let mut count = 0;
    let mut pages = Vec::new();
    for part in samples.chunks(chunk) {
        for sample in part {
            if let Some(frame) = rx.push(*sample) {
                assert_eq!((frame.cycle, frame.number), (4, 12));
                count += 1;
                frame.alpha_pages(|page| {
                    assert_eq!(page.address, Address::from_capcode(12345).unwrap().first);
                    pages.push(page.body.to_vec());
                });
            }
        }
    }
    (count, pages)
}

#[test]
fn streaming_recovers_alpha_across_arbitrary_chunks_and_rejects_bad_body() {
    let samples = pcm(false);
    let mut rx = receiver();
    let (count, expected) = replay(&mut rx, &samples, 1);
    assert_eq!((count, expected.len()), (1, 1));
    for chunk in [7, 128, 1103] {
        rx.reset();
        assert_eq!(replay(&mut rx, &samples, chunk), (1, expected.clone()));
    }
    rx.reset();
    assert_eq!(replay(&mut rx, &pcm(true), 69), (1, Vec::new()));
}

#[test]
fn a_gap_discards_the_partial_frame() {
    let samples = pcm(false);
    let mut rx = receiver();
    assert_eq!(replay(&mut rx, &samples[..9000], 31), (0, Vec::new()));
    rx.reset();
    assert_eq!(replay(&mut rx, &samples[9000..], 173), (0, Vec::new()));
}

#[test]
fn delivers_native_pages_with_complete_payload_checks() {
    let short = Address::from_capcode(12345).unwrap();
    let long = Address::from_capcode(2_101_250).unwrap();
    let messages = [
        Msg { address: short, content: Content::alpha(b"COMPLETE ALPHA") },
        Msg { address: long, content: Content::Numeric(b"567-123") },
        Msg { address: short, content: Content::Short(b"555") },
        Msg { address: short, content: Content::Tone },
        Msg { address: short, content: Content::Alpha { text: b"FRAGMENT", fragment: 3, more: true, number: 1 } },
        Msg { address: short, content: Content::alpha(b"DAMAGED AFTER BUFFER") },
    ];
    let mut words = encode::phase(&messages).unwrap();
    let vectors = ((words[0] >> 10) & 63) as usize;
    let damaged_vector = words[vectors + 6]; // six preceding address words, including one long address
    let last = ((damaged_vector >> 7) & 127) + ((damaged_vector >> 14) & 127) - 1;
    words[last as usize] ^= 1;

    for inverted in [false, true] {
        let mut rx = receiver();
        let mut count = 0;
        for sample in modulate_channel(words, 0, inverted) {
            if let Some(frame) = rx.push(sample) {
                let summary = frame.pages(&mut [0; 8], |p| {
                    assert_eq!((p.at.cycle, p.at.frame), (4, 12));
                    assert_eq!(p.checked, Some(true));
                    assert_eq!(p.errors, 0);
                    match count {
                        0 => {
                            assert_eq!(p.word_index, 1);
                            assert_eq!((p.address, p.kind, p.text), (short, uflex::Kind::Alpha, &b"COMPLETE"[..]));
                            assert!(p.truncated);
                        }
                        1 => {
                            assert_eq!(p.word_index, 2);
                            assert_eq!((p.address, p.kind, p.text), (long, uflex::Kind::Numeric, &b"567-123"[..]));
                        }
                        _ => panic!("unexpected page"),
                    }
                    count += 1;
                });
                assert_eq!((summary.state, summary.pages, summary.lost, summary.bad_words),
                    (uflex::PhaseState::Read, 6, 0, 0));
            }
        }
        assert_eq!(count, 2);
    }
}
