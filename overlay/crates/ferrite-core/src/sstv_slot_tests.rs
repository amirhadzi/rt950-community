//! Compare the slot with the unchanged direct SSTV receiver, including pixels.

use super::*;
use crate::msg::DecoderKind;
use std::vec::Vec;

#[derive(Debug, PartialEq)]
enum Event {
    Start(u8),
    Line(u16, [u16; usstv::mode::WIDTH]),
    End(bool),
}

fn record(event: Found<'_>, out: &mut Vec<Event>) {
    out.push(match event {
        Found::SstvStart(vis) => Event::Start(vis),
        Found::SstvLine(y, pixels) => Event::Line(y, *pixels),
        Found::SstvEnd(whole) => Event::End(whole),
        _ => panic!("non-picture event from SSTV"),
    });
}

struct Card;
impl usstv::Picture for Card {
    fn rgb(&mut self, x: usize, y: usize) -> (u8, u8, u8) {
        ((x * 255 / usstv::mode::WIDTH) as u8, y as u8, (x ^ y) as u8)
    }
}

fn audio(mode: &'static usstv::Mode, seconds: Option<usize>) -> Vec<i16> {
    let mut encoder = usstv::Encoder::new(mode, RATE_HZ, 8000);
    let mut pcm = std::vec![0; RATE_HZ as usize / 2];
    while let Some(sample) = encoder.next(&mut Card) {
        pcm.push(sample);
        if seconds.is_some_and(|seconds| pcm.len() >= seconds * RATE_HZ as usize) { break; }
    }
    if seconds.is_none() { pcm.extend([0; RATE_HZ as usize / 2]); }
    pcm
}

fn feed_slot(slot: &mut Decoder, pcm: &[i16], output: &mut Vec<Event>, split: bool) {
    for block in pcm.chunks(192) {
        if split {
            slot.push_split_sstv(block, |_| panic!("SSTV reached packet callback"), |e| record(e, output));
        } else {
            slot.push(block, |e| record(e, output));
        }
    }
}

fn feed_direct(direct: &mut usstv::Decoder, pcm: &[i16], output: &mut Vec<Event>) {
    for block in pcm.chunks(333) {
        push_sstv(direct, block, &mut |e| record(e, output));
    }
}

#[test]
fn lazy_and_eager_initializers_preserve_every_pixel_and_complete_image() {
    let mode = &usstv::mode::ROBOT36;
    let pcm = audio(mode, None);
    let mut direct = usstv::Decoder::new(RATE_HZ);
    let mut expected = Vec::new();
    feed_direct(&mut direct, &pcm, &mut expected);
    assert_eq!(expected.first(), Some(&Event::Start(mode.vis)));
    assert_eq!(expected.last(), Some(&Event::End(true)));
    assert_eq!(expected.iter().filter(|e| matches!(e, Event::Line(..))).count(), mode.lines as usize);
    for eager in [false, true] {
        let mut slot = if eager { Decoder::Off } else { Decoder::sstv() };
        if eager { slot.set(Claim::Sstv, DecoderKind::Off); }
        assert_eq!(slot.claim(), Claim::Sstv);
        let mut actual = Vec::new();
        feed_slot(&mut slot, &pcm, &mut actual, eager);
        assert_eq!(actual, expected);
    }
}

#[test]
fn forced_modes_stop_and_transitions_discard_previous_images() {
    let mut slot = Decoder::sstv();
    for mode in usstv::MODES {
        let pcm = audio(mode, Some(4));
        // Force must initialize a lazy slot as well as an eagerly selected one.
        let mut direct = usstv::Decoder::new(RATE_HZ);
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        slot.sstv_force(mode.vis, |e| record(e, &mut actual));
        direct.force(mode, &mut SstvOut(&mut |e| record(e, &mut expected)));
        feed_slot(&mut slot, &pcm, &mut actual, true);
        feed_direct(&mut direct, &pcm, &mut expected);
        assert_eq!(actual, expected);
        assert!(actual.iter().any(|e| matches!(e, Event::Line(..))));
        slot.sstv_force(0, |e| record(e, &mut actual));
        direct.stop(&mut SstvOut(&mut |e| record(e, &mut expected)));
        assert_eq!(actual, expected);
        assert_eq!(actual.last(), Some(&Event::End(false)));
        slot.set(Claim::None, DecoderKind::Afsk);
        slot.sstv_force(mode.vis, |_| panic!("non-SSTV force emitted"));
        slot.set(Claim::Sstv, DecoderKind::Off);
        let mut reset = Vec::new();
        slot.sstv_force(0, |e| record(e, &mut reset));
        assert!(reset.is_empty(), "previous image survived a slot change");
    }
}

#[test]
fn independently_initialized_slots_preserve_partial_images() {
    let mode = &usstv::mode::ROBOT36;
    let pcm = audio(mode, Some(5));
    let split = pcm.len() / 2;
    let (mut first, mut second) = (Decoder::sstv(), Decoder::Off);
    let (mut actual, mut other, mut expected) = (Vec::new(), Vec::new(), Vec::new());
    feed_slot(&mut first, &pcm[..split], &mut actual, false);
    assert!(actual.iter().any(|e| matches!(e, Event::Line(..))));
    second.set(Claim::Sstv, DecoderKind::Off);
    feed_slot(&mut second, &pcm, &mut other, true);
    feed_slot(&mut first, &pcm[split..], &mut actual, false);
    feed_direct(&mut usstv::Decoder::new(RATE_HZ), &pcm, &mut expected);
    assert_eq!(actual, expected);
    assert_eq!(other, expected);
}

#[test]
fn initializer_storage_sizes() {
    use core::mem::{align_of, size_of};
    assert!(size_of::<Decoder>() <= BUDGET);
    #[cfg(feature = "dv-metadata")]
    {
        assert!(size_of::<SstvSlot>() <= size_of::<usstv::Decoder>() + align_of::<usstv::Decoder>());
        assert!(size_of::<usstv::Decoder>() < size_of::<Decoder>());
        std::println!("SSTV={} SstvSlot={} Decoder={} typed_initializer={}",
            size_of::<usstv::Decoder>(), size_of::<SstvSlot>(), size_of::<Decoder>(), size_of::<usstv::Decoder>());
    }
    #[cfg(not(feature = "dv-metadata"))]
    { let _ = align_of::<usstv::Decoder>();
      std::println!("SSTV={} Decoder={}", size_of::<usstv::Decoder>(), size_of::<Decoder>()); }
}
