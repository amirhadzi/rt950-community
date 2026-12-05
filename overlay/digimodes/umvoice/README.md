# umvoice

Optional, experimental AMBE+2 2450 speech synthesis for C4FM V/D2 units.
The default build has no C compiler dependency and includes no codec. Enable
the `codec` feature to build the retained ISC-licensed mbelib subset. It uses
fixed storage, no allocator and no global decoder or random state.

Firmware distributions using this crate and the ARM maths/runtime libraries
also retain the [optional C4FM component notices](../../../notices/C4FM-NATIVE.md).

This crate accepts 49 unpacked bits, not discriminator audio or complete
radio frames. Demodulation, FICH checking, V/D2 deinterleaving/repetition
correction, quality gating, buffering and DAC playback belong to the caller.
There is no voice CRC. Successful synthesis does not prove correct reception.
VW, V/D1, D-STAR, tone synthesis and transmission are not implemented here.

## API

```rust
# #[cfg(feature = "codec")]
# fn example(slot: &mut core::mem::MaybeUninit<umvoice::State>,
#            bits: &[u8; 49], pcm: &mut [i16; 160]) {
let voice = umvoice::State::init_in_place(slot, 1);
let status = voice.decode_pcm(bits, pcm);
voice.reset(1);
# let _ = status;
# }
```

Allocate the caller-owned `MaybeUninit<State>` in the final persistent decoder
slot. `init_in_place` and `reset` initialize it directly; neither constructs a
4 KiB temporary. Each instance has a separate pseudo-random sequence. Equal
seeds and inputs give repeatable results within the same build/math library.
Different library/compiler implementations can round differently.

Each call produces 160 samples at 8,000 Hz (20 ms). `decode` writes normalized
float PCM using the explicit scale `raw_mbelib * 7 / 32768`, clipped to
`+/-32760/32768`; `decode_pcm` writes the corresponding signed 16-bit values,
truncated toward zero. Both fill the output on every path. Non-binary input,
erasure frames, unsupported tones and numerical faults produce silence and
clear parameter history. The return status distinguishes those cases. The
caller should call `reset(seed)` after a discontinuity or a new transmission.

`begin(bits)` prepares parameters, enhancement and
global phases, returning `Result<(), DecodeStatus>`. It publishes no PCM.
`advance()` processes at most four whole harmonics without borrowing a playback
slot. `None` means work remains. `Some(status)` retains a complete frame in the
existing float scratch buffer; repeated advances return that status unchanged.
The final advance validates samples and commits enhanced history. A unit needs
at most 14 advances. When a playback slot becomes free, `publish_pcm(out)`
scales and copies all 160 samples once, then returns the codec to idle.

Time-limited callers can instead use `begin_staged(bits)`. It validates the
input and prior state and extracts parameter indices. `advance()` then performs
bounded preparation before the existing harmonic work. The 620-byte typed
preparation context shares the existing 640-byte float PCM workspace; the two
have disjoint lifetimes. No complete output exists while preparation is active.
Synthesis clears that workspace before writing samples.

| Preparation stage | Maximum work per advance |
|---|---|
| Ri transform | Two rows, 14 cosine calls |
| Inverse DCT | Eight outputs, 40 cosine calls |
| Interpolation | Ordered reductions of at most 56 entries, one logarithm |
| Amplitudes | Eight exponentials |
| Enhancement energy | Eight harmonics, eight cosine calls |
| Enhancement weighting | Eight harmonics, eight cosine/quarter-power evaluations |
| Enhancement finish | Two ordered 56-entry loops, validation and global phase setup |

For harmonic count `L`, preparation uses `6 + 4 * ceil(L / 8)` advances,
at most 34. Synthesis adds at most 14, so `MAX_STAGED_ADVANCES` is 48.
These operation limits are not a microsecond guarantee: exceptional quarter
powers still use `powf`, and the target library, interrupts and memory timing
matter. Budget every call and cumulative work. One stage per ADC wake is not
enough to sustain speech. A staged start can report a numerical error later,
through `advance`; it still publishes only one complete frame or silence.

A rejected `begin` clears codec history and retains a silent frame with its
error status, preserving that unit's 20 ms duration. A failed advance does the
same. Calling `begin` while work or output is pending returns `NumericalFault`
without replacing the earlier frame. Premature or duplicate publication writes
silence and returns `NumericalFault`; premature publication leaves work intact.
An idle advance retains a silent `NumericalFault` frame. `reset(seed)` cancels
partial work and unpublished output, and resets the random sequence.

`step_pcm(out)` combines advance and publication: `None` leaves the output
untouched; a terminal result writes it immediately. It also publishes a rejected
begin's silent frame. Calling it while idle, after completion or after reset
returns `NumericalFault` and silence. The whole-unit APIs consume their result
immediately too. A caller must not start a second frame until publication or reset.

The whole-unit APIs wrap these same stages. Native callers must budget both
each stage and cumulative work per ADC wake, including `begin`, final validation
and publication. One four-harmonic step per 8 ms wake cannot sustain 50 units per second;
the caller may run several bounded stages within its unchanged time limits.

## Building

There are no Rust dependencies, including build dependencies. `build.rs`
invokes GNU-style C/archive tools only when `codec` is enabled:

| Variable | Purpose |
|---|---|
| `UMVOICE_CC` | Host `cc`, or `arm-none-eabi-gcc` for the radio |
| `UMVOICE_AR` | Host `ar`, or `arm-none-eabi-ar` |
| `UMVOICE_C_INCLUDE_DIR` | Optional C/newlib include directory |
| `UMVOICE_MATH_DIR` | Optional native library directory containing hard-float `libm.a` |

The radio target is `thumbv7em-none-eabihf`, Cortex-M4, FPv4-SP-D16 with the
hard-float ABI. Host verification uses Linux GCC; use WSL on Windows. Feature-off
builds do not inspect or invoke a C compiler. The C sources use function/data
sections and stack-usage output, without fast-math. Only `synthesis.c` uses
`-O3`; parameter decoding and the bridge use `-Os`. Host tests and the radio
use this same policy.

Unvoiced synthesis uses one oscillator per harmonic, a fixed compile-time
choice in this crate on both targets. This changes the unvoiced waveform and
RNG sequence compared with quality three. It reduces work in the sample loops
without changing the 49-bit input, 160-sample output or decoder status rules.
The separate `tools/c4fm-voice` reference renderer retains quality three.

Host builds link the system math library. Native builds always link the codec
archive. When `UMVOICE_MATH_DIR` is supplied, they also request static `m`.
The final firmware owns math/runtime integration and section placement. The
tested native archive requires `cosf`, `expf`, `logf`, `powf`, `sinf` and `memset`.
The tested newlib math library additionally requires its errno/runtime support;
linking only `libm.a` is insufficient. No global errno shim is supplied here.
Do not assume that `-fno-math-errno` removes dependencies inside prebuilt newlib.

## Bounds and checks

Rust and C assert `State` size 4,140 bytes and alignment four. This includes
three 1,164-byte parameter records, four bytes of RNG state and a 640-byte
scratch buffer, plus four bytes tracking work, ready state and retained status. Each harmonic's
oscillators stay local; no extra sample buffer is allocated. There are no
allocations or data-dependent retries. Parameter
and synthesis loops have fixed maximum dimensions, with at most 56 harmonics,
160 samples per unit and one unvoiced oscillator per harmonic.

With GCC 10.3.1 for Cortex-M4F, the preparation prototype's synthesis object
contains 5,256 bytes of text and read-only data, the bridge 1,266 and the
parameter object 14,268. Together these are 836 bytes larger than the preceding
synchronous-preparation objects, before removal of unused functions. These object sizes
do not establish the complete firmware's flash budget; unused entry points
can be removed at link time. The crate archive has no mutable global state.

Compiler stack reports give 72 bytes for `umvoice_begin_staged`, 24 for its
parameter setup, and 80 each for parameter and enhancement steps. The legacy
C parameter wrapper allocates its own context and uses 640 bytes; the native
staged path does not call it. The global phase initializer uses 56 bytes. `umvoice_step_pcm`
uses 16 bytes, `umvoice_advance` 32, `umvoice_publish_pcm` 24 and the harmonic range 120.
The oscillator initializer is inlined. Math callees, the Rust caller and interrupt
preemption are additional. These are not a complete stack or CPU guarantee.
The firmware must measure sustained state, worst-case decode time, interrupt
headroom and buffer overruns before enabling speaker playback. Upstream phase
accumulation remains; long calls can increase numerical phase error.

Host tests cover in-place initialization, independent concurrent instances,
reset, invalid-bit/tone/erasure handling, PCM scaling, all pitch codes and
generated corruption. The standalone `tests/safety.c` passes ASan/UBSan and
float-cast-overflow checks over 12,048 generated units, invalid-state/input
cases and 36 direct synthesis cases covering minimum/maximum harmonic counts
and every voiced/unvoiced transition. Staged tests also cover cancellation at
every step, idle/double completion, rejected replacement, corrupted progress,
non-finite accumulation, retained ready status and publication under backpressure.
It uses no received speech. Example
commands outside a parent workspace:

```sh
cargo test --features codec
flags="-std=c11 -g -fsanitize=address,undefined,float-cast-overflow -fno-omit-frame-pointer -fno-math-errno -fno-strict-aliasing -Ivendor/mbelib"
gcc $flags -Os -c vendor/mbelib/ambe2450.c -o ambe2450.o
gcc $flags -Os -c vendor/mbelib/bridge.c -o bridge.o
gcc $flags -O3 -c vendor/mbelib/synthesis.c -o synthesis.o
gcc $flags -O1 tests/safety.c ambe2450.o bridge.o synthesis.o -lm -o safety-test
./safety-test
gcc $flags -O3 tests/quarter_power.c -lm -o quarter-power-test
./quarter-power-test
```

The enhancement quarter power uses two square roots for positive normal
floats. Other inputs retain `powf`, including subnormals that could depend on
target flush-to-zero settings. The helper is inlined as integer classification
and two hardware square roots on Cortex-M4F; its enhancement caller retains
an 80-byte local frame in its bounded enhancement step. The library dependency remains for the fallback.
`tests/quarter_power.c` compares exceptional return bits, errno and floating
flags in four rounding modes, and one million positive normal inputs against
the host library. Normal-input results may round differently, so full codec
float state and PCM are not guaranteed to match the earlier implementation.

Private host comparisons covered 420 published-example units and 4,096
generated units. Changing the compiler optimization preserved complete output
and state for a given quality setting. Changing quality preserved decoder
statuses but changed the waveform. Repeated host measurements showed lower
median and upper-percentile cost, including maximum-harmonic unvoiced cases.
These measurements cannot establish Cortex-M4F deadlines.

The staged implementation was separately compared against the retained
pre-staging library over 710 published-example units and 4,096 generated units.
Every unit's PCM, status and original codec-history bytes matched exactly;
the four added progress bytes were clear on completion. This checks that
yielding between harmonics preserves accumulation and random-number order.
The work/publication split repeats that comparison while delaying publication
and rejecting attempted replacement of each completed frame; final PCM and
all codec state bytes still match.

The separate quarter-power comparison covered 21,224 stateful units, including
both published examples, generated inputs, every pitch/HOC row and invalid-input
recovery. Decoder statuses, RNG and progress matched. Both examples retained
identical 16-bit PCM; their float-output SNR against the previous implementation
was 151.55 and 150.37 dB. Generated/extreme inputs changed 224 samples by one
16-bit count each. Enhanced amplitudes and float PCM can differ; prior-state
differences were confined to inactive amplitude entries beyond the current
harmonic count. Active predictor values remained exact in this corpus. Another
360 direct enhancement cases covered singular energies, tiny amplitudes and
the existing parameter limits without a finite-classification or post-limit
acceptance difference. These host checks do not establish universal numerical
equivalence or handset timing.

On one private published-example clip, automated transcription showed no
degradation from the quality change. This is a limited regression check,
not a human listening assessment or proof of intelligibility for other
speakers/signals. Audio, transcripts and field recordings are not included.
The complete firmware still needs flash/stack audits and a guarded handset
timing test; its existing 4 ms synthesis and 6.5 ms DSP-half limits remain.

## Provenance

The vendor directory contains the original ISC notices, upstream file hashes,
the original patent notice and [modification record](vendor/mbelib/PATCHES.md).
The source is [mbelib 1.3.0](https://github.com/szechyjs/mbelib/tree/9a04ed5c78176a9965f3d43f7aa1b1f5330e771f).
No GPL decoder or mbelib-neo code is included. The source licence is not a
statement about patent clearance.
