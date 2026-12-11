# udstar

An experimental receive-only D-STAR header and slow-data modem. It accepts demodulated mono PCM at 24 kHz. Initial radio headers are emitted only after convolutional decoding and CRC validation. The optional `data` feature supplies the aligned six-byte blocks used by callsign, message and GPS assemblers. It does not decode speech, transmit, or handle wideband DD.

```rust
use udstar::{AudioPath, Receiver};

// Use constant/static initialization on the handset; this object needs several KiB.
const INITIAL: Receiver = Receiver::with_audio_path(AudioPath::Radtel);
let mut receiver = INITIAL;
receiver.push(&[0i16; 192], |header| {
    let _ = header.source; // Sanitize received bytes before displaying them.
});
```

`Receiver::new()` selects `AudioPath::Discriminator`, a five-sample moving average for an approximately flat discriminator source. `AudioPath::Radtel` adds a bounded integer decision-feedback equalizer for the provisional handset audio-path model. Selecting the wrong path can prevent decoding. The Radtel idle state is zero-initialized for BSS; its nonzero coefficients are shared constants. `reset()` works in place and must be called after retuning, a source/rate change, or missing samples.

With `data`, use `push_events()` for `Header`, `Block`, `Gap` and `End`. Blocks are held until the following sync or aligned last-frame marker validates their placement, adding up to 420 ms of latency. Late acquisition requires two correctly spaced syncs. All blocks, including padding and reserved types, are delivered so assemblers can detect intervening data. A first missing sync emits `Gap` immediately; two misses end reception. `Gap` and `End` must clear partial assemblies and station association. A completed display snapshot may remain visible. A last marker found inside voice bits is ignored, and an unconfirmed late acquisition cannot release data at termination.

Slow-data blocks have no general error protection. Callers must validate repeated headers, NMEA checksums and D-PRS CRCs and reject incomplete sequences; plain message text has no CRC. `Header::from_bytes()` checks a reassembled 41-byte radio header. `BitReceiver::push_soft()` exposes the independent 4,800-symbol/s framing/FEC stage. Positive samples mean one, negative mean zero, and zero is an erasure. `corrected_bits` counts disagreements with the selected code path, not a measured BER.

## Model and limits

The handset compensation starts from three feed-forward and 24 feedback taps derived from generated random bits. Its model contains Gaussian BT=0.5 modulation, 110/110/975 Hz high-pass sections, a 1450 Hz low-pass section, ADC quantization and the project's 48-to-24 kHz decimator. These are provisional audio-path estimates, not a verified D-STAR transfer function. The firmware uses a streaming envelope estimate, bounded decision-directed adaptation and phase-quality tracking. Learning begins only after a preamble/sync candidate or slow-data sync; returning to idle restores the seed taps, preventing noise between calls from training the next reception. It cannot reconstruct clipped audio.

`tools/train_equalizer.py` reproduces the Q12 seed coefficients with Python, NumPy and SciPy. It reads no recordings and does not import receiver code. Test fixtures independently construct headers, scrambling, slow data and a floating-point channel model in Rust, with different bits and noise from training.

The tests check complete CRC-valid headers and all 50 slow-data blocks through 11 modeled cases: both polarities, five starting phases, clock offsets up to +/-200 ppm, 125/500/1000 ADC-count peak-to-peak levels, noise including eight counts RMS at the lowest level, and selected filter-corner changes of -20%/+25%. Other tests cover CRC rejection, truncation, all single coded-bit errors, late entry, lost sync, reset, marker alignment, arbitrary chunking, full-scale input, silence and a minute of noise. Persistent-receiver tests alternate calls at different levels and polarities after four seconds of noise up to full-scale PCM, without resetting the receiver. Passing these deterministic cases does not establish sensitivity, performance on every channel variation, or live handset interoperability. An independent D-STAR RF test is still required.

All production storage is fixed. There are no dependencies, allocations, floating-point operations or unsafe blocks. The receiver has an 8 KiB compile-time size ceiling within the firmware's 13 KiB shared decoder slot. Viterbi's packed survivor buffer is 165 bytes. The integrated firmware still needs stack, flash and MCU timing checks. Host timings do not establish the 8 ms handset processing deadline.

Run `cargo test -p udstar --features data --lib --tests` in a prepared firmware workspace, or copy this crate into an isolated Cargo workspace. The header-only API remains available without `data`.

## Protocol and provenance

Written from the JARL specifications:

- [D-STAR System](https://www.jarl.com/d-star/shogen.pdf): framing, scrambling, convolutional coding and interleaving.
- [Digitalization Technology Standard for Amateur Radio, English](https://www.aprs-is.net/downloads/dstar/STD6_0_E.pdf): section 4.1.2, chapter 6 and appendices for DV slow data, mini-headers, last-frame placement, wire order and checks.

No third-party decoder, vocoder, captured traffic, firmware dump or GPL implementation was copied. The code uses this repository's PolyForm Noncommercial license. Test messages and callsigns are generated demonstration data, not received traffic.
