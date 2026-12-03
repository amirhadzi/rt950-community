# C4FM speech development

The offline Fusion DN/V/D2 decoder produces intelligible speech. The operator
confirmed the first reference example by listening. Native handset playback and
live C4FM speech reception are separate checks and remain unverified at this
stage. This work does not add digital transmission.

## Supported input

The optional C4FM payload receiver accepts complete frames after a CRC-valid
FICH. For communication frames with data type 2, it extracts five 49-bit AMBE
units. Each unit represents 20 ms of speech. It checks fixed padding and applies
majority decisions to repetition-protected bits. The voice payload has no
separate CRC; a valid FICH does not prove that every voice bit is correct.

The [host tool](../tools/c4fm-voice/README.md) renders these units to a private
8 kHz mono WAV. Missing units, missing frames and gaps between transmissions
produce silence and reset prediction. Missing units at the end of the final
frame are padded too. Bad padding and nonfinite output are suppressed. An
explicit limiter bounds the PCM output.

V/D1, full-rate Fusion, D-STAR speech, callsign extraction and WIRES-X are not
implemented by this speech path.

## Offline evidence

Two independently published I/Q examples were converted to 24 kHz discriminator
PCM. Their provenance and conversion limits are in the
[metadata verification record](digital-reception-verification.md). These are
published examples; this work does not establish their physical off-air origin
or a known total transmitted-frame count.

| Example | Voice units | Output length | Units silenced for bad padding | Codec-flagged units | Nonfinite units | Limited samples |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First DN example | 420 | 8.4 s | 1 | 0 | 0 | 17 |
| Second DN example | 290 | 5.8 s | 7 | 11 | 0 | 0 |

These measurements use the reviewed host renderer at its default gain of two.
The listening confirmation applies to the first independently extracted
reference WAV, rather than every subsequent rendering or a handset speaker.

A separate floating-point demodulator and payload extractor provided a
crosscheck. The final Rust extractor differs from it by three payload bits in
the first example and thirteen in the second. Neither implementation supplies
independent ground truth for those uncertain bits. The second example also
contains a truncated initial frame, which is discarded rather than treated as a
complete payload.

Received speech, payloads, recordings and automatic transcripts remain private.
Public tests use generated data.

## Codec and checks

The codec derives from the original ISC-licensed mbelib revision
`9a04ed5c78176a9965f3d43f7aa1b1f5330e771f`. Its source notices and upstream patent
notice are retained. The optional [umvoice crate](../overlay/digimodes/umvoice/README.md)
uses fixed caller-owned storage, per-instance random state and bounded output.
The handset variant uses single-precision math and oscillator recurrence to
reduce synthesis work. It needs no heap allocation.

The host renderer has nine passing validation, ordering, timing, concealment
and output-bound tests. A separate ASan/UBSan run exercised the host C bridge
with 20,000 generated valid units plus malformed argument cases. The native
codec's six Rust tests, strict Clippy check and a separate sanitizer run over
12,048 generated units passed. These checks establish software behavior for the
tested cases, not radio sensitivity or real-time performance.

The native codec state occupies 4,136 bytes. A standalone Cortex-M4F link,
including math/runtime support and a small proof entry point, occupied 26,140
bytes of code and 104 bytes of initialized data. Those figures are not the
incremental cost of the final firmware. The complete image still needs its own
flash-placement, static RAM, nested-stack and runtime timing checks.

## Handset work

The [bounded RX audio probe](rx-audio-probe.md) checks whether local DAC and
speaker activity disturb the capture path. Native speech must preserve ADC
capture, keep the microphone-injection pin low, arbitrate tones and playback,
and discard queued speech when the source changes or PTT is pressed.

A known-payload USB test can establish the handset codec, scheduling and speaker
path. It must report test input separately from RF input. It cannot establish
over-the-air reception. The installed metadata firmware and its earlier field
results remain recorded under their original build ID until a verified speech
image is installed and measured.
