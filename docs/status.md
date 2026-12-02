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

The integrated build passed its selected host/simulator suites, ARM resource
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
| Build and profiles | The originating configuration passed slowcheck, stackcheck and a flash dry run. Its image embedded all 704 records from its local repeater table. | Verify the clean community checkout and its default synthetic or empty data configuration. |

## Workstreams

| Workstream | Scope |
| --- | --- |
| Pager and other digital modes | Receive routing, decoder behavior, user controls and synthetic regression fixtures. |
| Profiles and builds | Pinned upstream inputs, public defaults, private operator overrides and image verification. |
| Companion tools | Host-side controls, serial protocol, synthetic status displays and privacy-preserving result export. |
| Field validation | Reference-receiver timing, independent comparisons, handset display checks and the hardware lease. |

## Initial GitHub issues

These are issue drafts. Assign one owner when each issue is claimed. Use issue numbers after creation.

### Verify independently matched live pager pages

**Workstream** — Field validation with pager decoder support.

**Body** - For FLEX, locate the first failure between a validated frame information word and a queued page. During one paired watch the SDR decoded two complete checksum-verified pages and the handset missed both. For POCSAG, compare a fresh event rendered on the handset with a complete body independently decoded from the same transmission. Reserve the bench under the hardware lease before starting. Record start/end time, mode, hardware counters, new LCD event count, queue drops and independently matched page counts. Keep content and fingerprints private. Close when a full live page for each protocol matches across receivers, or split the outstanding protocol into a linked issue with its evidence.

### Verify the clean community build and private profile boundary

**Workstream** — Profiles and builds.

**Body** — From a fresh checkout, apply the overlay to the pinned upstream revision, build the default profile, run decoder and routing tests, and verify the ARM slowcheck, stackcheck and flash dry run. Repeat with a synthetic override. Check that the default image contains no personal artwork, radio identity, real repeater database or recorded traffic. Record the commands, toolchain, profile names, and image digest. Close when another contributor can reproduce these checks without private inputs or physical hardware.

### Verify companion pager status with synthetic traffic

**Workstream** — Companion tools.

**Body** — Exercise the companion's pager status and event handling against deterministic synthetic POCSAG and FLEX replies. Distinguish transport loss, FIFO or audio activity, and a complete displayed page. Add a regression check for reporting a header without a page and for displaying a known synthetic page. Close when the tests and reproduction steps run without a handset or private recordings.
