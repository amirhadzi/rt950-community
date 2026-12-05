# APRS receive check, 3 December 2026

In the initial 90-second NFM recording, the installed private build
`b0925b055d5a96e6` decoded two live APRS frames on 144.800 MHz with the channel
squelch open. An independent multimon-ng 1.1.9
AFSK1200 decoder recovered two packets from the radio's USB audio recording.
The source callsign, packet count and decoded position agreed with the handset's
Heard entry. This establishes a working live receive path in that configuration.

This comparison used the same receiver's audio. It does not measure sensitivity
against a separate RF receiver, or establish reliable reception with squelch
closed. Received traffic, recordings, settings and station identifiers remain
private. No radio transmission or firmware installation was performed for these
checks.

## Configuration and results

The active saved memory carried both APRS and RX-only flags. Global APRS mode,
beacons, VOX and watch were Off. The receiver had left the ACARS screen, which
otherwise owns the shared decoder. Low Power Mode was configured Auto and was
inactive. A normal 115200-baud control session temporarily used 230400 baud for
the USB audio recordings over a Silex virtual USB connection.

| Test | Duration | New handset frames | Independent audio decodes | Notes |
| --- | ---: | ---: | ---: | --- |
| NFM, squelch 1, USB audio | 120 s | 0 | 0 | Only two 192-sample audio blocks passed squelch, 32 ms total. |
| NFM, squelch 0, USB audio | 90 s | 2 | 2 | One station appeared; one additional failed-frame event. Ten USB audio sequence gaps. |
| FM, squelch 0, USB audio | 90 s | 0 | 0 | Four USB audio sequence gaps. |
| NFM, squelch 0, no USB audio | 120 s | 0 | Not recorded | ADC capture remained active without streaming. |
| NFM, squelch 0, no USB audio | 300 s | 2 | Not recorded | One failed-frame event; zero decoder queue drops. |
| Direct antenna feed, NFM, squelch 1, no USB audio | 180 s | 0 | Not recorded | No new decoder or audio-stream counts. |
| Direct antenna feed, NFM, squelch 0, USB audio | 180 s | 2 | 1 | One failed-frame event; zero decoder queue drops. Five lost USB blocks and one sequence discontinuity. |

The longer passive observation confirms live APRS decoding with USB audio off.
Streaming is therefore not required for successful reception with squelch open.

The later direct-feed recording produced two handset frames and one complete
independent audio decode. Its counts do not match, and the recording has transport
gaps. Across the seven windows, the handset accepted six frames with squelch open.
The direct connection bypassed an antenna device whose low port the operator
recalled as extending to 150 MHz. Its exact model was not verified.

The short windows contain different transmissions. They do not establish that
NFM is better than FM, or prove squelch caused the earlier missing packets.
Opening squelch is a useful diagnostic, not a complete receiver fix. Raw ADC
low-rail counts remain present and need signal-specific analysis; they are not
a packet error rate. The USB sequence gaps are transport losses, distinct from
the handset decoder's missed-frame counter.

Every temporary channel edit was restored and checked byte-for-byte. The
receiver stayed on the existing APRS RX-only memory between tests. Its custom
theme and boot assets were not changed.

## Source and next checks

The installed build already contained the active-memory receive-mask fix. The
community source now includes that fix and its regression test, so an active
APRS memory routes audio to AFSK even with global APRS mode Off. A frequency
selected in VFO mode alone does not enable this receive-only path.

[The diagnostic helper](aprs-diagnostics.md) records the configuration, full
before/after counters and optional USB audio. It also supports an observation
without audio streaming, since streaming itself keeps ADC capture running.

To establish a squelch or acquisition failure, compare the same known packet
across the relevant configurations, or use a simultaneous independent receiver.
Keep hardware evidence separate from synthetic decoder tests and avoid treating
a quiet interval as a failed decoder.
