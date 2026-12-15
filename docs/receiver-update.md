# Receiver update

These instructions apply to the experimental 144 MHz community build with
D-STAR and C4FM station data. Read [Start here](start-here.md) before
installing. Keep your own backup. An update to the neutral image replaces
compiled custom graphics and colours.

## Pager records

Use **MENU 0 4 2** to configure slot C for a pager service you own or are
authorised to receive. Select **1 Pages** for the inbox.

- A decoded page can occupy up to three log entries of 64 bytes each.
  Read them in the order shown, starting at **1/3**. Only the first part
  counts as unread. The pop-up remains a preview.
- A **+** beside a part means the decoder reached its text limit. Missing
  parts can also result from a full write queue or the oldest entries
  rolling out of the log. An older clipped record cannot be recovered.
- A page that fits exactly can end in FLEX padding. The decoder removes
  this padding before checking the 192-byte limit. FLEX messages spread
  across several radio frames are still unsupported.

Readers of the USB event log can use the previously empty pager name field.
For a tagged entry, `LP1:XXXXXXXX:13.` describes part one of three. The eight
uppercase hexadecimal digits hold the FNV-1a 32-bit checksum of the entire
retained text, including spaces. A final plus sign reports truncation. The
firmware writes the last part first. Join only consecutive sequence numbers
with matching protocol, address, frequency, slot, function, part count, flag
and checksum. Check the assembled bytes before displaying them together.
This verifies log assembly only. Old untagged records remain readable.

## UK airband directory

Open **Repeater finder** and press **\*** for **Air**. With a position fix,
the radio can show the nine closest sites. Otherwise it starts alphabetically.
Use **#** to switch lists and the knob or arrows to select a site.
Press **OK** to open it.

- **#** starts a temporary receive scan of a site with multiple services.
  Press **#**, **BACK** or turn the knob to stop. Leaving the screen also stops it.
- **OK** on a service changes the active VFO and selects AM or narrow AM.
  It clears split, offset, reverse and tones. Saved memories remain unchanged.
- Numbers in the list are channel designators. The receiver selects the
  corresponding carrier. A plus beside a service means several entries
  share the channel.

The directory contains 263 sites and 516 channel entries derived from the
[OurAirports data files](https://ourairports.com/data/) on 12 December 2026.
It is a static snapshot for hobby reception. Never rely on it for navigation
or operational decisions.

## ACARS reception

Open a message and read the **Check** line. **CRC ok** means the receiver
matched the transmitted checksum. **Recovered** means at least one block
needed a correction to match that checksum. **CRC bad** means the check
failed. Treat the registration and other fields on a failed record as
unverified.

The receiver tries one correction per reader on eligible aircraft downlinks.
It leaves the header, message number, flight, end marker and checksum alone.
For each payload character with bad parity it selects a single weak bit.
It rejects ambiguous choices, groups with more than 16 affected characters
and candidates that fail the original checksum. A direct match takes
priority. Conflicting repairs are discarded. A checksum match can still
occur by chance.

For a numbered downlink longer than 440 bytes, the log starts a new row
at a whole block boundary. **Blocks missing+** means that row ends on a
continuation marker. **CRC ok, no A** means the row starts after block A.
Keep partial rows separate until all the matching blocks are available.
The radio log is finite. A later row can outlive the earlier blocks.

The [synthetic replay](acars-recovery.md) gives the comparison and a
command to reproduce it. The ARM diagnostics image keeps its previous
demodulator to fit flash.

## Other changes and checks

The receiver applies a pending Battery Save wake when retuning. It retains
digital station data reception without digital speech playback.

For a field report, include the build ID, mode, listening duration, and
aggregate counts of complete, partial or missed records. Test with a known,
authorised source. Keep personal details, received content, backups and
recordings private.

## Build variants

The standard user build includes the directory and extended records. The
ARM diagnostics build keeps the original 64-byte pager log. It and the
optional game profile omit the airport directory to stay within flash limits.
The normal user image does not include a game. Run the following from the
source archive on Ubuntu after installing the [build dependencies](../README.md#for-developers).

```sh
python3 tools/build.py --kind tx --clock-mhz 144 --dv-metadata --c4fm-data --dstar-data
```
