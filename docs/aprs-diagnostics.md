# APRS receive checks

`tools/aprs_diagnostics.py` records a bounded receive test through the existing
USB link. It reads by default; `--open-squelch` temporarily edits the selected
memory and restores it afterwards. Prepare the radio first, then close other
programs using its port.

Use an existing memory channel at the frequency you want to receive, with APRS
and RX-only enabled, FM or NFM modulation, no RX tone and Reverse off. Select
that memory on the active slot. Return to Home, stop scans and set Watch and
VOX off. Low Power Mode must be inactive; Auto is accepted when the current
readback confirms it is inactive. Under APRS, set mode, beacon, after-voice beacon,
digipeating and automatic reply off. The helper checks those settings and stops
if they do not match. Global APRS Off with an APRS-flagged memory enables receive
decoding; global APRS On permits transmissions even when beaconing is off.

Prepare the pinned firmware source with the normal project workflow. Its tree
must contain `tools/ferrite_link.py`; install `pyserial` for a cable connection.
The channel and slot below are examples; choose the ones already on your radio.

```sh
python tools/aprs_diagnostics.py --source /path/to/prepared-source --port COM4 \
  --channel 1 --slot B --frequency 144.800 --seconds 120 \
  --output private/aprs-normal
```

The output directory must be new. It contains full before/after UI readbacks,
APRS and channel records, cumulative counter deltas and transport byte counts.
Missing counters remain missing. A counter decrease is reported as a reset or
wrap, not converted into a packet count. Snapshots consist of separate reads,
so they are not atomic.

**Keep captures private.** Records can contain your station settings and decoded
traffic; optional WAV files contain received audio. Do not commit or upload the
capture directory. Share only reviewed aggregate counts and timing. The script
and tests contain synthetic examples, not received messages.

For a comparison with the channel squelch temporarily open, add `--open-squelch`
and choose another output directory. The helper saves the exact channel record
before changing its squelch to zero, then restores it in `finally` and verifies
the bytes. If it detects an unrelated channel edit, it preserves that edit and
reports a restore conflict. A disconnected cable or killed process can prevent
restoration; the original record is retained in `report.json` as
`before.channel_hex`. Check the radio's squelch after an interrupted session.

Add `--audio` for normal 12 kHz mono receive audio. This temporarily negotiates
230400 baud on a serial cable and restores 115200 baud when finished. Audio
recording forces ADC capture, so compare tests with and without `--audio` when
investigating a receive-start problem. The WAV contains received samples only;
silent gaps and lost blocks are not padded. Audio sequence gaps, repeats,
transport counts and per-slot block counts are recorded separately. This is
listening audio, not raw discriminator or ADC samples.

The receive-only memory path previously enabled the AFSK decoder without sending
the active memory's receive mask to the radio task. The mask controls the data
receive setup and squelch-triggered capture. The fix follows the active memory,
clears its mask when it is no longer eligible, and preserves slot C's priority
for dedicated APRS, KISS and Pager modes. Host regression tests check these
transitions. They do not establish over-the-air decoding performance.

Run the host helper tests without hardware:

```sh
python -m unittest discover -s tools -p test_aprs_diagnostics.py
```
