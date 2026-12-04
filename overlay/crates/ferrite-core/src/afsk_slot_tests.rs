//! Behavioural parity with a directly constructed Bell 202/FX.25 modem.
//! The same tests run with and without the optional typed-slot representation.

use super::*;
use crate::msg::DecoderKind;
use std::vec::Vec;
use uafsk::{Modulator, TxConfig};

#[derive(Debug, PartialEq)]
enum PacketEvent {
    Frame(Vec<u8>),
    Fx { raw: Vec<u8>, plain: Option<u16>, tag_errors: u8, decoded: Option<(Vec<u8>, u8, bool)> },
    Miss(uafsk::Miss),
}

fn packet() -> Vec<u8> {
    let mut frame: Vec<u8> = b"APRS  ".iter().map(|c| c << 1).collect();
    frame.push(0x60);
    frame.extend(b"N0TEST".iter().map(|c| c << 1));
    frame.extend([0x61, 0x03, 0xf0]);
    frame.extend_from_slice(b">typed initializer regression 0123456789");
    frame
}

fn audio(frame: &[u8], fx_errors: Option<usize>) -> Vec<i16> {
    let cfg = TxConfig { rate_hz: RATE_HZ, preamble: 20, postamble: 3, amp: 10_000 };
    let mut pcm = std::vec![0; RATE_HZ as usize / 10];
    if let Some(errors) = fx_errors {
        let mut encoder = uafsk::ufx25::Encoder::new(frame, 16).unwrap();
        for i in 0..errors { encoder.block_mut()[5 + 7 * i] ^= 0x5a; }
        pcm.extend(Modulator::from_bits(encoder.bits(cfg.preamble, cfg.postamble), cfg));
    } else {
        pcm.extend(Modulator::new(frame, cfg));
    }
    pcm.extend([0; RATE_HZ as usize / 10]);
    pcm
}

fn record(event: Found<'_>, out: &mut Vec<PacketEvent>) {
    out.push(match event {
        Found::Frame(frame) => PacketEvent::Frame(frame.to_vec()),
        Found::Fx25(block) => {
            let mut copy = *block;
            PacketEvent::Fx { raw: block.block().to_vec(), plain: block.plain, tag_errors: block.tag_errors(),
                decoded: copy.decode().map(|frame| (frame.frame.to_vec(), frame.corrected, frame.duplicate)) }
        }
        Found::Miss(miss) => PacketEvent::Miss(*miss),
        _ => panic!("non-packet event from AFSK"),
    });
}

fn compare(slot: &mut Decoder, pcm: &[i16], chunk: usize) -> Vec<PacketEvent> {
    let mut direct = Afsk::new(uafsk::fsk::Config::new(RATE_HZ));
    let (mut actual, mut expected) = (Vec::new(), Vec::new());
    assert_eq!(slot.busy(), direct.busy());
    for block in pcm.chunks(chunk) {
        push_afsk(&mut direct, block, &mut |event| record(event, &mut expected));
        slot.push_split_sstv(block, |event| record(event, &mut actual), |_| panic!("packet reached SSTV"));
        assert_eq!(slot.busy(), direct.busy(), "carrier detector changed");
    }
    assert_eq!(actual, expected);
    actual
}

#[test]
fn lazy_and_eager_slots_match_bell202_and_fx25() {
    let frame = packet();
    for errors in [None, Some(0), Some(4)] {
        let pcm = audio(&frame, errors);
        for chunk in [1, 48, 192, 333] {
            for eager in [false, true] {
                let mut slot = if eager { Decoder::Off } else { Decoder::afsk() };
                if eager { slot.set(Claim::None, DecoderKind::Afsk); }
                let events = compare(&mut slot, &pcm, chunk);
                let plain: Vec<_> = events.iter().filter_map(|e| {
                    if let PacketEvent::Frame(bytes) = e { Some(bytes) } else { None }
                }).collect();
                if errors == Some(4) { assert!(plain.is_empty()); }
                else { assert_eq!(plain, [&frame]); }
                let repaired: Vec<_> = events.iter().filter_map(|e| {
                    if let PacketEvent::Fx { decoded, .. } = e { Some(decoded.as_ref().unwrap()) } else { None }
                }).collect();
                if let Some(errors) = errors {
                    assert_eq!(repaired, [&(frame.clone(), errors as u8, errors == 0)]);
                } else { assert!(repaired.is_empty()); }
            }
        }
    }
}

#[test]
fn repeated_mode_changes_clear_partial_packets_and_busy_state() {
    let frame = packet();
    let pcm = audio(&frame, None);
    let mut slot = Decoder::afsk();
    for round in 0..3 {
        let mut busy = false;
        for block in pcm[..pcm.len() / 2].chunks(192) {
            slot.push(block, |_| panic!("half a packet completed"));
            busy |= slot.busy();
        }
        assert!(busy, "fixture must exercise nonempty modem state");
        slot.set(Claim::None, DecoderKind::Off);
        assert!(!slot.busy());
        slot.set(Claim::Sstv, DecoderKind::Off);
        assert_eq!(slot.claim(), Claim::Sstv);
        assert!(!slot.busy());
        slot.set(Claim::None, DecoderKind::Afsk);
        assert_eq!(slot.claim(), Claim::None);
        assert!(!slot.busy());
        for block in pcm[pcm.len() / 2..].chunks(192) {
            slot.push(block, |event| assert!(!matches!(event, Found::Frame(_) | Found::Fx25(_)), "stale packet after reset"));
        }
        slot.set(Claim::None, DecoderKind::Afsk);
        let events = compare(&mut slot, &pcm, 192 + round);
        assert!(events.iter().any(|event| *event == PacketEvent::Frame(frame.clone())));
        slot.set(Claim::None, DecoderKind::Afsk);
    }
}

#[test]
fn independently_initialized_slots_do_not_share_packet_history() {
    let frame = packet();
    let pcm = audio(&frame, Some(4));
    let split = pcm.len() / 2;
    let (mut first, mut second) = (Decoder::afsk(), Decoder::Off);
    for block in pcm[..split].chunks(192) { first.push(block, |_| panic!("partial FX.25 block completed")); }
    second.set(Claim::None, DecoderKind::Afsk);
    let expected = compare(&mut second, &pcm, 192);
    let mut actual = Vec::new();
    for block in pcm[split..].chunks(192) { first.push(block, |event| record(event, &mut actual)); }
    assert_eq!(actual, expected);
    assert!(actual.iter().any(|event| matches!(event, PacketEvent::Fx { decoded: Some((bytes, 4, false)), .. } if bytes == &frame)));
}

#[test]
fn initializer_storage_sizes() {
    use core::mem::size_of;
    assert!(size_of::<Decoder>() <= BUDGET);
    #[cfg(feature = "dv-metadata")]
    {
        assert!(size_of::<AfskSlot>() <= size_of::<Afsk>() + core::mem::align_of::<Afsk>());
        assert!(size_of::<AfskSlot>() < size_of::<usstv::Decoder>());
        std::println!("Afsk={} AfskSlot={} Decoder={} SSTV={} typed_initializer={}",
            size_of::<Afsk>(), size_of::<AfskSlot>(), size_of::<Decoder>(), size_of::<usstv::Decoder>(), size_of::<Afsk>());
    }
    #[cfg(not(feature = "dv-metadata"))]
    std::println!("Afsk={} Decoder={} SSTV={}", size_of::<Afsk>(), size_of::<Decoder>(), size_of::<usstv::Decoder>());
}
