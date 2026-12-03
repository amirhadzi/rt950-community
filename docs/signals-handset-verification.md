# Signals build handset acceptance — 2 December 2026

The operator authorised installation and receive-only checks of build
`4973a9f4df76e77b`, firmware SHA-256
`c37720d2e33501184c7fbe27c8b6d3108ac8384723df97e9b60bb3dcd7819cfc`.
The pager logger released the cable before installation. The reference SDR
remained paused and was not used for these checks.

## Installation and personalisation

The station flasher checked the exact image and existing handset backup, passed
its dry run, installed the MCU image in 122 seconds, read back all five SPI
parts, stamped them and restarted the radio. The radio reported the expected
build, normal user firmware without bench commands, calibration OK and no
restart fault.

All 424 exported settings bytes and the configured slots matched the pre-flash
snapshot exactly. The selected theme remained **Hacker**. Packaging had already
verified every original boot-picture byte, the original repeater records and
the 14,972-byte opening-area game pack; see [build verification](signals-verification.md).

The link does not capture physical LCD pixels. Operator confirmation of the
boot picture, waterfall appearance and game finish display was requested and
remains outstanding in this report. Image preservation and selected-theme
readback are established independently of that visual confirmation.

## Reception

With the original FLEX receiver and mute state retained, a 91.7-second passive
quality-screen check recorded no fresh pager events, headers or queued pages.
The ADC path fed 11,365 capture halves, skipped 45 and restarted four times.
Global lost-ADC-half and stream-drop counts did not increase. The raw ADC rail
counter increased by 839,910. This covers all ADC users, not a channel-specific
clipping percentage or bit error rate.

Navigation tones deliberately clear the pager audio route while sounding. The
initial check included page changes, which can explain its transient route
pauses. A separate 30.2-second check remained on the same page, after settling,
and used only status/readback requests. It fed 3,772 halves with **zero skipped
halves and zero restarts**. This distinguishes key-tone interruptions from
continuous reception in that interval. The cumulative header count was two by
then; the queued-page count remained zero. Neither is an independently verified
message.

A separate 20-second squelch-gated listening-audio capture delivered 1,249
192-sample blocks with zero reported serial sequence losses, queue drops or
waits. Stream gain moved from 256 to 183 Q8. The raw rail counter increased by
188,968 between its surrounding readbacks. The original receiver mute and
settings were restored afterward. Successful audio transport does not resolve
the persistent analog clipping concern or establish decoding accuracy.

## Waterfall and survey

The handset's eight-channel menu path started and stopped correctly. `#`
switched between waterfall and statistics while acquisition continued, and a
knob channel-selection command was accepted. The readback's hints confirmed
the selected view; it cannot prove physical chart pixels.

A subsequent 16-channel plan ran for about 65 seconds and produced 936 accepted
samples with 46,900 ms of measured exposure. Five channels had four visits and
the remaining eleven had three. Every channel had positive measured exposure;
busy time stayed within observed time. Complete records were read without
transport gaps. MENU stopped the session, and saved settings/configured slots
matched their pre-survey values. The original active Pager receiver, mute and
watch state were restored and checked.

These were ambient sequential measurements. They do not establish calibrated
RSSI, burst-detection probability, scan speed under other loads or battery life.

## Opening-area game

The shortened E1M1 asset launched on the handset. A route validated offline
against the actual engine and asset was sent as acknowledged short controls:
forward 51, strafe right 19, forward 28, strafe right 14, turn right 11, then
use. The handset remained on Game with the transmitter idle at every segment
checkpoint. Saved settings and configured slots remained identical.

The same route reaches the first-door finish in the host engine. Handset
readback exposes screen/title and transmit state, but does not expose position
or the completion flag. The physical completion message therefore requires the
operator confirmation noted above. This is not a measured hardware frame rate
or independent proof of a physical play-through.

Restart, fire, backward/forward, BACK exit and long-9 reentry controls were then
accepted. The final screen was returned to Home. No new pager event was found
in the final log comparison with the post-flash baseline.

## Runtime and remaining checks

The observed unused stack high-water reading after audio and survey was 7,372
bytes, with 71,100 bytes of statics. Calibration remained OK and no restart
fault was reported. Observed high-water space covers only the paths exercised;
the static nested-interrupt audit and its existing reserve still govern other
combinations.

Final checks again confirmed the exact original saved settings, configured
slots, selected Hacker theme and runtime Pager receive/mute/watch state. The
hardware lease was released, all acceptance handles closed, and the previously
running pager logger was restarted. The reference SDR remained paused.

No test intentionally keyed the transmitter. Independently matched live pager
decoding, the analog clipping cause, physical display confirmation and battery
measurements remain open. Logs, settings, identity, event content and captured
audio stay private; this report publishes only aggregate acceptance evidence.
