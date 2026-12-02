//! APRS-56.4: the DSP task's per-block work on noise, timed on the host (the radio's `work_max_us` measured
//! 6.9 ms on a 2 ms block). Run by hand: `cargo test -p ferrite-core --release --test decoder_blocks -- --ignored
//! --nocapture`.
use ferrite_core::decoders::{Decoder, Found, RATE_HZ};
use std::time::Instant;

#[test]
#[ignore]
fn afsk_block_work_on_noise() {
    let block = (RATE_HZ / 500) as usize; // 2 ms
    let mut d = Decoder::afsk();
    let mut seed = 0x1234_5678u32;
    let mut noise = || {
        let mut s = 0i32;
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            s += (seed >> 16) as i32 - 32768;
        }
        (s / 8) as i16
    };
    let blocks = 60 * 500;
    let mut times = Vec::with_capacity(blocks);
    let (mut frames, mut misses) = (0, 0);
    for _ in 0..blocks {
        let b: Vec<i16> = (0..block).map(|_| noise()).collect();
        let t = Instant::now();
        d.push(&b, |f| match f {
            Found::Frame(_) => frames += 1,
            Found::Miss(_) => misses += 1,
            _ => {}
        });
        times.push(t.elapsed().as_nanos() as u64);
    }
    let mut s = times.clone();
    s.sort_unstable();
    let mean = times.iter().sum::<u64>() / blocks as u64;
    println!("blocks {blocks}, mean {mean} ns, p50 {} ns, p99 {} ns, p99.9 {} ns, max {} ns", s[blocks / 2], s[blocks * 99 / 100], s[blocks * 999 / 1000], s[blocks - 1]);
    println!("over 4x mean: {}, over 10x: {}; frames {frames}, misses {misses}", times.iter().filter(|&&t| t > 4 * mean).count(), times.iter().filter(|&&t| t > 10 * mean).count());
}

/// APRS-56.4: the radio's own receive arithmetic (the decimator, then the AFSK decoder) on each WAV in
/// `$WAV_DIR` (48 kHz mono, an SDR's FM audio): frames decoded per file. Run by hand with `--ignored --nocapture`.
#[test]
#[ignore]
fn afsk_decodes_wav_dir() {
    let Ok(dir) = std::env::var("WAV_DIR") else { return };
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    files.sort();
    for f in files {
        let b = std::fs::read(&f).unwrap();
        let pcm: Vec<i16> = b[44..].as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
        // as the ADC would give it: 12 bits around mid-scale
        let adc: Vec<u16> = pcm.iter().map(|&x| (2048 + x as i32 / 24).clamp(0, 4095) as u16).collect();
        // CUT=1: also the latest start (ms after the recording's first sample) that still decodes, 5 ms steps
        let latest = std::env::var("CUT").is_ok().then(|| (0..80).map(|c| c * 5).take_while(|&c| frames(&adc[c * 48..]) > 0).last());
        let n = frames(&adc);
        println!("{} {n} {latest:?}", f.file_name().unwrap().to_string_lossy());
    }
}

/// The frames the radio's arithmetic decodes from ADC samples at 48 kHz.
fn frames(adc: &[u16]) -> usize {
    let mut n = 0;
    feed_adc(&mut Decoder::afsk(), adc, |event| {
        if let Found::Frame(_) = event {
            n += 1;
        }
    });
    n
}

/// Feed the same 12-bit ADC counts, filter and DMA block sizes as the radio.
fn feed_adc(slot: &mut Decoder, adc: &[u16], mut found: impl FnMut(Found)) {
    use ferrite_core::audio::{Decim, BLOCK_IN, BLOCK_OUT};
    let mut decimator = Decim::new();
    for block in adc.chunks(BLOCK_IN) {
        let mut audio = [0; BLOCK_OUT];
        let mut count = 0;
        decimator.block(block, |sample| {
            audio[count] = sample;
            count += 1;
        });
        slot.push(&audio[..count], &mut found);
    }
}

#[cfg(feature = "hf-digital")]
mod fm_audio {
    use super::*;
    use ferrite_core::audio::{afsk_tx, to_dac, uafsk, ADC_HZ};
    use ferrite_core::decoders::Claim;
    use ferrite_core::msg::DecoderKind;
    use std::f64::consts::{PI, TAU};

    fn received(slot: &mut Decoder, claim: Claim, run: u16, adc: &[u16]) -> Vec<u8> {
        slot.set(claim, DecoderKind::Afsk);
        assert_eq!(slot.claim(), claim);
        let mut text = Vec::new();
        feed_adc(slot, adc, |event| match event {
            Found::HfByte(session, byte) => {
                assert_eq!(session, run);
                text.push(byte);
            }
            _ => panic!("unexpected event from the text decoder"),
        });
        text
    }

    #[test]
    fn vhf_rtty_audio_decodes_both_tone_orders() {
        let mut slot = Decoder::afsk();
        let bit_samples = ADC_HZ as usize * 22 / 1000;
        for (reverse, run) in [(false, 7), (true, 8)] {
            let mut adc = Vec::new();
            let mut phase = 0.37_f64;
            let mut tone = |mark: bool, samples: usize| {
                let hz = if mark != reverse { 2125.0 } else { 2295.0 };
                for _ in 0..samples {
                    adc.push((2048.0 + 380.0 * phase.sin()) as u16);
                    phase += TAU * hz / f64::from(ADC_HZ);
                }
            };
            tone(true, 3 * bit_samples + 47);
            for letter in [14, 23] { // ITA2 C and Q, least significant bit first
                tone(false, bit_samples);
                for bit in 0..5 {
                    tone(letter & (1 << bit) != 0, bit_samples);
                }
                tone(true, 3 * bit_samples / 2);
            }
            tone(true, bit_samples);
            assert_eq!(received(&mut slot, Claim::Rtty { run, reverse }, run, &adc), b"CQ");
        }
    }

    #[test]
    fn vhf_bpsk31_audio_and_aprs_after_release() {
        let mut slot = Decoder::afsk();
        let symbol_samples = ADC_HZ as usize * 32 / 1000;
        let mut adc = vec![2048; 197];
        let mut sign = 1.0;
        // The two ASCII Varicodes C (10101101) and Q (111011101), with 00 delimiters.
        let bits = std::iter::repeat_n(b'0', 32)
            .chain(b"101011010011101110100".iter().copied())
            .chain(std::iter::repeat_n(b'1', 24));
        for bit in bits {
            for n in 0..symbol_samples {
                let carrier = (TAU * 1500.0 * adc.len() as f64 / f64::from(ADC_HZ)).cos();
                let envelope = if bit == b'0' { (PI * n as f64 / symbol_samples as f64).cos() } else { 1.0 };
                adc.push((2048.0 + 380.0 * sign * envelope * carrier) as u16);
            }
            if bit == b'0' {
                sign = -sign;
            }
        }
        assert_eq!(received(&mut slot, Claim::Psk31(23), 23, &adc), b"CQ");

        slot.set(Claim::None, DecoderKind::Afsk);
        let mut packet: Vec<u8> = b"APRS  ".iter().map(|c| c << 1).collect();
        packet.push(0x60);
        packet.extend(b"N0ABC ".iter().map(|c| c << 1));
        packet.extend([0x61, 0x03, 0xf0]);
        packet.extend_from_slice(b">APRS receive test");
        let adc: Vec<_> = uafsk::Modulator::new(&packet, afsk_tx(300)).map(to_dac).collect();
        let mut frames = Vec::new();
        feed_adc(&mut slot, &adc, |event| {
            if let Found::Frame(bytes) = event {
                frames.push(bytes.to_vec());
            }
        });
        assert_eq!(frames, [packet]);
    }
}
