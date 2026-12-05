# C4FM DN speech on the computer

This optional tool turns Fusion V/D2 voice payloads into an 8 kHz mono WAV.
It uses the project's original C4FM receiver and the original ISC-licensed
mbelib AMBE2450 decoder. Full-rate Fusion, V/D1 and D-STAR speech are not
implemented by this tool. It does not transmit or open a radio connection.

Build in Linux, WSL or macOS with Python 3 and a C compiler:

```sh
python3 tools/c4fm-voice/build.py
cargo +nightly-2026-10-01 build --locked --release --manifest-path tools/digital-replay/Cargo.toml
```

Use a private 24 kHz, mono, signed 16-bit discriminator WAV. Ordinary speaker
audio processing can remove information needed by the modem. To extract and
render speech:

```sh
tools/digital-replay/target/release/rt950-digital-replay c4fm-vd2 private/discriminator.wav > private/voice.jsonl
python3 tools/c4fm-voice/decode.py private/voice.jsonl private/speech.wav --library out/c4fm-voice/librt950-voice.so
```

On macOS the library suffix is `.dylib`. Outputs must be new files. Inside this
repository, keep recordings and received payloads under ignored `out/` or
`private/`. Do not add real received traffic to tests or GitHub.

Only complete frames with CRC-valid FICH enter payload extraction. Each V/D2
communication frame carries five ordered 20 ms units. The extractor corrects
the repetition-protected bits and reports the remaining padding check. Speech
payloads do not have their own CRC, so a valid FICH alone does not guarantee
error-free speech bits.

The renderer preserves missing units, whole frames and gaps between transmissions
as silence and resets codec prediction across gaps. It pads any missing units at
the end of the last admitted frame. Bad padding also produces silence. Nonfinite
codec output is suppressed. Float output is scaled before an explicit PCM
limiter; the JSON summary reports concealment, codec flags and limited samples.
The default gain is two. A failed run may leave a partial WAV; only exit status
zero and `complete: true` establish completion.

This is a computer-side decoder. Native handset speech requires separate audio
routing, CPU, flash and stack verification. The source notices and upstream
patent notice are retained in [third_party](third_party/README.md).

Run the transport and rendering checks with:

```sh
python3 tools/c4fm-voice/test_decode.py
```
