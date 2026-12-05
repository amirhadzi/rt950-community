# udstar

An experimental D-STAR radio-header receiver. It accepts demodulated mono PCM at 24 kHz and emits routing and callsign fields only after the radio header passes its CRC. It does not decode speech or slow-data messages, transmit, or handle wideband D-STAR DD.

```rust
use udstar::Receiver;

// Prefer constant/static initialization in embedded code. Constructing this value as a local
// temporary needs several KiB of stack. reset() operates in place after a source change.
const INITIAL: Receiver = Receiver::new();
let mut receiver = INITIAL;
receiver.push(&[0i16; 192], |header| {
    // Space-padded byte arrays: flags, rpt2, rpt1, destination, source and suffix.
    // Sanitize non-printable bytes before displaying any received field.
    let _ = header.source;
});
assert_eq!(receiver.stats().headers, 0);
```

`Receiver::new()` is const. `reset()` discards unfinished reception and resets counters without a large temporary. Call it on a retune, receiver-source change or audio gap. `push()` accepts arbitrary chunk sizes. The callback receives a `Copy` header. `Stats::headers` counts callback events; `syncs` and `crc_fail` count candidates across the five timing phases. `corrected_bits` is the number of hard-bit disagreements with the selected convolutional-code path, not a measured bit-error rate.

`BitReceiver::push_soft()` exposes the independent framing/FEC stage at 4,800 samples/s, one soft bit per symbol. Positive values mean one, negative values mean zero, and zero is an erasure. Confidence clips at 127. Either polarity is accepted. Two fixed candidate buffers permit an early false sync followed closely by the real sync. Valid CRC cancels the other candidates and phases before they repeat successful FEC work. Invalid candidates leave other candidates running.

## Scope and validation

The audio front end is intentionally small: five fixed symbol phases and a five-sample moving average. It needs reasonably flat discriminator audio. The radio's normal listening audio may be high-pass filtered, de-emphasized, compressed or clipped. No test here establishes that the handset's analog path is suitable for D-STAR. There is no carrier-frequency estimator, adaptive equalizer or long-term symbol-clock tracking.

Tests independently construct headers, then exercise inversion, every individual coded-bit error, weak soft decisions, erasures, incorrect CRC, truncation, overlapping sync candidates, reset/reacquisition and repeated transmissions. Synthetic Gaussian-shaped PCM tests cover timing offsets, chunk boundaries, gain/DC/noise combinations and +/-200 ppm sample-rate offsets. Noise/DC and a deliberately wrong sample rate must not emit headers. These are deterministic synthetic tests, not receiver sensitivity measurements or evidence of on-air interoperability. A recording of a known D-STAR transmission remains necessary before enabling a hardware claim.

All production storage is fixed; there are no dependencies, allocations, floating-point operations or unsafe blocks. The receiver has a compile-time 8 KiB size ceiling, within the firmware's existing 13 KiB shared decoder slot. The packed Viterbi survivor buffer is 165 bytes. Firmware integration still needs its normal stack and code-size checks, plus worst-case processing measurement on the MCU. A constant idle receiver is zero-initialized so it can reside in BSS. Do not call `Default::default()` or construct a large local `Receiver` in a small embedded task stack.

Run `cargo test -p udstar` after adding the crate to a prepared firmware workspace. It can also be copied into a separate temporary Cargo workspace with no other crates. `cargo run --release -p udstar --example profile` measures 192-sample pushes on the host, including candidate-completing calls. Host timings are not Cortex-M4 deadlines.

An isolated build on 2026-12-03 measured 6,840 bytes for `Receiver`, 1,360 for `BitReceiver`, and 42 for `Header` on the host. The Cortex-M4 build with `opt-level=z` contained 1,749 bytes of library text plus 304 bytes for an instantiated audio callback probe. These are unlinked objects, not an integrated firmware size. Emitted stack frames were 320 bytes for `push_soft` and 104 for the probe's instantiated audio `push`; caller/runtime stack still matters. Runtime `Default` construction used a large stack frame and must not be used in a small firmware task.

The host timing probe's deliberately overlapping invalid candidates exercised ten FEC passes in one 192-sample call. This is the finite worst-case candidate count: ten buffers exist and a buffer cannot complete another 660-bit header within the same 38.4-symbol block. It means up to 13,200 four-state trellis updates per block, plus traceback and audio work. A valid first candidate cancels the others. Host median/p99 for the ten-pass case were 50.9/67.8 microseconds, with an observed 103.8-microsecond maximum over 2,000 such calls. This does not establish the handset's 8 ms processing deadline; measure MCU execution before enabling it there.

## Protocol and provenance

The implementation was written from JARL's public specifications:

- [D-STAR System](https://www.jarl.com/d-star/shogen.pdf), sections 2.1.1 and 2.1.2 for fields and framing, AP1 for scrambling, AP2 for convolutional coding, and AP3 for interleaving.
- [Digitalization Technology Standard for Amateur Radio, English](https://www.jarl.org/English/7_dstar/STD6_0_E.pdf), section 4.1 and appendices for wire order and header checks.

The decoder uses an independently written four-state Viterbi algorithm and CRC routine. The test encoder uses polynomial parity masks, a literal register array and row/column traversal instead of the decoder's state transitions, packed scrambler and index formula. Short expected bit sequences were obtained by manually stepping the published diagrams; they are not manufacturer conformance vectors. A shared misunderstanding of the specification remains possible until independent reception is checked.

No third-party decoder, vocoder, generated implementation table, recording, firmware dump or GPL source was copied. The crate uses this repository's PolyForm Noncommercial license. The public tests contain only generated demonstration data.
