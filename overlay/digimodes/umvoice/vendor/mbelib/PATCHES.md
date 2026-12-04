# mbelib subset and changes

Source: [szechyjs/mbelib](https://github.com/szechyjs/mbelib/tree/9a04ed5c78176a9965f3d43f7aa1b1f5330e771f),
revision `9a04ed5c78176a9965f3d43f7aa1b1f5330e771f`, version 1.3.0.
`UPSTREAM.json` records the SHA-256 hashes of the original files. The original
ISC notice is retained in each derived C/table file and `COPYRIGHT`.
`README.upstream.md` retains the original patent notice. This import does not
make a patent-clearance claim. No code from mbelib-neo or a GPL decoder is used.
Trailing spaces and line endings in the retained README are normalized.

Changes by the RT-950 community project, December 2026:

1. Retain only 49-bit AMBE+2 2450 parameter decoding, its codebooks, the 8 kHz
   synthesis window and required synthesis/history functions. Remove unrelated
   codecs, channel FEC, debug printing, file/string output and unused wrappers.
   The copied parameter layout remains 1,164 bytes.
2. Prefix functions with `umvoice_`; make codebooks/window private read-only
   arrays. Preserve their original values.
3. Use single-precision constants, `logf` and `expf`. Fixed unvoiced quality is
   one in both host and ARM builds of this crate; there is no runtime quality
   setting or error-print/abort path. This reduces each unvoiced harmonic from
   three oscillators to one, changing its waveform and the subsequent RNG
   sequence. The separate host reference renderer retains quality three.
4. Replace per-sample synthesis trigonometry with 160-sample oscillator
   recurrence. Original `cosf`/`sinf` initialize phase/step for each oscillator.
   Random-number calls retain their order. Phases still follow upstream's
   accumulation; long-duration precision and target timing need measurement.
5. Replace process-global `rand()` with caller-owned xorshift32 state. Zero
   seeds select `0x6d2b79f5`; the upper 24 bits scale by `2^-24`. The unvoiced
   waveform therefore differs from upstream libc's random sequence. No mutable
   global decoder state or heap allocation is used.
6. Clamp the upper interpolation neighbour to array index 56 in both Sum43
   and c2. At maximum harmonic count, upstream evaluates index 57 even when
   its interpolation weight is zero. A generated repeated-pitch case reproduces
   the out-of-bounds read under UBSan without this guard.
7. Add `bridge.c` and `codec.h`: initialize complete state in place, reject
   non-binary input, validate finite/bounded parameters, mute unsupported tone
   and erasure frames, and clear history on failure. The bridge returns finite
   clipped PCM. Its limits are defensive bounds, not received error-rate
   estimates. A valid parameter vector does not prove an uncorrupted voice unit.
8. Compile only `synthesis.c` with `-O3` to inline oscillator/RNG helpers and
   optimize its sample loops. Parameter decoding and the bridge retain `-Os`.
   No fast-math or timing-limit relaxation is used. Host checks follow the same
   compiler policy; native timing still requires measurement on the handset.
9. Split synthesis into global phase preparation and consecutive whole-harmonic
   ranges. The bridge processes at most four harmonics per step, accumulating
   in its existing PCM scratch buffer. Four progress bytes record the next and
   final harmonics and pending state. Final validation/history commit and output
   conversion occur only on completion; reset and terminal errors cancel partial
   work. The whole-unit API wraps the same stages. This preserves arithmetic,
   random-call and accumulation order while allowing a caller to budget work
   across ADC wakes. It does not relax per-call or cumulative timing limits.
10. Separate bounded advance from PCM publication. Completed float PCM and its
    status remain in the existing state until a playback slot is free. Reuse
    the four progress bytes for working/ready state; no sample buffer is added.
    Rejected units retain silence, and a busy begin cannot replace unpublished
    work. Publication consumes the frame once. Whole-unit and combined-step
    wrappers consume immediately. Reset clears both partial and ready frames.

11. Stop each inverse-DCT coefficient sum at `min(Ji, 6)`. All four HOC setup
    loops explicitly assign zero above coefficient six. Keep the order and
    arithmetic of every retained term, the parameter decoder's `-Os` setting,
    fixed quality one and the existing timing guards. This removes cosine calls
    multiplied by zero without adding tables or state. Differential checks cover
    PCM, status and full parameter history against the unchanged decoder.

12. Give only `synthesis_range` a disjoint writable PCM/RNG contract and
    read-only parameter pointers. The bridge passes separate fields of its
    owned state; other callers must likewise keep PCM, RNG and parameter
    storage disjoint. This lets the compiler retain harmonic amplitudes and
    RNG values across sample iterations. Arithmetic, random-call order,
    phase preparation, quality and timing guards remain unchanged. Differential
    checks compare PCM, status and every state byte after each stage.

13. Evaluate the enhancement quarter power with two square roots only for
    positive normal floats. Classify by copied representation bits, without a
    floating comparison; signed zeros, subnormals, negatives, infinities and
    NaNs retain `powf(x, 0.25f)`. The library therefore still supplies exceptional
    results and side effects. Normal values can round differently from `powf`;
    this change does not promise bit-identical float state or PCM. No fast-math,
    parameter-limit, quality, RNG or timing-guard change is made. The standalone
    quarter-power regression checks exceptional return bits, errno and floating
    flags, plus normal-input rounding against the host library.

14. Replace only the cosine factors at `m == 1` in the Ri transform and `k == 1`
    in the inverse DCT with `1.0f`. Their original angles are exactly positive
    zero: all loop operands are finite and the divisors are positive. Retain
    the surrounding multiply/add order. This removes eight plus `L` cosine
    calls per unit without tables, state, quality or timing-limit changes.
    Retained-library comparisons cover PCM, status and all state bytes after
    each stage, including both whole-unit wrappers.

15. Add optional incremental parameter preparation and enhancement. A typed
    620-byte context shares the existing float PCM workspace before synthesis
    clears it, so the state remains 4,140 bytes. Yield between complete Ri rows,
    IDCT outputs, amplitude outputs and enhancement harmonics. Preserve each
    reduction's order, saved float rounding, predictor commit point and RNG
    order. Synchronous begin and whole-unit APIs drain the same stages for
    compatibility. Reset cancels either preparation or rendered output; busy
    begin and premature publication preserve pending state. The maximum is
    34 preparation plus 14 harmonic advances, without changing timing limits.

The original Rust wrapper, build script and bridge use the crate's ISC licence.
Redistributions must retain the original notices as well as the patch record.
