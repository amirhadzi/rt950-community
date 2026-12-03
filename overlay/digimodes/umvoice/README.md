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
builds do not inspect or invoke a C compiler. The C sources are compiled with
`-Os`, function/data sections and stack-usage output, without fast-math.

Host builds link the system math library. Native builds always link the codec
archive. When `UMVOICE_MATH_DIR` is supplied, they also request static `m`.
The final firmware owns math/runtime integration and section placement. The
tested native archive requires `cosf`, `expf`, `logf`, `powf`, `sinf` and `memset`.
The tested newlib math library additionally requires its errno/runtime support;
linking only `libm.a` is insufficient. No global errno shim is supplied here.
Do not assume that `-fno-math-errno` removes dependencies inside prebuilt newlib.

## Bounds and checks

Rust and C assert `State` size 4,136 bytes and alignment four. This includes
three 1,164-byte parameter records, four bytes of RNG state and a 640-byte
scratch buffer. There are no allocations or data-dependent retries. Parameter
and synthesis loops have fixed maximum dimensions, with at most 56 harmonics,
160 samples per unit and three unvoiced oscillators per harmonic.

A Cortex-M4F proof link using GCC 10.3.1, hard-float newlib `libm.a`, `libc_nano.a`
and `libgcc.a` measured 26,140 bytes text, 104 bytes data and 4,780 bytes BSS.
That BSS includes the 4,136-byte state, a separate 640-byte output and a four-byte
probe result. This is a standalone proof image, not the incremental size in the
complete firmware. The crate archive contains no mutable global decoder state.

Compiler stack reports give 1,224 bytes for parameter decoding, 80 for its
bridge caller and 16 for the public entry. Synthesis uses 240 bytes plus its
64-byte oscillator initializer. Math callees, the Rust caller and interrupt
preemption are additional. These are not a complete stack or CPU guarantee.
The firmware must measure sustained state, worst-case decode time, interrupt
headroom and buffer overruns before enabling speaker playback. Upstream phase
accumulation remains; long calls can increase numerical phase error.

Host tests cover in-place initialization, independent concurrent instances,
reset, invalid-bit/tone/erasure handling, PCM scaling, all pitch codes and
generated corruption. The standalone `tests/safety.c` passes ASan/UBSan and
float-cast-overflow checks over 12,048 generated units plus invalid-state/input
cases. It uses no received speech. Example commands outside a parent workspace:

```sh
cargo test --features codec
gcc -std=c11 -O1 -g -fsanitize=address,undefined,float-cast-overflow \
  -fno-omit-frame-pointer -Ivendor/mbelib tests/safety.c \
  vendor/mbelib/ambe2450.c vendor/mbelib/synthesis.c vendor/mbelib/bridge.c \
  -lm -o safety-test
./safety-test
```

Private comparison against per-sample synthesis with the same RNG and safety
guards gave waveform SNR of 74.09 and 75.26 dB on two independent published
C4FM examples. Their PCM differences were 0.352/0.492 counts RMS and 4/7 maximum.
Those figures measure numerical similarity, not a formal perceptual score or
handset performance. Received/published speech files are not included here.

## Provenance

The vendor directory contains the original ISC notices, upstream file hashes,
the original patent notice and [modification record](vendor/mbelib/PATCHES.md).
The source is [mbelib 1.3.0](https://github.com/szechyjs/mbelib/tree/9a04ed5c78176a9965f3d43f7aa1b1f5330e771f).
No GPL decoder or mbelib-neo code is included. The source licence is not a
statement about patent clearance.
