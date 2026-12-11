# D-STAR callsigns, text and GPS

The optional `dstar-data` build reads D-STAR DV headers and the slow data sent
beside the voice. It displays callsigns, short text and supported GPS reports.
The speaker stays muted while receiving data. No voice codec is included.

This receiver is experimental. Its checks use synthetic signals and a model
of the handset's audio path. Reception from a real D-STAR transmitter has not
yet been validated on this handset. The [public release verification](dstar-community-release.md)
includes the checks and remaining memory margins. See the
[community test guide](dstar-community-testing.md) to help validate reception.

## On the radio

Tune an active VHF or UHF FM slot to the transmitter's output frequency. Open
**MENU 0 3 9** and press **5** until the digital page reads **D-STAR**. Leave
APRS, tracker, KISS, the pager and Low Power Mode off while using this page.

The page shows up to four rows:

```text
N0TEST > CQCQCQ
D-STAR data demo
52.000N 0.000E JO02aa
111 km N 0 deg
```

| Row | Content |
| --- | --- |
| 1 | Source and destination callsigns; `...` means not received |
| 2 | The 20-character short message, or `Waiting for text` |
| 3 | Position and Maidenhead locator, when a supported GPS report arrives |
| 4 | Distance and bearing, when this radio also has a GPS fix or a fixed position |

Not every station sends text or GPS. Fields appear as they arrive. A complete
header repeated in slow data can identify a transmission joined part way
through. The display clears on retuning or changing the decoder. **#** clears
the displayed record. The data reader does not save channel entries or transmit.

The last valid snapshot remains visible after a transmission ends. A newly
identified station starts a fresh record. Received control characters cannot
add screen rows; non-printable displayed bytes become `?`.

## Accepted data

- Initial radio headers and repeated slow-data headers must pass their CRC.
- Short messages must contain all four blocks in order. This D-STAR format
  has no message checksum, so undetected character errors remain possible.
- D-PRS reports with uncompressed APRS coordinates must pass their `$$CRC`
  check, including the terminating carriage return in the checked bytes.
  When the radio header is known, the report's sender must match it.
- NMEA RMC and GGA sentences with GP or GN talker IDs must pass their
  checksum and report a valid fix. Invalid or out-of-range coordinates are
  rejected. A checked no-fix report removes the previous position.
- Lost frame alignment discards incomplete records. Data from incomplete
  headers, text and GPS sentences is not joined across a reception gap.

GPS formats outside the implemented subset are ignored. No D-STAR DD mode,
voice decoding, transmitting or network gateway is provided. GPS lines are
limited to 192 bytes; an oversized or incomplete line is discarded.

Text or GPS received before a valid radio header can appear beside an unknown
callsign. When a checked header arrives, those unassociated fields are cleared
and must be received again. Positions are the last accepted report, not a
continuous tracking feed.

## Receiver and build

The modem has separate clean discriminator and compensated Radtel audio
paths. The handset selects the compensated path. The compensation is based
on a model, not a measurement of an actual D-STAR signal through this radio.
The data build starts at AF level 3 to leave ADC headroom. D-STAR sensitivity,
amplitude and clipping at that setting still need live checks.

```sh
python3 tools/build.py --kind tx --dv-metadata --dstar-data --c4fm-data --clock-mhz 144
```

Omit `--c4fm-data` if only D-STAR station data is wanted. `--dstar-data` requires
`--dv-metadata` and excludes the old speech and audio-probe options. The
144 MHz clock remains an optional hardware experiment; the tool defaults to
120 MHz when that argument is omitted. Personal artwork and theme inputs use
the existing private profile option.

## Live test still required

Use a known D-STAR signal on the same frequency and confirm source and
destination against the transmitter. Send a known short message, then a GPS
report if available. Check reception both from the start of a transmission
and when joining it later. Check that the next station does not inherit text
or a position from the previous one, then leave Signals and verify ordinary
FM reception. Record counts and test settings in public reports; keep actual
received traffic and station positions private.

## Protocol references

The implementation follows the [JARL D-STAR specification, version 6.0a](https://www.aprs-is.net/downloads/dstar/STD6_0_E.pdf),
particularly sections 4.1.2, 6.1 to 6.8 and Appendix 1. Position checks follow
the [D-PRS specification](https://www.aprs-is.net/downloads/DStar/D-PRS.pdf) and
the documented [RMC](https://receiverhelp.trimble.com/alloy-gnss/en-us/nmea0183-messages-rmc.html)
and [GGA](https://receiverhelp.trimble.com/alloy-gnss/en-us/nmea0183-messages-gga.html)
sentence fields. Tests use synthetic identities and positions.
