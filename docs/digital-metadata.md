# Experimental D-STAR and C4FM reception

This work adds receive-only metadata decoders. It does not decode digital speech
or connect to the WIRES-X network. Keep this capability experimental until a
known transmission has been decoded through the handset's actual receive path.
The [build and handset verification record](digital-reception-verification.md)
separates package checks, installation and bounded live observations.

The implementations use the published protocol specifications:

- [JARL D-STAR standard](https://www.jarl.org/English/7_dstar/STD6_0_E.pdf),
  radio headers and the scrambling, interleaving and convolutional-code appendices.
- [Yaesu amateur radio digital specification](https://www.yaesu.com/Files/DFDF4D53-1B78-7375-E6C7A6E4B192BE13/Yaesu_Amateur%20Radio%20Digital%20Specs_1V02_EN-GB.pdf),
  C4FM symbol mapping, FICH, convolutional coding and extended Golay coding.

The code is independently written. No AMBE implementation, voice codec, external
decoder implementation or received recording is included.

## What a result means

D-STAR reports source, destination and repeater fields only after the complete
radio header passes its CRC. The optional [D-STAR station data build](dstar-station-data.md)
also reads slow-data callsigns, text and GPS. The plain metadata build does not
decode slow data. Neither build decodes speech.

C4FM reports the CRC-checked Frame Information Channel, including frame type,
data mode and frame numbering. Callsigns are carried in a separate channel and
are not decoded by this first receiver. The optional
[station data build](c4fm-station-data.md) decodes that channel and shows
callsigns and position in place of the FICH readout. A detected sync pattern alone is never
reported as a validated header.

The receivers accept signed 24 kHz mono discriminator samples. This is
demodulated audio, not RF I/Q. Ordinary speaker audio, de-emphasis, high-pass
coupling, clipping and sample gaps can prevent reception even when synthetic
tests pass. The RT-950 receive path needs its own measured validation.

## On the handset

Tune the active slot to the station's transmit frequency in FM or NFM. For a
repeater, use its output frequency. Turn global APRS, Tracker, KISS and Pager off
and leave low-power mode before opening Signals with `MENU 0 3 9`.

Press `5` to cycle through RTTY, PSK31, D-STAR and C4FM, then back to Levels.
The D-STAR page shows source, destination and repeater fields. The C4FM page
shows FICH bytes and their frame, data-mode and numbering fields. `#` clears the
display; Back leaves the reader. These readers use a dedicated discriminator
audio route and mute undecoded digital noise. Leaving the reader restores the
normal receive filters.

"Waiting for a valid header" means no complete CRC-valid header has arrived.
It does not establish that the channel is silent. D-STAR needs the beginning of
a transmission in the plain metadata build; the optional data receiver can
also identify a station from a complete repeated slow-data header.
"Receiver unavailable" means the selected slot or another active tool prevents
this receive path from running.

## Offline replay

The replay tool uses the same Rust receiver crates intended for the handset:

```sh
cargo +nightly-2026-10-01 run --release --manifest-path tools/digital-replay/Cargo.toml -- \
  dstar private/discriminator-24k.wav
cargo +nightly-2026-10-01 run --release --manifest-path tools/digital-replay/Cargo.toml -- \
  c4fm private/discriminator-24k.wav
```

Input must be a mono 16-bit PCM WAV at 24000 samples per second. Resampling can
change a sample rate; it cannot recover information removed by the receiver's
analog filters. The tool reports validated records as JSON lines. Header bytes
are represented as hexadecimal to preserve the exact received values. The
reported sample index is the end of the processing block, not an RF timestamp.
Summary counters go to standard error. Keep field recordings and replay output
private, outside version control.

## Optional firmware build

```sh
python tools/build.py --kind tx --dv-metadata
```

This creates a separate `tx-digital` output. Add an operator `--profile` to retain
private artwork, theme and repeater data. Omit `--game` and remove `game_level`
from that profile when building without the game. The game remains an optional
build feature; it is not needed by either receiver.

The selected build must pass the usual host tests, ARM flash and stack checks,
asset verification and backup-aware flash dry run. A successful build establishes
resource compatibility, not live D-STAR or C4FM reception. Use the installation
guide for the radio's full firmware package rather than flashing an unreviewed
intermediate binary.
