# Project status

Last reviewed on 2 December 2026. The originating handheld build used Ferrite v0.9.9, revision `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`. The bench observations below belong to that modified build. Current community and game artifacts have a separate [build verification record](verification.md).

## Current implementation

The [handset verification record](handset-verification.md) covers installation,
personal artwork/palette restoration, game controls and survey capture. Its
limited live observations do not replace the independent decoder comparisons below.

The community branch adds [interruption-safe reception and receive diagnostics](reception-reliability.md), [bounded channel surveys and observation records](survey.md), [JSONL/CSV companion capture](survey-companion.md), and an [optional compact E1M1 player](radio-game.md). It also reduces startup and decoder stack temporaries and makes nested interrupt stack checking a packaging requirement.

Normal user builds now expose [passive reception-quality screens](reception-quality.md).
Surveys retain 32 sequential passes in a bounded channel waterfall, and private
repeater tables use lossless field dictionaries where beneficial. These changes
provide diagnostics and display history; they do not establish improved live
pager decoding.

The recorded Signals build passed its selected host/simulator suites, ARM resource
audits and flash dry run. It is now installed, with settings and Hacker theme
retained. See the [build verification](signals-verification.md) and subsequent
[handset acceptance](signals-handset-verification.md). The latter still records
ADC rail events and leaves independent pager accuracy open.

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
| BPSK31 and RTTY | Receive-only decoder, menu and VHF/UHF routing tests passed on the host. | Record separate over-the-air evidence per mode and band before extending the claim. |
| Build and profiles | Three profiles at `206cfcb` passed the recorded host, ARM and packaging checks. The later private Signals user build has separate build and bounded handset evidence, including preservation of its operator assets. | Revalidate neutral and selected optional profiles on the exact final merged source; earlier hashes and private-profile margins do not validate the new release matrix. |

## Release and CI status

At the 2 December 2026 release audit, the GitHub repository was private, with no
pull requests or releases. Remote `main` was `b1f739a337b672bf28ff2fdef979a3c36751b610`.
The [reviewed successful CI run](https://github.com/amirhadzi/rt950-community/actions/runs/46897586321)
tested that revision's original neutral job. It predates the reception-integrity,
survey, game, quality and packing changes described above. The expanded workflow
is configured in the local source but has not yet supplied current-candidate
GitHub CI evidence.

The final release gate remains open while the key-tone continuity and normal-build
ADC diagnostic work is integrated. Freeze that source, run the selected host and
simulator suites, ARM flash and nested-stack audits, packaging checks and flash
dry runs for each release profile, then record its commit, build ID, image hash
and limits. Neutral defaults and original game fixtures need their own results;
the private operator image remains a separate local check. A release may include
only the variants that have completed this matrix. See the accountable local
[work items](work-items.md#final-release-matrix-and-publication--codex-root).

## Measurement limits still open

The recorded 20-second audio, 30.2-second steady reception and roughly 65-second
survey checks establish only their stated intervals and configurations. They do
not establish sustained throughput, display rate, battery runtime or independently
matched decoding. Navigation tones and intentional route changes must be separated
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

These issues already exist and were open and unassigned at the 2 December 2026
audit. Local implementation owners and acceptance checks are in
[work items](work-items.md); they are not GitHub assignments or closure claims.

| Issue | Remaining acceptance |
| --- | --- |
| [#1 — Independently matched live pager pages](https://github.com/amirhadzi/rt950-community/issues/1) | Compare complete same-transmission handset and reference-receiver pages per protocol, report aggregate matches and losses, and keep traffic contents private. Header counts alone do not close this issue. |
| [#2 — Clean community build and private profile boundary](https://github.com/amirhadzi/rt950-community/issues/2) | Reproduce the final source with neutral defaults and a synthetic override, verify source/asset isolation, audits and dry run, and record exact artifact identities. Historical/private build results do not close the current-source gate. |
| [#3 — Companion pager status with synthetic traffic](https://github.com/amirhadzi/rt950-community/issues/3) | Reproduce pager transport/status and complete-page distinctions with synthetic POCSAG/FLEX replies, including a header without a page. Survey JSONL/CSV capture is a separate feature. |
