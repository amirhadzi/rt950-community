# Community D-STAR reception tests

[v0.3.0-experimental](https://github.com/amirhadzi/rt950-community/releases/tag/v0.3.0-experimental)
adds D-STAR callsigns, short text and supported GPS reports for community testing.
The receiver has passed synthetic-signal and audio-path model checks. Live
D-STAR reception on the handset is still unverified. This build uses the
experimental 144 MHz MCU clock and does not decode digital voice. Silence
from the speaker on the D-STAR page is expected.

Follow the [installation and recovery guide](install-recovery.md), keeping
this handset's backup and checking the selected release image and SHA-256.
Confirm the installed build ID on About. Public images use neutral artwork;
they do not include an operator's personal boot logo or theme profile.

## Set up a known signal

Use a cooperating D-STAR station or a test transmitter you are authorised to
operate. Keep its frequency, power and antenna setup unchanged during each
comparison. Note its source and destination callsigns locally. Set a known
20-character message, such as `DSTAR TEST 123456789`.

On the Radtel, tune an active VHF or UHF FM slot to the transmitter's output
frequency. Open **MENU 0 3 9**, then press **5** until the page reads
**D-STAR**. Leave APRS, tracker, KISS, pager and Low Power Mode off. The
[usage guide](dstar-station-data.md) explains the rows and accepted formats.

## Checks

1. **From the start:** leave the Radtel ready before a transmission begins.
   Make a short test transmission, then compare source, destination and all
   message characters with the known settings. Repeat a few times. Count
   complete matches separately from partial, wrong or missing fields.
2. **Join later:** begin a transmission before selecting D-STAR on the
   Radtel. Note which fields appear. A callsign may remain unknown until a
   complete header is repeated in slow data. Text or GPS received before
   that header is cleared when the station becomes identified and must
   arrive again. Record this separately from reception at transmission start.
3. **GPS, if available:** compare the displayed position privately with the
   test source. Supported input is checked GP/GN RMC or GGA with a valid fix,
   or CRC-checked D-PRS with uncompressed APRS coordinates. A blank GPS row
   is not necessarily a failure: the station may send no position or use an
   unsupported format. Distance and bearing also need the Radtel's own fix
   or fixed position. If the source can send a supported no-fix report,
   check that the old position disappears. Simply disabling GPS may stop
   reports instead, so record that case as not tested.
4. **Clear and change stations:** retune or select another decoder and check
   that the displayed record clears. Return to D-STAR and repeat reception.
   If a second station is available, confirm its identified record does not
   inherit the first station's text or position. The last valid snapshot
   staying visible after a transmission ends is normal. **#** clears it.
5. **Return to FM:** leave Signals and check ordinary FM reception and its
   normal audio. Note any freeze, restart, missing audio or unexpected
   setting change.

## Report the result

Add a report to [the community test issue](https://github.com/amirhadzi/rt950-community/issues/16)
with the release, build ID, Radtel model, transmitter model and firmware,
D-STAR mode/settings, frequency band, power, antenna arrangement and test
duration. State whether you tested from the start or joined later.

For each check, give the number attempted and the number of exact source,
destination, text and GPS matches. Include partial or missing results and
mark unavailable checks as not tested. These are your observed counts, not
firmware counters. Describe clearing, no-fix and FM-restoration results.

Keep received traffic, callsigns, exact positions, backups and identifying
screenshots or recordings private. Public reports can describe a mismatch
without reproducing those fields. The [public release verification](dstar-community-release.md)
lists the offline checks and the remaining hardware work.
