use uflex::encode::{self, Content, Msg};
use uflex::stream::{Calibration, Receiver};
use uflex::{Address, Mode};

fn receiver() -> Receiver {
    let mut taps = [0; 33];
    taps[16] = 64;
    Receiver::new(Calibration { taps_q7: taps, bias: 0, samples_per_symbol_q16: 10 << 16 }).unwrap()
}

fn pcm(bad_checksum: bool) -> Vec<i16> {
    let address = Address::from_capcode(12345).unwrap();
    let mut phase = encode::phase(&[Msg { address, content: Content::alpha(b"STREAM TEST") }]).unwrap();
    if bad_checksum {
        let start = ((phase[2] >> 7) & 127) as usize;
        phase[start] ^= 1; // Still a valid BCH codeword; message checksum must catch it.
    }
    modulate(phase)
}

fn modulate(phase: [u32; uflex::WORDS]) -> Vec<i16> {
    let mut samples = vec![0; 361];
    encode::frame(Mode::S1600L2, 4, 12, &[phase], |level| {
        samples.extend([if level != 0 { 20_000 } else { -20_000 }; 10]);
    });
    samples.extend([0; 80]);
    samples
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

    let mut rx = receiver();
    let mut count = 0;
    for sample in modulate(words) {
        if let Some(frame) = rx.push(sample) {
            frame.pages(&mut [0; 8], |p| {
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
        }
    }
    assert_eq!(count, 2);
}
