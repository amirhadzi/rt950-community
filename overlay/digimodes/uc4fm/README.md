# uc4fm

Experimental C4FM/Fusion FICH metadata reception from signed 24 kHz mono FM
discriminator PCM. This crate uses fixed storage, integer arithmetic and no
dependencies. It does not synthesise speech or decode callsigns or text. The
optional `payload` feature extracts complete frames and V/D2 vocoder bits.

```rust
let mut receiver = uc4fm::Receiver::new();
receiver.push(&pcm, |header| {
    // header.raw is the four CRC-checked FICH information bytes.
    // frame_type, data_type, frame_number and frame_total are also available.
});
let counters = receiver.stats();
```

Input must be continuous discriminator samples at 24,000 samples/s. Call
`reset()` after retuning, changing modes or dropping samples. Reset operates in
place, without constructing a large temporary. Speaker audio
processing, de-emphasis and closed squelch can prevent reception. The receiver
does not control the radio or infer whether a particular audio path preserves
C4FM. Both discriminator polarities and wide/narrow signal levels are acquired
from sync. There is no voice codec or transmitter.

## Optional payload extraction

Enable the `payload` Cargo feature and call `receiver.push_frames(&pcm, |frame| ...)`.
`Frame` contains the CRC-checked `header` and 120 bytes of sliced on-air bits in
MSB-first order, including sync and encoded FICH. Only complete 100 ms frames
are emitted. Call `reset()` after a gap or retune, including during a payload.
The FICH CRC does not protect voice or other payload bits.
A newly acquired sync discards an unfinished payload, so a shortened frame
does not hide the next frame. The new frame still requires its own valid FICH.

For a V/D2 communication frame, `frame.vd2_voice(index)` returns units 0 through
4 in chronological order. Each `Voice.bits` is 49 unpacked bytes, each zero or
one, representing 20 ms of vocoder input. It is not PCM. Other frame/data types
and indices return `None`. `corrected` counts disagreeing repetition triplets;
two wrong bits in a triplet remain undetectable. `pad_ok` checks the fixed tail
bit and is not a voice CRC. Neither field establishes intelligibility.

Extraction follows Figures 4-12, 4-28 and 4-32: separate the data channel,
reverse the 26-by-4 bit interleave, remove PN(9,5) whitening, majority-decode the
first 27 triplets, then retain the 22 unprotected voice bits. Whitening restarts
for every unit. No proprietary vocoder or third-party decoder code is included.

All five sync-correlated timing phases retain a complete frame. For V/D2 speech,
the phase with the fewest repetition/padding inconsistencies supplies the
payload; normalised slicing residual breaks ties. Other frame types use that
residual alone. Only the same-sync cohort and a CRC-valid FICH are eligible.
This performs no extra FICH decode. The score has the repetition code's error
limitations and does not establish a valid payload. FICH quality counters refer
to the header's phase; the exported raw bits can come from another payload phase.
This helps with small clock drift after FICH; it is not a continuous timing loop. Units arrive
together after the frame, so a playback consumer must buffer and pace them.
The existing `push` header interface and `Stats` fields are unchanged. With the
feature disabled, no payload buffers, bit processing or phase-selection work
are compiled into the metadata receiver.
Phase scoring walks at most five candidates, each containing five 104-bit units.
It uses no extra frame or unit buffers and runs once per completed frame.

## Optional adaptive receiver

The experimental `adaptive` feature also enables `payload` and `mlse`, and
exports a separate `AdaptiveReceiver`. It does not replace `Receiver` or select
a new firmware receive path. Its input and reset requirements are the same.
`push_frames` emits `Frame`; `push_timed_frames` emits `TimedFrame`, containing
the frame, an `adaptive` path flag and `sync_sample`.

`sync_sample` is a one-based filtered-input sample count. The first observed
sample is 1, the count wraps at `u32::MAX`, and reset returns it to zero. It
includes the receiver filter's timing and is neither UTC nor a calibrated RF
arrival time. Sampling phase is maintained separately from the wrapping count.

The original scalar acquisition has priority across each five-phase cohort.
An alternate path fits three causal symbol taps and DC offset to the last
18 known sync symbols. Four fixed integer dot products replace a matrix solve.
The fit must improve scalar residual by at least half, have a dominant current
tap and pass bounded residual, gain and prediction-range checks. The selected
phase and channel model are fixed for the frame. FICH, payload and decoded
voice are never used to train or choose that model. The 64-symbol integer
trellis emits provisional symbols into the same receiver's frame storage.
Late range errors discard the complete provisional frame.

A conservative 80-sample coalescing interval prevents the broad correlation
peak from replacing its own model with a shifted candidate. Other scalar
phases in the original cohort remain eligible. This interval expires with
observed samples, independently of FEC or frame completion. It is shorter than
the earliest exact overlap of the public sync pattern (18 symbols), including
the relative phase displacement of two cohorts. It is not a claimed minimum
packet length or a guarantee for arbitrary corrupted sync patterns.

Both paths normally retain complete payloads for 99 additional observed samples.
An already recognized nonoverlapping successor can release the old frame sooner.
A new
sync whose sampled interval overlaps the old payload cancels that payload;
admission is processed before publication on the boundary sample. This also
prevents a truncated scalar predecessor's FEC result from labelling its
successor's payload. Clean scalar frame bytes, metadata and counters are
preserved by the differential tests; callback latency and end-of-input behavior
intentionally differ. Empty calls do not advance time, and there is no implicit
EOF flush. Reset discards partial and complete held frames. Header callbacks
can arrive earlier and do not establish that a complete payload will follow.

On the adaptive path, `Frame.raw` starts with the canonical known sync bytes;
the FICH and payload bytes are actual sequence decisions. `Header.sync_errors`
counts fitted sync residuals exceeding one current-tap level unit, rather than
the scalar path's sliced sync disagreements. FICH CRC and payload integrity
limits remain unchanged. This receiver does not add a voice CRC.

Tests recover exact synthetic RRC payloads through two original three-tap echo
channels at nominal timing, across both polarities and all five sample phases.
Clock-drift experiments expose final-payload-bit errors even when FICH passes.
Also, a scalar-qualified phase can fail FICH on a distorted channel; scalar
priority does not promise a second adaptive attempt after that failure. These
are acquisition limits, not evidence that a received payload is error-free.

The receiver uses a shared 100-sample search history and mutually exclusive
scalar or adaptive capture storage, with a compile-time 2,016-byte size limit.
There is no allocation or self-reference. One cohort decision can perform five
fits and build a 64-entry model, so whole-receiver target stack, placement and
cycle measurements are required before firmware selection. Host replay of USB
audio cannot establish native ADC performance or handset speech.

The adaptive feature requires the project's pinned nightly compiler. A few
sample-processing helpers use `#[optimize(speed)]` to remove measured ARM loop
and iterator overhead while the rest of the crate keeps the firmware's size
optimization. Final linked stack, flash and cycle checks still apply.

Run the synthetic receiver tests with `cargo test --features adaptive` in the
standalone crate copy. They include clean scalar differential checks, shortened
frames and cross-path successors, the earliest exact overlapping sync, CRC and
range rejection, real-sample commitment boundaries, reset, chunking and wrapping
timestamps. Recorded inputs and their analysis artifacts are not distributed.

## Protocol and implementation

The implementation was written from Yaesu's [Amateur Radio Digital Standards,
revision 1.02](https://www.yaesu.com/Files/DFDF4D53-1B78-7375-E6C7A6E4B192BE13/Yaesu_Amateur%20Radio%20Digital%20Specs_1V02_EN-GB.pdf):

- Table 3-1: 4,800 symbols/s; dibits 00/01/10/11 map to +1/+3/-1/-3.
- Section 4.2.1: sync `D471C9634D`, the 200-bit FICH and Table 4-1 fields.
- Section 4.5.1 and Figure 4-26: CRC-16, four extended Golay words,
  convolutional coding with four zero tail bits, then interleaving.
- Appendix A: the extended Golay generator matrix.
- Appendix B: the two convolutional generator polynomials and their order.

Figure 4-26 specifies 20 rows of five dibits and the on-air order
S00/S05/S10/S15/...; dibit adjacency is preserved. The nearby prose says
"depth N = 10", which does not account for 100 dibits. This implementation
follows the diagram. The CRC uses polynomial 0x1021, initial zero and final
inversion. Bytes and convolution output pairs are handled most significant
bit first. The raw reserved FICH bit is retained; it is not interpreted.

Reception uses a 31-tap root-raised-cosine filter with roll-off 0.2 and five
sample-phase hypotheses. Each hypothesis estimates DC offset, scale and
polarity using the 20-symbol sync. A correlation check and at most two sliced
sync errors are required. Scale remains fixed over the following FICH, and
timing is reacquired on each frame. Fast fading or larger clock errors may
require a future tracking loop; reception on physical equipment is unverified.

A 16-state soft Viterbi decoder is followed by bounded-distance Golay
correction and CRC verification. Only CRC-valid metadata reaches the caller.
Golay corrects at most three errors per word, searching at most 12 single,
66 double and 220 triple data-error patterns. Its parity matrix is 24 bytes;
there is no 4096-entry codeword table. Error correction cannot guarantee
rejection of every arbitrary corruption; CRC is the final integrity check.

## Resource bounds

The optional `mlse` feature exposes a standalone channel sequence detector.
It is not connected to `Receiver` or the radio receive path. The caller supplies
64 complete Q12 channel predictions and the last two known symbol indices;
there is no built-in measured channel, synchronization search or training.
`quantize_ratio` provides integer nearest-even normalization, checking the
original ratio against the accepted range of -16 through +16 before rounding.
`quantize_ratio_wide` accepts an i64 numerator for fitted offset subtraction.
It checks the range before Q12 scaling, including `i64::MIN`, using only u64
division and preserving the original helper's signed nearest-even behavior.

The detector retains 64 packed predecessor columns and two 16-element u32
metric arrays, using 384 bytes plus a model reference and progress fields.
The separately owned prediction table is 128 bytes. The host decoder layout is
at most 400 bytes; finishing uses a 63-byte local tail buffer. These figures
exclude acquisition, sample filters, FICH decoding and packet output storage.
They are not a whole-receiver memory or target-stack estimate.

`OwnedDecoder` stores the 128-byte model and shared 388-byte trellis in 516 bytes,
without a self-reference. Its constant `new()` is inactive with zero predictions.
The typed inactive state is entirely zero, allowing direct construction without
a nonzero ROM template. Reset initializes all costs before decoding can run, and
each symbol replaces every next-metric entry before reading those entries.
`begin(&model, initial_state)` copies the model into final storage and starts a
frame. It refuses model replacement during an active frame without changing
state. Finish or call `cancel()` before replacing the model. `reset(initial_state)`
discards prior work and restarts the retained model. Both wrappers use exactly
the same trellis, error handling, tie order and observed-tail flushing. Large
receiver/enum constructors still need target stack inspection before integration;
these primitive storage bounds do not prove that surrounding transitions fit.

Each observation evaluates at most 64 transitions using a signed wide square
shifted right by three. For the full signed-i16 prediction range, the largest
branch cost is 1,207,959,552; normalized costs are at most twice this and a new
candidate at most three times it (3,623,878,656), below the u32 sentinel. Metric
comparison is unsigned, unreachable paths are skipped, and costs are normalized
after every symbol. Ties select the first predecessor/state index.

After 64 observations, each additional call emits one provisional symbol.
Finishing traces only the observed tail, adding no future samples. Bounded
traceback does not guarantee the same decisions as unlimited traceback under
arbitrary noise. An input error invalidates the whole frame, including earlier
provisional output; callers must buffer it until completion and then apply
their frame integrity checks. Reset, errors and finish cannot reuse old output.
Public synthetic tests compare each emitted noisy decision against the complete
path available at that moment, and cover extreme arithmetic, signed rounding,
short tails, history wrapping and cancellation. Run them with
`cargo test --features mlse,payload` in the standalone crate copy described below.
No native timing or reception claim follows from these tests.

Without `payload`, `Receiver` occupies 1,384 bytes on the tested x86_64 host.
With `payload`, it occupies 2,072 bytes. Tests limit these configurations to
2 KiB and 2,304 bytes respectively; compile-time assertions also check target layout. A constant idle
receiver is zero-initialized so it can reside in BSS. All histories, candidates and FEC work
buffers are members of the receiver. There is no allocation or recursion.
The four lookup tables used while processing samples are named statics, totalling
138 bytes, so the firmware linker can place them in fast flash. Its interrupt
placement audit remains the check that those tables are in the intended region.

The metadata path runs 31 FIR taps, at most 20 sync-correlation terms, and at
most one 16-state Viterbi column. After the 100 columns, one sample performs a
100-step traceback and the next four process one Golay word each. The final
sample checks CRC and fields. Candidate queues contain at most five timing
hypotheses. No call processes an unbounded retry loop. `push` work is linear
in the supplied chunk length. One candidate takes about 5 ms after the FICH;
trying all five pending phase candidates can take about 23 ms.
Target-cycle measurements remain necessary before enabling this in the audio
interrupt. Host timings are not a target CPU budget claim.

## Verification

Tests use synthetic signals only. Their encoder uses polynomial division for
Golay and CRC, and a Boolean shift register for convolutional coding. It does
not call production encoder/decoder helpers. Checks cover:

- Published sync, Golay generator rows and convolutional impulse response.
- A frozen complete FICH vector independently calculated with the Appendix A
  matrix and Python's CRC implementation. It is a synthetic reference, not a
  published Yaesu complete-frame vector or an RF capture.
- All 4,096 Golay information words, every error pattern of weight one through
  three on a reference word, and rejection of every weight-four pattern.
- CRC-invalid but otherwise correctly coded frames, symbol errors, Golay
  correction, uncorrectable words and subsequent reacquisition.
- Floating-point transmit RRC with roll-off 0.2, fractional timing offsets,
  both polarities, DC/gain changes, added noise and 250 ppm clock offsets.
- Consecutive header/communication/terminator frames; chunk sizes down to one
  sample; silence, ten seconds of deterministic full-scale noise, truncation
  and reset; receiver size and bounded candidate work.
- With `payload`: all 49 vocoder bit positions, all 81 single-bit errors in
  repetition-protected bits, unprotected-tail and double-error limitations,
  rejection of nonvoice modes, complete-frame payload recovery, all five voice
  units in order, CRC-invalid FICH, truncation and retune during payload,
  reacquisition when a new sync interrupts a shortened predecessor, phase
  selection across fractional timing and clock drift, and the exact limits of
  repetition/padding-based phase scoring.

For a standalone test outside the firmware workspace, copy this directory to
a temporary directory with no parent Cargo workspace and run `cargo test`.
The firmware integration owns workspace membership and target build flags.
Passing these tests establishes the synthetic codec and demodulation checks;
it does not establish live C4FM reception or intelligible digital voice.
