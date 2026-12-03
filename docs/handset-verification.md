# Handset verification — 2 December 2026

This records the earlier full-map image. The subsequent opening-area/signals
installation is recorded in [signals handset acceptance](signals-handset-verification.md).

The operator authorised installation and receive-only acceptance checks. The
final image for this earlier acceptance was the personal `station-e1m1/tx-game` profile, build
`47390d50e74ca3c4`. Firmware SHA-256:
`3bce33b7c40ef7e004f159f4ba9e392b0da6e5ffacf0517785004a64e1c90cf3`.

## Personalisation and installation

The first E1M1 profile omitted the operator's compiled artwork and palette.
Although saved settings were unchanged, that image displayed community artwork
and Cyberpunk instead of the personal appearance. The corrected profile retains
the original boot image, Hacker palette, callsign seed and all 704 repeater
records, and adds the game. The game guide now explains that an existing
personal profile must be retained when enabling the game.

The original 24,499-byte boot asset was verified byte-for-byte in the packaged
MCU image; its renderer test also compares every source pixel. All 704 repeater
records and the exact 38,624-byte game pack were verified. The 16-pixel game art
pack preserves map geometry and placed objects. The larger 16/32-pixel pack with
all personal inputs exceeded flash by 11,808 bytes.

The corrected profile passed 302 Rust test executions, 30 Python checks,
fast-flash and nested-stack audits, packaging and backup-aware flash dry runs.
The updated companion separately passed all 19 tests, including the real
reference client's framing and retry logic over a synthetic transport.

| Resource | Measured build result |
| --- | ---: |
| MCU bytes written, including padding | 1,034,240 |
| Application flash remaining | 2,048 |
| Fast flash | 183,184 / 217,088 |
| Static RAM | 70,508 |
| Nested stack estimate / usable space | 24,408 / 26,708 |

The stack estimate leaves 2,300 bytes beyond the existing 1,088-byte reserve.
No resource limit was raised. The flash margin is small; every future profile
change needs a new full resource check.

The station flasher verified the existing backup, installed the MCU image and
read back all five SPI parts before stamping and restarting. The handset then
reported the expected build, **Hacker**, calibration OK and no restart fault.
All 424 exported settings bytes matched the pre-install snapshot. Private
artwork, profiles, radio identity, settings, RF recordings and event content
remain outside version control.

## Game

The first physical image's E1M1 appearance and responsive controls were confirmed
by the operator. On the final personal image, remote movement, turning, strafing,
fire and use commands were accepted; BACK exited and holding 9 reopened the game.
Pager C remained active, with no remote transmission or reboot. The slowest
measured key-plus-status round trip was 1.75 seconds. This includes serial and UI
servicing and is not a measurement of physical keypad latency or game FPS.

The link exposes game state, not LCD pixel screenshots. An idle UI frame counter
is not a game frame-rate measurement. The renderer's eight-frame-per-second cap
is an upper bound, not an achieved hardware rate.

## Companion connection fix

The initial companion capture lost its first survey-start command after moving
from a compressed link session to an uncompressed session. Three- and
sixteen-channel plans reproduced this, while the handset survey worked. The
firmware releases the old compression buffer on a later UI poll, which can
discard a partial first request.

The companion now completes a read-only INFO exchange before authentication or
survey commands. The reference transport can safely retry this probe. It does
not retry a potentially executed survey command, and it discards the INFO
identity fields. A physical sixteen-channel capture then passed with twenty
complete snapshots, 594 samples, two or more visits per channel, confirmed stop
and unchanged saved settings/configured slots. No transport-gap records occurred.

The final personalised image was checked again through the handset's eight-channel
MENU start/stop path and the companion's sixteen-channel plan. The final companion
run produced twenty complete snapshots, 587 samples and 29,250 ms of measured
exposure across the channels. Every channel had at least two visits. Stop was
confirmed, no transport-gap records occurred, and saved settings and configured
frequencies were unchanged. Recorded RSSI differed across channels, but this was
an ambient observation, not a calibrated RF source test.

## Reception and runtime limits

On the final image, a 20-second ordinary receive-audio capture delivered 1,249
192-sample blocks with zero reported serial sequence losses, audio-queue drops
or waits. The stream gain reduced from 256 to 179. The ADC clip counter increased
by 203,544 between the surrounding UI snapshots. This counter measures raw
48 kHz, 12-bit ADC samples at or near either rail, before DC removal, filtering
and stream gain control. It is not a count of lost packets or decoder errors.
Substantial ADC clipping therefore remains a reception investigation item;
successful transport does not establish a clean analog input or accurate decoding.

No new pager page appeared during the final short audio capture. One earlier
inbox event on the first image was independently unverified. No event content or
identifier is included here. A controlled source/reference receiver is still
needed to assess decoding accuracy and find the clipping cause.

After the final audio and survey checks, the handset reported 8,948 bytes of
unused stack high-water area, calibration OK and no restart fault. This is the
observed high-water reading for these paths; the static nested-interrupt audit
still governs unexercised combinations. The final screen was Home with Hacker
selected and the original active Pager receiver and mute state restored.

## Limits and local evidence

These checks cover the tested handset and ambient conditions. They do not
establish calibrated RSSI, receiver sensitivity, short-burst detection rates,
battery life, complete E1M1 play-through or independently matched pager decoding.
The reference SDR remained paused. No test keyed the transmitter.

The old bench-only background recording pipeline was stopped cleanly for the
installation and remains paused; it is not suitable for this smaller user build.
The local acceptance directory contains installation logs, private captures,
settings comparisons and the hardware lease record.
