use super::*;
use std::{boxed::Box, vec::Vec};

fn voice() -> Box<Voice> {
    let mut v = Box::new(Voice::new());
    v.reset();
    assert!(v.take_discontinuity());
    v
}

fn bits() -> [u8; 49] {
    let mut out = [0; 49];
    out[0] = 1;
    out[4] = 1;
    out
}

// Independent Boolean encoder, including repetition, PN and interleave. The
// production receiver never creates its own expected payload or waveform.
fn wire(bits: [u8; 49], bad_padding: bool) -> Vec<u8> {
    let mut code = Vec::new();
    for bit in &bits[..27] { code.extend([*bit; 3]); }
    code.extend(&bits[27..]);
    code.push(u8::from(bad_padding));
    let mut pn = [true, true, true, false, false, true, false, false, true];
    for bit in &mut code {
        *bit ^= u8::from(pn[8]);
        let next = pn[8] ^ pn[4];
        pn.rotate_right(1);
        pn[0] = next;
    }
    let mut out = Vec::new();
    for column in 0..26 { for row in 0..4 { out.push(code[row * 26 + column]); } }
    out
}

fn packet(fi: u8, bad_at: Option<usize>) -> Vec<i16> {
    let mut symbols = receive_fixtures::frame([fi, 0, 2, 0], false);
    let mut payload = Vec::new();
    for unit in 0..5 {
        payload.extend([0; 40]);
        payload.extend(wire(bits(), bad_at == Some(unit)));
    }
    for (at, pair) in payload.chunks_exact(2).enumerate() {
        symbols[120 + at] = pair[0] * 2 + pair[1];
    }
    let mut pcm = receive_fixtures::shaped(&symbols, 3500., 1200., false, 0.2, 0., 0.);
    pcm.extend([1200; 160]);
    pcm
}

fn receive(v: &mut Voice, fi: u8, bad_at: Option<usize>) {
    for chunk in packet(fi, bad_at).chunks(192) { v.push(chunk, |_| {}); }
}

fn quiet(v: &mut Voice, samples: usize) {
    for chunk in std::vec![1200; samples].chunks(192) { v.push(chunk, |_| {}); }
}

fn finish(v: &mut Voice) {
    for _ in 0..=umvoice::MAX_STAGED_ADVANCES {
        if v.synthesize_step() { return; }
    }
    panic!("bounded codec did not complete a ready unit");
}

fn drain(v: &mut Voice) -> Vec<i16> {
    let mut out = Vec::new();
    for _ in 0..100 {
        if v.ready() { finish(v); }
        v.publish();
        while let Some(sample) = v.sample() { out.push(sample); }
        v.publish();
        if !v.ready() && !v.held && v.pcm_available() == 0 { return out; }
    }
    panic!("bounded input failed to drain");
}

// Each segment uses a separately initialized codec, not Voice or its marker
// helpers. This catches lost/reordered audio and missing/early history resets.
fn expected(segments: &[(usize, Option<usize>)]) -> Vec<i16> {
    let mut out = Vec::new();
    for &(count, bad_at) in segments {
        let mut storage = Box::<State>::new_uninit();
        let codec = State::init_in_place(&mut storage, 1);
        for unit in 0..count {
            let mut pcm = [0; SAMPLES];
            let input = if bad_at == Some(unit) { [255; 49] } else { bits() };
            let status = codec.decode_pcm(&input, &mut pcm);
            assert_eq!(status, if bad_at == Some(unit) { DecodeStatus::InvalidBits } else { DecodeStatus::Decoded });
            out.extend(pcm.map(|s| (i32::from(s) * 4).clamp(-32768, 32767) as i16));
        }
    }
    out
}

#[test]
fn packed_boundary_is_distinct_from_padding_errors_and_survives_ring_wrap() {
    for last in 0..=255 {
        let mut b = Buffers::new();
        let mut packed = [0; 7]; packed[6] = last;
        assert!(b.enqueue_packed(&packed));
        assert_eq!(b.front_boundary(), last & 0x80 != 0);
        if last & 0x7e != 0 { assert_eq!(b.front(), [255; 49]); }
        else { let mut expected = [0; 49]; expected[48] = last & 1; assert_eq!(b.front(), expected); }
    }
    let mut b = Buffers::new();
    for offset in 0..UNITS * 3 {
        for (boundary, invalid) in [(false, true), (true, false), (false, false), (true, true)] {
            assert!(b.enqueue(&if invalid { [255; 49] } else { bits() }, boundary));
        }
        for (boundary, invalid) in [(false, true), (true, false), (false, false), (true, true)] {
            assert_eq!(b.front_boundary(), boundary, "ring offset {offset}");
            assert_eq!(b.front(), if invalid { [255; 49] } else { bits() });
            b.consumed();
        }
        // Advance by five in total, covering every start position in a 12-slot ring.
        assert!(b.enqueue(&bits(), false)); b.consumed();
    }
}

#[test]
fn sparse_rf_gap_preserves_pending_held_and_published_audio_in_codec_order() {
    for state in 0..3 { for bad_first in [false, true] {
        let mut v = voice(); receive(&mut v, 0x60, None);
        assert_eq!(v.stats.rf_units, 5);
        let mut actual = Vec::new();
        finish(&mut v); finish(&mut v);
        if state == 0 { assert!(!v.synthesize_step()); assert!(v.pending); }
        else {
            finish(&mut v); assert!(v.held);
            if state == 2 {
                // Already handed to DMA; it must not be invalidated by a gap.
                for _ in 0..256 { actual.push(v.sample().unwrap()); }
            }
        }
        let before = (v.pending, v.held, v.pcm_available());
        quiet(&mut v, 2400); receive(&mut v, 0x60, bad_first.then_some(0));
        assert_eq!(v.stats.rf_units, 10);
        assert_eq!((v.pending, v.held, v.pcm_available()), before);
        assert!(!v.take_discontinuity());
        if state == 1 { assert!(v.prefilled()); } // old3 completed + old2/new5 packed
        actual.extend(drain(&mut v));
        let reference = expected(&[(5, None), (5, bad_first.then_some(0))]);
        assert_eq!(actual, reference);
        assert_eq!((v.stats.decoded, v.stats.rejected), (10 - u32::from(bad_first), u32::from(bad_first)));
        if !bad_first { assert_ne!(reference, expected(&[(10, None)]), "history reset must matter"); }
    } }
}

#[test]
fn adjacent_rf_frames_keep_history_and_repeated_gaps_reset_at_each_boundary() {
    let mut v = voice();
    receive(&mut v, 0x60, None); receive(&mut v, 0x60, None);
    assert_eq!(v.stats.rf_units, 10);
    assert!(!v.take_discontinuity());
    assert_eq!(drain(&mut v), expected(&[(10, None)]));
    let mut v = voice(); let mut actual = Vec::new();
    for turn in 0..6 {
        if turn != 0 { quiet(&mut v, 2400); }
        receive(&mut v, 0x60, None);
        actual.extend(drain(&mut v));
    }
    assert_eq!(actual, expected(&[(5, None); 6]));
    assert_eq!(v.stats.rf_units, 30);
}

#[test]
fn explicit_clears_cancel_boundaries_and_terminators_preserve_them() {
    for action in 0..4 {
        let mut v = voice(); receive(&mut v, 0x60, None);
        assert!(!v.synthesize_step());
        quiet(&mut v, 2400); receive(&mut v, 0x60, None);
        assert!(v.pending && v.buffers.unit_len == 9);
        match action {
            0 => v.reset(),
            1 => v.underflow(),
            2 => receive(&mut v, 0x20, None),
            _ => { quiet(&mut v, 2400); receive(&mut v, 0x60, None); }
        }
        assert!(!v.pending && !v.held && v.pcm_available() == 0);
        if action == 3 {
            assert_eq!(v.stats.overflow, 1);
            assert_eq!(v.buffers.unit_len, 5);
            assert!(!v.buffers.front_boundary()); // congestion already reset history
            assert_eq!(drain(&mut v), expected(&[(5, None)]));
        } else {
            assert_eq!(v.buffers.unit_len, 0);
            receive(&mut v, 0x60, None);
            assert_eq!(drain(&mut v), expected(&[(5, None)]));
        }
    }
    let mut v = voice(); receive(&mut v, 0x60, None);
    quiet(&mut v, 2400); receive(&mut v, 0x60, None);
    receive(&mut v, 0xa0, None);
    assert!(v.ended && !v.take_discontinuity());
    assert_eq!(drain(&mut v), expected(&[(5, None), (5, None)]));
    v.underflow(); assert_eq!(v.stats.underflow, 0);
}

fn fill_half(v: &mut Voice, out: &mut [i16; 128]) -> bool {
    v.publish(); let mut full = true;
    for sample in out { *sample = v.sample().unwrap_or_else(|| { full = false; 0 }); }
    if full { v.publish(); } else { v.underflow(); }
    full
}

// Actual receiver, codec and PCM queues with a deterministic capacity schedule:
// at most one complete unit per 8 ms wake. This checks ordering/ownership, not CPU
// timing. Consume a physical half before announcing that same half as writable.
#[test]
fn missing_rf_frame_and_delayed_grant_preserve_dma_prefix_and_bounded_tail() {
    for grant in [1, 70] { for phase in 0..2 { for terminated in [false, true] {
        let mut input = std::vec![1200; 48_000];
        for start in [0, 4800] {
            let frame = packet(0x60, None);
            input[start..start + frame.len()].copy_from_slice(&frame);
        }
        if terminated {
            let frame = packet(0xa0, None);
            input[9600..9600 + frame.len()].copy_from_slice(&frame);
        }
        let mut v = voice();
        let mut dma = [[0; 128]; 2];
        let (mut running, mut next, mut half, mut tail) = (false, 0, 0, 0);
        let (mut requested, mut stopped) = (None, None);
        let mut played = Vec::new(); let mut starts = 0;
        for (tick, samples) in input.chunks(192).enumerate() {
            assert!(!v.take_discontinuity(), "gap must not stop DMA");
            if running && tick == next {
                played.extend(dma[half]);
                if tail != 0 {
                    dma[half].fill(0); tail -= 1;
                    if tail == 0 { running = false; requested = None; stopped = Some(tick); }
                } else if !fill_half(&mut v, &mut dma[half]) { tail = 2; }
                half ^= 1; next += 2;
            } else if !running && v.prefilled() {
                if requested.is_some_and(|at| tick >= at + grant) {
                    let first = fill_half(&mut v, &mut dma[0]);
                    let second = if first { fill_half(&mut v, &mut dma[1]) } else { dma[1].fill(0); false };
                    if !second { tail = 2; }
                    running = true; half = 0; next = tick + 2 + phase; starts += 1;
                } else { requested.get_or_insert(tick); }
            }
            v.push(samples, |_| {});
            if v.ready() { finish(&mut v); }
        }
        let reference = expected(&[(5, None), (5, None)]);
        assert_eq!(v.stats.rf_units, 10);
        assert_eq!((v.stats.decoded, v.stats.rejected, v.stats.overflow), (10, 0, 0));
        assert_eq!(starts, 1);
        assert_eq!(&played[..reference.len()], reference);
        assert!(played[reference.len()..].iter().all(|&s| s == 0));
        assert!(stopped.unwrap() < 180 && !running);
        assert!(v.idle());
        assert!(v.stats.underflow <= 1);
    } } }
}

#[cfg(feature = "rx-audio-probe")]
#[test]
fn host_cannot_inject_an_internal_history_boundary() {
    let mut v = voice(); v.test_start();
    for last in [0x80, 0x81, 0xff] {
        let mut packed = [0; 7]; packed[6] = last;
        let before = (v.stats(), v.buffers.unit_len, v.quiet_samples);
        assert!(!v.test_unit(packed));
        assert_eq!((v.stats(), v.buffers.unit_len, v.quiet_samples), before);
    }
    v.reset();
}
