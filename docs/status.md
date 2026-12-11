# Project status

The 11 December 2026 update prepares `v0.3.0-experimental` for community
D-STAR reception testing. Its [neutral build verification](dstar-community-release.md)
and [test guide](dstar-community-testing.md) distinguish offline checks from
the outstanding handset work in [issue #16](https://github.com/amirhadzi/rt950-community/issues/16).

The earlier reception-release status was reviewed on 3 December 2026. That firmware validation was
completed on 2 December 2026 for implementation
`8a0c2b86fd3b414684ced682f99d7192c10af2d4`, based on Ferrite v0.9.9 revision
`6dfee849f9b43fed4978e9ded2ab74854a9b57b1`. Its three-profile matrix and matching
neutral CI artifacts are recorded in [build verification](reception-update-verification.md).
Historical bench observations below retain their original scope.

## Current implementation

The current [handset verification record](reception-update-handset.md) covers
installation, settings preservation and bounded reception checks. Earlier
[installation and game evidence](handset-verification.md) remains historical.
Neither replaces the independent decoder comparisons below.

The community branch adds [interruption-safe reception and receive diagnostics](reception-reliability.md), [bounded channel surveys and observation records](survey.md), [JSONL/CSV companion capture](survey-companion.md), and an [optional compact E1M1 player](radio-game.md). It also reduces startup and decoder stack temporaries and makes nested interrupt stack checking a packaging requirement.

Normal user builds now expose [passive reception-quality screens](reception-quality.md).
Surveys retain 32 sequential passes in a bounded channel waterfall, and private
repeater tables use lossless field dictionaries where beneficial. These changes
provide diagnostics and display history; they do not establish improved live
pager decoding.

The 2 December normal TX game image was build `b0097b0b553cbf64`, with all 424
settings bytes and the selected Hacker theme retained. Its verified assets
include the original boot picture, all 704 repeaters and the opening-area game.
It has 26 KiB free application flash. The earlier
[Signals build](signals-verification.md) and its 29 KiB margin are historical.

The current development branch includes the active-memory APRS routing fix and
[a recorded APRS field comparison](aprs-field-validation.md). Six live frames
were received with squelch open; three packets were independently decoded
from two recordings of the same receiver. Normal squelch acquisition still needs a controlled
comparison using the same transmitted packet.

[Optional D-STAR and C4FM receivers](digital-metadata.md) add CRC-checked radio
headers and FICH metadata. They do not decode speech or transmit digital modes.
Their host tests and handset validation have separate scopes; a nearby repeater
listing or an RSSI reading is not a protocol decode.
The [3 December digital build record](digital-reception-verification.md) covers
the installed development build `471848945a9b39f7`, its preserved custom assets,
resource checks and bounded live tests. This private TX build omits the game
and has 42 KiB free application flash. It is separate from the published release
and the earlier game image above.
The new build also received one APRS frame during a 120-second observation with
open squelch and USB audio off. Offline C4FM replay recovered 232 CRC-valid FICH
records from three independently published I/Q examples. These checks do not
establish over-the-air C4FM reception through the handset.

On 5 December 2026 the digital voice work was closed and replaced by a data
display. Decoded C4FM speech is intelligible on the handset, and the raw
receiver audio shares one analogue node with it, so the two cannot be
separated in software; see [digital voice limits](digital-voice-limits.md).
The optional [C4FM station data](c4fm-station-data.md) build shows source,
destination, repeater and position from the Fusion data channel instead, with
the speaker muted. Its decoder passes on a published off-air recording on the
host, clean and through a model of the handset's audio path. A personal-profile
image is installed on the handset; a live over-the-air decode through the
handset is not yet established.

The 11 December development work adds optional [D-STAR station data](dstar-station-data.md):
callsigns, a 20-character message and checked D-PRS or NMEA positions. It uses
a bounded receiver with compensation for a model of the handset audio path.
The offline checks cover complete packets, interrupted records, clock drift,
late entry and reacquisition after noise. It remains receive-only, with no
voice codec. There is no known live D-STAR test signal yet; model results do
not establish reception through the handset. The [public build record](dstar-community-release.md)
covers the neutral image and its narrow remaining stack margin. The separate
[personal build record](dstar-station-verification.md) remains local-image evidence.

The current update reduces pager interruptions from navigation tones, exposes
[bounded raw ADC measurements](adc-diagnostics.md) and
[FLEX decode-stage attempts](flex-stage-diagnostics.md), and supports both
polarities in the calibrated FLEX fallback. Synthetic tests and resource gates
pass; independently matched live pager accuracy and the cause of raw rail
events remain open.

The game uses an original engine with privately imported map/art assets. The public source and CI fixture contain original test artwork only. Surveys remain sequential receiver measurements, with explicit acquisition times and gaps; they do not provide wideband I/Q capture. These implementation and build checks do not extend the historical live reception claims below.

## Verification evidence

| Evidence level | What establishes it |
| --- | --- |
| Host fixture | A deterministic synthetic waveform or sequence passes the decoder assertions on the host. |
| Handset screen, synthetic input | A known test enters a stated point in the handset receive chain, produces a new page event, and the actual LCD renders the expected content. |
| Live header | The handset detects over-the-air framing. Record the protocol, receive path, increment in the relevant counter and elapsed time. |
| Live displayed page | The handset queues a fresh nonempty event from the live receive path and the LCD renders the same event. |
| Independently matched live page | A second receiver records the same transmission. Independently decoded address, function or format, and displayed body all agree for that event. Report the matched count publicly. |

| Mode or component | Established | Open check |
| --- | --- | --- |
| FLEX 1600/2 | A known synthetic ADC waveform reached the handset Pages screen. In two separate live runs with a directional antenna, the handset validated 7 frame information words in 180 seconds and 10 in 300 seconds. It queued zero live pages in either run. In the first run, an independent SDR recovered two complete pages with valid message checksums, both missed by the handset. | Establish where page recovery fails after the header, then verify a complete live page on the handset against the same transmission on the SDR. |
| POCSAG 1200 | Known FIFO and ADC fixtures reached the physical screen. In a 130-second live run, the handset recorded one FIFO sync and 238 words. A fresh ten-character event rendered on the LCD, and the queue dropped 66 candidate events. A separate handset event coincided with independently observed POCSAG framing. Neither event has an independently matched full body. | Obtain an exact same-transmission comparison for a displayed page and investigate the queue drops. |
| C4FM station data | Host fixtures pass for the data channel, the field gathering and the position decode. On a published off-air recording, 86 of 86 data units pass their CRC, and the complete firmware chain recovers source, destination and position through a model of the handset's audio path. The handset page opens, listens and stayed empty through five minutes of noise. | Decode a known live transmission through the handset and compare its displayed callsign with the transmitter's own setting. Confirm the position block on a second transmitter model. |
| C4FM speech | Intelligible on the handset with the leak canceller; raw receiver audio remains level with the voice. Closed: see [digital voice limits](digital-voice-limits.md). | None in software. |
| BPSK31 and RTTY | Receive-only decoder, menu and VHF/UHF routing tests passed on the host. | Record separate over-the-air evidence per mode and band before extending the claim. |
| Build and profiles | Three profiles at `8a0c2b8` passed the full selected pipeline. The neutral `tx-bench` and `rx-game` firmware hashes match successful GitHub CI and are now published; the private normal TX game package preserves its selected assets. | Complete remaining issue acceptance separately. Other profile/feature combinations need their own exact-source resource and packaging checks. |

## Release and CI status

The firmware repository is public. [PR #4](https://github.com/amirhadzi/rt950-community/pull/4)
was merged into `main` as `f1dc2715182d1a2b8e938f8d93652d8b3ac42a03` on
3 December 2026. The canonical
[v0.1.0-experimental release](https://github.com/amirhadzi/rt950-community/releases/tag/v0.1.0-experimental)
is published at that commit with the two neutral firmware packages, source
archive, manifest, checksums and required notices. This is an experimental
prerelease; publication does not establish new reception or hardware results.

[CI run 46992597397](https://github.com/amirhadzi/rt950-community/actions/runs/46992597397)
passed at `8a0c2b86fd3b414684ced682f99d7192c10af2d4`; both neutral `.ffw` hashes
match the independently completed local builds. The exact IDs, test-execution
counts and budgets are in [current verification](reception-update-verification.md).
The older CI run at `b1f739a` no longer represents current-candidate evidence.

The local matrix also passed for the private normal TX game profile. Its assets
and image remain local. Host golden fixtures use neutral inputs; selected-profile
storage tests, ARM packaging, asset checks and dry runs use the exact operator
inputs. The neutral bench image has zero spare application flash blocks and
84 bytes of additional stack margin beyond the unchanged 1,088-byte reserve.
Remaining acceptance is tracked in
[work items](work-items.md#final-release-matrix-and-publication). Publication has
not closed the independent field-validation or profile-boundary issues.

The [v0.2.0-experimental prerelease](https://github.com/amirhadzi/rt950-community/releases/tag/v0.2.0-experimental)
adds one neutral `tx` image with `--dv-metadata --c4fm-data --clock-mhz 144`.
It was built locally with the full selected pipeline. The handset check used a
personal-profile image of the same source and options, not the neutral file.

Users can follow [Getting started](https://github.com/amirhadzi/rt950-web/blob/main/docs/getting-started.md)
and the [web flasher guide](https://github.com/amirhadzi/rt950-web/blob/main/docs/web-flasher.md),
then open [RT950 Web](https://amirhadzi.github.io/rt950-web/). The web client is
maintained in its own repository. USB and Bluetooth control were reported
successful on 3 December 2026; physical browser flashing remains unverified.

## Measurement limits still open

Earlier short audio, steady-reception and survey checks establish only their
stated intervals and configurations. New bounded tests are recorded separately
in [current handset evidence](reception-update-handset.md). Physical pixels,
display rate, battery runtime and independently matched decoding remain
unverified. Navigation tones and intentional route changes must be separated
from steady-state losses when comparing receiver runs. Surveying visits channels
sequentially and does not preserve uninterrupted dedicated-pager coverage.

A longer comparison must record elapsed time, receiver configuration, counter
deltas, resets and queue loss, with a reference receiver for decode accuracy.
Use successive counter windows across long runs; wrapping totals and a reboot
must not become a single apparent rate. Battery measurements also need controlled
backlight, audio, receiver load and power/charging conditions. A short percentage
change is not a battery-life result. The cause of persistent raw ADC rail events
remains open; those totals alone are neither a channel clipping percentage nor
a bit error rate.

## Workstreams

| Workstream | Scope |
| --- | --- |
| Pager and other digital modes | Receive routing, decoder behavior, user controls and synthetic regression fixtures. |
| Profiles and builds | Pinned upstream inputs, public defaults, private operator overrides and image verification. |
| Companion tools | Host-side controls, serial protocol, synthetic status displays and privacy-preserving result export. |
| Field validation | Reference-receiver timing, independent comparisons, handset display checks and the hardware lease. |

## Existing GitHub issues

The original issues below remained open and unassigned at the 3 December 2026
publication check. Their acceptance checks are retained in [work items](work-items.md).
The publication and user-guide work is tracked separately in
[#10](https://github.com/amirhadzi/rt950-community/issues/10).

| Issue | Remaining acceptance |
| --- | --- |
| [#1: Independently matched live pager pages](https://github.com/amirhadzi/rt950-community/issues/1) | Compare complete same-transmission handset and reference-receiver pages per protocol, report aggregate matches and losses, and keep traffic contents private. Header counts alone do not close this issue. |
| [#2: Clean community build and private profile boundary](https://github.com/amirhadzi/rt950-community/issues/2) | Current neutral local/CI artifacts and the local private profile are verified, and the neutral release is published. Reconcile this evidence with the issue's remaining synthetic-override and source/privacy acceptance before closure. |
| [#3: Companion pager status with synthetic traffic](https://github.com/amirhadzi/rt950-community/issues/3) | Reproduce pager transport/status and complete-page distinctions with synthetic POCSAG/FLEX replies, including a header without a page. Survey JSONL/CSV capture is a separate feature. |
