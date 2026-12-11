# C4FM station data: who is transmitting, and from where

The optional `c4fm-data` feature reads the data channel that System Fusion
sends beside the voice and shows the transmitting station on the Signals
screen. It is receive-only. It plays no audio: the speaker stays muted while
the page is listening, and the speech DAC is not used. That is why it works on
this handset where decoded voice does not (see
[digital voice limits](digital-voice-limits.md)).

## On the radio

Open **MENU 0 3 9** and press **5** until the digital page reads C4FM. The
routing conditions are those of the [metadata receivers](digital-metadata.md):
the active slot receives FM and no other decoder is using it. When a station
transmits, the page shows up to four rows:

```
N0TEST > ALL
DN via N0RPT
52.000N 0.000E JO02aa
111 km N 0 deg
```

| Row | Content |
| --- | --- |
| 1 | Source callsign and destination. A group call's asterisks are shown as `ALL`. A field not yet received shows `...` |
| 2 | Frame type (`DN`, `VW`, `V/D1`, `Data`) and the downlink repeater when one is named |
| 3 | The station's position and Maidenhead locator, when it sends one |
| 4 | Distance and bearing from this radio, when this radio has a GPS fix or a fixed position |

The rows stay until another station is heard, **#** clears them, the slot is
retuned or the page is left. Nothing is stored. Received bytes that are not printable text are
shown as `?`.

## Build

```sh
python3 tools/build.py --kind tx --dv-metadata --c4fm-data --clock-mhz 144
```

`--c4fm-data` requires `--dv-metadata` and excludes `--c4fm-speech` and
`--rx-audio-probe`. It replaces the FICH readout of the plain metadata build on
the same page. The image contains no voice codec.

## What is decoded

The decoder follows the published
[Yaesu amateur radio digital specification](https://www.yaesu.com/Files/DFDF4D53-1B78-7375-E6C7A6E4B192BE13/Yaesu_Amateur%20Radio%20Digital%20Specs_1V02_EN-GB.pdf),
revision 1.02, section 4.5. It is independently written from that document.

- Header and terminator frames: destination and source (CSD1), downlink and
  uplink (CSD2).
- V/D mode 2 (DN) communication frames: one ten-byte unit per frame, selected
  by the frame number (destination, source, downlink, uplink, two remark
  units, two data units).
- V/D mode 1 and Data FR: destination and source from frame 0.
- Voice FR (VW) communication frames carry no data unit, so a VW station is
  identified from its header or terminator.

Each unit is accepted only after its CRC-16 passes. The convolutional code is
decoded with a hard-decision Viterbi decoder over the interleaved dibits.

Two details are not in the specification and were established on a published
off-air recording:

- The CRC covers the whitened bytes; the data bytes are de-whitened after the
  check. Every unit of the recording passes that way and none the other way.
- A DN transmission from a radio with GPS carries its position in the two data
  units as a short block that uses the APRS Mic-E encoding: six latitude
  characters, then longitude degrees, minutes and hundredths. The decoder
  accepts the block only when every character is valid and the position is not
  all zeros.

The position format was confirmed on one transmitter model only. Another model
may send a different block; its callsigns will still show and its position will
not.

## Receiver

The plain symbol slicer of the metadata build recovers the FICH but not the
payload on this handset's audio path. The data build therefore uses the
adaptive sync-trained receiver from the speech experiment, at receive level 3
(about 1000 ADC counts peak to peak for a C4FM signal).

## Verification

| Check | Result |
| --- | --- |
| Host tests of the data channel | Whitening sequence against the specification; every frame type gives its channels and no others; scattered bit errors are corrected and counted; damaged and random units are refused |
| Host tests of the gathering and position decode | Every longitude band and hemisphere; other block contents give no position; a DN transmission gathers field by field; a new station keeps nothing of the last |
| Screen test | Callsign, path, position and range rows; unprintable and control bytes; four rows at the widest content |
| Published off-air recording, decoder alone | 86 of 86 data units pass their CRC |
| Same recording through the complete firmware chain on the host | Source, destination and position recovered, both from the clean audio and through a model of the handset's audio path at 1000, 500 and 125 ADC counts peak to peak |
| Build | All suites of `tools/build.py` pass; slowcheck, stackcheck and the flash dry run pass |
| Handset | A personal-profile image of the same source and options was installed with settings, channels, theme and calibration retained. The page opens and listens. Five minutes of open-squelch noise produced no text |

**Not yet established:** a live over-the-air decode through the handset. The
host evidence uses a model of the audio path, not the path itself.

Resource figures for that handset image: 972.8 KB of the 1012 KB application
area, and 1,188 bytes of stack beyond the 1,088-byte reserve (a static
estimate).

## Limits

- No transmit, no WIRES-X, no text messages, no group monitor beacons.
- D-STAR station data is a separate optional feature; see the [D-STAR guide](dstar-station-data.md).
- Decoded callsigns and positions belong to the stations heard. Keep them out
  of public issues and reports; use counts and synthetic examples.
