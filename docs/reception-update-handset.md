# Reception update: handset evidence

These receive-only checks were performed on 2 December 2026. They establish the
stated intervals and control behavior; they do not establish independently
matched live pager decoding. Build inputs and resource audits are recorded in
[reception update verification](reception-update-verification.md).

## Image and preservation

The installed personal image is build `b0097b0b553cbf64`, compiled from community
implementation `8a0c2b86fd3b414684ced682f99d7192c10af2d4` and prepared source tree
`fe1991077ca8ffc0bf48c887d99483a651dde006`. Its SHA-256 is
`87af8928e5f6c77925093eca210568120e23e8d6e6edfd637891b1c1c29df66e`.
The unsigned dry run passed before the operator-authorized installation. MCU
programming and all five SPI-part readbacks completed, followed by the part stamp
and restart at approximately 23:17 UTC. Readback identified the expected build
and reported valid calibration with no restart fault.

All 424 saved settings bytes, configured slots, active receiver and muted/unwatched
states matched the pre-test snapshot. The saved theme remained **Hacker**. Build
verification also checked the exact original 24,499-byte boot artwork, all 704
repeater records and the 14,972-byte opening-area game pack. These byte checks
establish asset preservation; they do not substitute for inspecting the physical
boot screen. Personal images, settings, artwork, WAD-derived game assets and raw
field records remain local.

## Navigation continuity

The same 36 page-navigation key presses were sent with the saved key-beep
preference still enabled and Pager owning slot C. The old view had three pages
(12 cycles); the new view has four (9 cycles). Counts below are differences over
the measured interval, not lifetime totals.

| Image | Elapsed | Fed audio halves | Skipped halves | Decoder restarts | Queue drops |
| --- | ---: | ---: | ---: | ---: | ---: |
| Previous `4973a9f4df76e77b` | 9.281 s | 756 | 452 | 36 | 0 |
| Installed `b0097b0b553cbf64` | 9.672 s | 1,253 | 0 | 0 | 0 |

The change suppresses ordinary navigation tones while Pager owns the receive
path. It preserves the saved preference and other alert/refusal behavior.
This measured improvement is receive continuity during navigation, not a measured
increase in successfully decoded live pages.

## Passive FLEX reception and raw ADC

Each steady test settled for one second after entering the diagnostic screen,
then used passive serial polling without key presses. The mode was FLEX 1600/2.

| Image | Elapsed | Fed halves | Skips / restarts / queue drops | Headers | Fresh pages |
| --- | ---: | ---: | --- | ---: | ---: |
| Previous | 600.609 s | 75,068 | 0 / 0 / 0 | 3 | 0 |
| Installed | 600.672 s | 75,076 | 0 / 0 / 0 | 0 | 0 |

The installed-image interval ran from 23:18:49 to 23:28:50 UTC. All eight FLEX
stage counters remained unchanged: no recognized FIW, calibrated frame or
completed phase was observed. Zero bad-word and rejection counts in this case
do not mean error-free reception. Sequential runs do not contain the same RF
traffic, so their header counts are not a decoder comparison.

The new raw ADC telemetry supplied 58 distinct, fresh 48,000-sample windows,
representing **58 sampled seconds**, not continuous coverage of the full run.
Across those 2,784,000 samples, 543,968 (19.54%) reached the lower rail and none
reached the upper rail. Each window reached zero; window maxima were 3179–3183
and means were 1242–1244. Acquisition spans were 1000–1001 ms and each window was
attributed to the active pager capture route.

These measurements precede decimation, DC removal and digital gain. They establish
asymmetric lower-rail contact, but cannot determine whether wanted bursts were
affected or identify the analog cause. The mean of a clipped waveform is not a
measurement of quiescent bias. A maximum below the ADC upper rail also does not
exclude upstream analog limiting. Existing DC removal already initializes from
the actual signal rather than assuming a midpoint of 2048; no receive-gain default
was changed on the basis of these observations.

The reference RTL-SDR was unavailable over USB, so no same-transmission comparison
was possible. The next useful evidence is independently verified RF activity
combined with quiescent/active PA2/EARO waveform and reference/bias measurements.
Independent FLEX/POCSAG matching remains open in
[issue #1](https://github.com/amirhadzi/rt950-community/issues/1).

## Passive POCSAG reception

A temporary POCSAG 1200 configuration was observed for 180.656 seconds on the
installed image, from 23:30:41 to 23:33:42 UTC. All 19 polls reported the FIFO
receiver armed. Sync, word, queued-candidate, queue-drop and interruption counters
all remained unchanged, with no fresh page. The previous-image 180.547-second
baseline likewise recorded no activity or interruptions. These quiet intervals
establish armed receiver continuity only. Original FLEX settings and all saved
configuration and runtime mute states were restored after each test.

## Survey and waterfall

The handset started and stopped the normal eight-channel survey, switched between
waterfall and statistics, changed the selected channel, then ran a sixteen-channel
plan for 66.593 seconds. The exported final record contained 947 accepted samples
and 47,400 ms of aggregate observed exposure; every channel had 3–4 visits and
nonzero exposure. Clock gaps were zero. The shorter eight-channel run lasted
12.757 seconds and also stopped normally.

Every channel's busy exposure was within its observed exposure. With this test's
threshold, all observed exposure was classified busy; this is not a calibrated
occupancy or signal-identification result. Tuning/settling and unobserved periods
are excluded from accepted exposure, so it is not equal to elapsed wall time.
The test verified complete structured records, view/control state and restoration
of settings and receive ownership. It did not capture the physical waterfall
pixels. Surveys remain sequential measurements and interrupt dedicated pager
coverage while visiting other channels.

## Opening-area game controls

The installed game identified itself as E1M1. It accepted the previously tested
opening-area route (forward, strafe, turn and use), then restart, fire, backward,
forward, exit and re-entry controls. It remained in the expected Game/Info states
and returned to Home at the end. No PTT input was sent; sampled transmit state
remained idle. All settings, configured slots and receiver states matched the
original snapshot afterward.

The serial protocol cannot read the game framebuffer, player position or finish
flag. These checks establish acknowledged controls and state transitions, not
physical confirmation of the first-door finish message. Boot artwork, waterfall
pixels and that finish screen still require operator visual confirmation on this
exact image.

## Restoration and remaining measurements

A final checkpoint reconfirmed the installed build, all 424 settings bytes,
configured slots, receiver states, valid calibration and Hacker theme. Device
handles were closed before returning the serial port to the pager logger. The
pre-existing SDR pause state was preserved.
The logger resumed after the final check; its supervisor and radio connection
reported running/ready with zero reported gaps.

No calibrated battery-runtime, sustained display-rate or physical stack-watermark
measurement was performed. The ten-minute receive interval and short survey/game
checks support only their stated conditions. Independent same-transmission pager
matching and the analog lower-rail investigation remain open; raw counts alone
do not locate the fault or justify changing receiver gain.

