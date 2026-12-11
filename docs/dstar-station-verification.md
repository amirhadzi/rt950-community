# D-STAR station data verification

Verified on 11 December 2026. This is an offline development build, not a live
D-STAR reception result. No radio was opened, flashed or transmitted with
during this work.

Implementation: `27e30c7dd6ff854ff4cc70fb04aeca420290090c`, based on Ferrite
v0.9.9 revision `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`.

The personal-profile image is build `11e3196af90ba3d2`, using `hacker`,
`dv-metadata`, `c4fm-data` and `dstar-data`, normal TX support and the existing
experimental 144 MHz clock. No voice codec, audio probe or game is enabled.
The personal image and its assets remain local.

## Checks

The full `tools/build.py` verification completed successfully with:

```sh
python3 tools/build.py --kind tx --profile /path/to/private-profile.json \
  --dv-metadata --c4fm-data --dstar-data --clock-mhz 144
```

| Check | Result |
| --- | --- |
| D-STAR modem | 27 tests passed: header CRC/FEC, slow-data framing, both polarities, phase offsets, clock drift, modeled audio-path variations, noise, reset, gaps and late entry |
| Combined station-data core | 19 tests passed; one existing private-recording C4FM test remained ignored |
| Shared decoder lifecycle | 18 tests passed |
| Radio gain and route restoration | 9 tests passed |
| Full app suite | 1,284 tests passed; one existing redraw-cost diagnostic remained ignored |
| Other selected suites | Pager, AFSK/APRS, audio, simulator journeys, survey, store, rendering and build-tool checks passed |
| ARM gates | Fast-flash audit and nested-stack check passed with their limits unchanged |
| Package | Flash dry run passed; build ID matched the selected source, options and profile |
| Personal assets | All 24,499 original boot-image bytes and all 704 repeater records verified; Hacker palette selected and its label present in the packaged image |
| Retained binary | ELF-derived bytes matched the packaged image with only the expected erased-byte padding; no native voice symbols found |

The full run contains 1,801 passing Rust test invocations across 50 suite
results. This includes repeated tests under different feature combinations,
not 1,801 unique tests. Existing capture-dependent and diagnostic tests remain
explicitly ignored in the retained log.

The complete synthetic PCM test goes through the modeled handset audio path,
modem, data gathering and station snapshot. It checks callsigns, text and GPS,
including a no-data block interrupting an incomplete message. Separate screen
tests cover control characters, invalid coordinates, incremental redraw,
retuning and switching decoders.

An inter-call noise test caught an acquisition failure during development.
Equalizer learning now starts after framing qualification and returns to its
seed taps after reception ends. The regression checks consecutive calls
without resetting the receiver, including weak signals after strong noise.

## Resource limits

| Resource | Final image |
| --- | --- |
| Padded application image | 1,011,712 bytes, 988 KiB of 1,012 KiB; 24 KiB spare |
| Fast flash | 213,044 of the 217,088-byte project budget; 4,044 bytes spare |
| Static RAM | 73,024 bytes |
| Physical stack room | 25,280 bytes |
| Nested stack estimate | 24,132 bytes |
| Reserved stack allowance | 1,088 bytes, unchanged |
| Additional stack headroom | 60 bytes beyond that reserve |

This is a narrow static stack pass. It is not a measurement of runtime stack
use. The handset still needs stack high-water and reception checks before
broader claims are made.

The first ARM audit rejected five slow-flash constant reads. The coefficient
tables now use named fast statics, and small parser bounds use direct
comparisons. The stack audit also exposed a decoder-sized Morse construction
temporary. A typed initializer now writes only the 308-byte Morse payload.
ARM inspection confirmed that the compiler uses a bounded clear, with no
decoder-sized flash template. The worst DSP path fell from 9,432 to 4,696
bytes. No checker exception or budget increase was used for either fix.

## Still to test

There is no known live D-STAR test signal available for this handset yet.
Callsigns, text and GPS must be compared with a known transmitter through the
actual RF and audio path. AF level 3 and the modeled compensation remain
experimental. Installation, the physical screen, receive timing, runtime
stack use and restoration of ordinary FM need handset checks.

See the [D-STAR usage guide](dstar-station-data.md) for controls and accepted
GPS formats. This personal image remains local. The separate neutral image
and its own resource figures are covered in [public release verification](dstar-community-release.md).
