# C4FM speech development

The offline Fusion DN/V/D2 decoder produces intelligible speech. The operator
confirmed both the first reference rendering and the lighter quality-one
rendering by listening. Host decoding of separate handset RF recordings also
produced recognisable speech. The installed adaptive speech build processed all
420 injected units in the first fixture and the expected 279 of 290 in the
second, with nonzero PCM and fresh DAC DMA activity. The playback-gain build
plays the known reference intelligibly during a controlled ordinary-FM carrier
test with the transmitter microphone disconnected. The same reference is
masked by noise during a C4FM carrier, and intelligible live C4FM reception
remains unresolved. This work does not add digital transmission.

## Supported input

The optional C4FM payload receiver accepts complete frames after a CRC-valid
FICH. For communication frames with data type 2, it extracts five 49-bit AMBE
units. Each unit represents 20 ms of speech. It checks fixed padding and applies
majority decisions to repetition-protected bits. The voice payload has no
separate CRC; a valid FICH does not prove that every voice bit is correct.

The [host tool](../tools/c4fm-voice/README.md) renders these units to a private
8 kHz mono WAV. Missing units, missing frames and gaps between transmissions
produce silence and reset prediction. Missing units at the end of the final
frame are padded too. Bad padding and nonfinite output are suppressed. An
explicit limiter bounds the PCM output.

V/D1, full-rate Fusion, D-STAR speech, callsign extraction and WIRES-X are not
implemented by this speech path.

## Offline evidence

Two independently published I/Q examples were converted to 24 kHz discriminator
PCM. Their provenance and conversion limits are in the
[metadata verification record](digital-reception-verification.md). These are
published examples; this work does not establish their physical off-air origin
or a known total transmitted-frame count.

| Example | Voice units | Output length | Units silenced for bad padding | Codec-flagged units | Nonfinite units | Limited samples |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First DN example | 420 | 8.4 s | 1 | 0 | 0 | 17 |
| Second DN example | 290 | 5.8 s | 7 | 11 | 0 | 0 |

These measurements use the reviewed host renderer at its default gain of two.
The listening confirmation applies to the first independently extracted
reference WAV, rather than every subsequent rendering or a handset speaker.

A separate floating-point demodulator and payload extractor provided a
crosscheck. The final Rust extractor differs from it by three payload bits in
the first example and thirteen in the second. Neither implementation supplies
independent ground truth for those uncertain bits. The second example also
contains a truncated initial frame, which is discarded rather than treated as a
complete payload.

Received speech, payloads, recordings and automatic transcripts remain private.
Public tests use generated data.

## Codec and checks

The codec derives from the original ISC-licensed mbelib revision
`9a04ed5c78176a9965f3d43f7aa1b1f5330e771f`. Its source notices and upstream patent
notice are retained. The optional [umvoice crate](../overlay/digimodes/umvoice/README.md)
uses fixed caller-owned storage, per-instance random state and bounded output.
The handset variant uses single-precision math and oscillator recurrence to
reduce synthesis work. It needs no heap allocation.

The host renderer has nine passing validation, ordering, timing, concealment
and output-bound tests. A separate ASan/UBSan run exercised the host C bridge
with 20,000 generated valid units plus malformed argument cases. The native
codec's original six Rust tests, strict Clippy check and a separate sanitizer run over
12,048 generated units passed. These checks establish software behavior for the
tested cases, not radio sensitivity or real-time performance.

The original native codec state occupied 4,136 bytes. A standalone Cortex-M4F link,
including math/runtime support and a small proof entry point, occupied 26,140
bytes of code and 104 bytes of initialized data. Those figures are not the
incremental cost of the final firmware. The complete image still needs its own
flash-placement, static RAM, nested-stack and runtime timing checks.

## Handset work

The [bounded RX audio probe](rx-audio-probe.md) checks whether local DAC and
speaker activity disturb the capture path. Native speech must preserve ADC
capture, keep the microphone-injection pin low, arbitrate tones and playback,
and discard queued speech when the source changes or PTT is pressed.

A known-payload USB test can establish the handset codec, scheduling and speaker
path. It must report test input separately from RF input. It cannot establish
over-the-air reception. Earlier metadata field results remain attached to their
original build ID.

## Installed isolation probe, 3 December 2026

Private build `40470fdbffbf2111` adds the bounded audio probe to the metadata
firmware. It does not contain native speech. Its full verification completed
32 Rust suites with 1,582 passing test executions and 45 Python tests, followed
by ARM, flash-placement, nested-stack, package and backup-aware dry-run checks.
The package SHA-256 is
`94b0b84164cde9f4988f7c9b7ef12fa91d6e1b812086e6c1eedd1d1f531aec6e`.

| Resource | Probe build |
| --- | ---: |
| Packaged application image | 996,352 bytes |
| Application flash remaining | 39,936 bytes |
| Fast flash | 205,288 of 217,088 bytes |
| Static RAM | 72,064 bytes |
| Stack region | 26,240 bytes |
| Nested stack bound | 24,364 bytes |
| Reserve / additional margin | 1,088 / 788 bytes |

Installation and readback succeeded. All 424 settings bytes, the saved channel
and APRS settings matched their pre-installation records, and theme 3 remained
selected. Package checks retained all 24,499 original boot-picture bytes and
704 repeater records. This is asset verification, not a fresh visual inspection
of the boot animation.

Three receive-only probe runs lasted 800, 800 and 801 ms. Their USB recordings
had zero lost blocks or sequence discontinuities; no missed ADC halves were
reported. Each run exercised baseline, DAC with amplifier off, and DAC with
amplifier on. The channel and settings were restored, with the radio on Home
and the cable closed.

The low-level 1 kHz component was not consistently above neighboring noise in
the recordings. This result does not establish isolation at speech amplitude
or prove that the speaker output is intelligible. USB audio has stream gain,
filtering and mu-law companding, and its sample/command bracket was 32 ms.
Native speech timing and a controlled on-air transmission remain open checks.

## Native speech build, 3 December 2026

Private experimental build `64cb0679c5d04ef0` enables `hacker`, `dv-metadata`,
`rx-audio-probe` and `c4fm-speech`. Its full verification passed 36 Rust suites
with 1,613 test executions and five Python suites with 45 test executions,
followed by ARM, flash-placement, nested-stack, packaging and backup-aware
flash dry-run checks.

The retained ELF's codec objects were matched through Cargo dependency
fingerprints and archive contents. Its reachable C call graph contains 34
functions, with a deepest stack bound of 1,800 bytes. The complete firmware
passes the nested-stack check with the reserve below. These static checks do
not establish handset execution time.

| Resource | Native speech build |
| --- | ---: |
| Packaged application image | 1,032,192 bytes |
| Application flash remaining | 4,096 bytes |
| Fast flash | 239,764 of 245,760 bytes |
| Static RAM | 72,364 bytes |
| Stack region | 25,940 bytes |
| Nested stack bound | 24,416 bytes |
| Reserve / additional margin | 1,088 / 436 bytes |

Package SHA-256:
`28c145927f7ea8b38c8997bc63bca49bb111b81f7d7556350e1786e52b23b8ee`

ELF SHA-256:
`2b0e5908b489e2f783e05d9d823a99d16db9e9c441e1f4836603af73fc0495f2`

Installation and readback succeeded. All settings bytes, the saved channel and
APRS settings matched, with theme 3 selected and the radio on Home. Package
checks retained all 24,499 original boot-picture bytes and 704 repeater records.
This verifies the assets and selected theme, not a fresh visual inspection of
the boot animation.

### First native timing result

A USB injection attempt sent 84 batches representing 420 speech units. The
radio accepted five units and processed one before the timing guard stopped
the session. That first synthesis took 11,889 microseconds, exceeding the
4,000-microsecond synthesis limit. The budget counter increased by one.
Command acknowledgements only confirm queued commands, so the 84 replies
must not be treated as 420 accepted units.

The ready and final snapshots both reported 120 MHz with an unchanged clock
switch count. The measured failure therefore occurred at the normal processor
speed. No queue overflow, underrun or ADC/DAC late-counter increment was
recorded. A zero ADC late count does not prove the 8 ms service deadline: that
counter detects pending halves overwritten by a later interrupt.

This run did not establish native speech playback or intelligibility. The
timing guard remains enabled while codec performance is investigated. All
settings, channel and APRS bytes and the original cable baud were restored;
the radio returned Home and the port was closed. No RF transmission occurred.

A successful USB-fed test would still bypass RF reception and payload
extraction. Speaker intelligibility needs listening confirmation, and live
Fusion DN speech remains a separate controlled RF test.

## Optimized native speech, 4 December 2026

Private build `43d4db6ca39e5d27` uses quality 1 synthesis, with only the
synthesis translation unit compiled at `-O3`. The parameter decoder and
bridge remain at `-Os`; fast-math is disabled. The operator confirmed that
the optimized offline reference sample was intelligible. This is an offline
listening result, not confirmation of handset playback.

The full build passed 36 Rust suites with 1,613 test executions and five
Python suites with 45 tests, plus ARM, flash-placement, nested-stack,
packaging and backup-aware dry-run checks. The retained native call graph
passed its strict audit with a deepest C stack bound of 1,800 bytes.

| Resource | Optimized speech build |
| --- | ---: |
| Packaged application image | 1,033,216 bytes |
| Application flash remaining | 3,072 bytes |
| Fast flash | 240,772 of 245,760 bytes |
| Static RAM | 72,364 bytes |
| Stack region | 25,940 bytes |
| Nested stack bound | 24,416 bytes |
| Reserve / additional margin | 1,088 / 436 bytes |

Package SHA-256:
`2d4188cdfa5aefc08d0c4668cb7f0609470a113ffd62e6e90ebdd50db98ab8c8`

Installation and readback succeeded. Settings, channel and APRS records
matched their saved bytes, with theme 3 selected. Package checks retained
all 24,499 original boot-picture bytes and 704 repeater records.

The next USB injection attempt accepted ten units and processed six before
the unchanged timing guard stopped playback. The maximum whole-unit
synthesis time was 5,494 microseconds, still above the 4,000-microsecond
limit. The budget counter increased by one; no overflow, underrun, ADC late
or DAC late increment was recorded. The processor remained at 120 MHz.

This establishes reduced execution time for the tested units, but does not
establish sustained handset speech. All settings, channel, APRS and cable
baud were restored, the radio returned Home, and the port was closed. No RF
transmission occurred. Work now splits synthesis into bounded stages while
retaining the timing guards; subsequent slice timings must not be compared
to these whole-unit timings as if they measured the same operation.

## Staged native speech, 4 December 2026

Private build `2818f00b6d1ab4ab` separates parameter preparation from bounded
four-harmonic synthesis steps. The 4,000-microsecond synthesis and
6,500-microsecond complete ADC-wake limits remain enabled. A unit can span
several wakes; `max_us` now measures cumulative synthesis within one wake.

The exact image passed 36 Rust suites with 1,623 test executions and five
Python suites with 57 tests, plus ARM, flash-placement, package and
backup-aware dry-run checks. The native audit covers all three linked C
entrypoints. Its deepest bound is 1,784 bytes. The stack checker now accounts
for bounded UI recursion and context-dependent paths; earlier stack figures
above used the older analysis and are not current clearance evidence.

| Resource | Staged speech build |
| --- | ---: |
| Packaged application image | 1,034,240 bytes |
| Application flash remaining | 2,048 bytes |
| Fast flash | 241,092 of 245,760 bytes |
| Static RAM | 72,372 bytes |
| Stack region | 25,932 bytes |
| Nested stack bound | 24,504 bytes |
| Reserve / additional margin | 1,088 / 340 bytes |

Package SHA-256:
`eb598e74e4bea4ecd66e0b2477b94fc1662a512332b6faa84fe3c20b1138c3f5`

Installation and readback succeeded. Settings, channel and APRS bytes
matched, with theme 3 retained. Package verification preserved all 24,499
original boot-picture bytes and 704 repeater records.

The first injected 420-unit clip accepted 419 units and decoded 326, with
one overflow and 26 underruns. No codec-budget, ADC-late or DAC-late increment
occurred. Maximum synthesis work per wake was 3,638 microseconds.

A repeat used the host's high-resolution performance counter and rechecked
absolute send deadlines after sleeping. All 420 units were accepted with no
overflow, but only 318 decoded, with 27 underruns. Maximum host send lateness
was 1.33 milliseconds. Budget and ADC/DAC late counters again stayed clear.
The synthesis maximum remained 3,638 microseconds; that maximum is sticky
across sessions, so it does not identify this repeat's individual slice times.

These runs establish improved bounded execution on this fixture, but fail
the continuous-playback acceptance check. An underrun currently clears queued
compressed units and partial synthesis. The repeat shows that loss at input
acceptance is not required for the continuity failure. Scheduling, PCM reserve
and the timing of DAC refills remain under investigation; a clean USB feed
alone does not validate sustained speech or RF decoding.

Both runs restored settings, channel, APRS and cable baud, returned Home and
closed the port. No RF transmission occurred. The second reference clip and
live RF speech tests remain gated on a complete first-clip playback result.

## Buffered speech, 4 December 2026

Private build `6593e5f7ee0f9c7c` retains one completed frame in the codec's
existing float workspace and waits for three completed frames before starting
the DAC. Encoded input is released after preparation, and seven packed queue
entries replace the old sample-clock scheduling fields. Playback service and
publication now share the unchanged 4,000-microsecond work budget; the total
ADC-wake limit remains 6,500 microseconds.

The full image passed 36 Rust suites with 1,625 test executions and five Python
suites with 57 tests. Separate checks covered the actual firmware timing guards,
704 modeled cadence combinations, and 4,806 exact codec comparisons. The four
linked native entrypoints passed the strict call-graph and stack audit. Modeled
stage costs are not handset timing measurements.

| Resource | Buffered speech build |
| --- | ---: |
| Packaged application image | 1,034,240 bytes |
| Application flash remaining | 2,048 bytes |
| Fast flash | 241,460 of 245,760 bytes |
| Static RAM | 72,364 bytes |
| Stack region | 25,940 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 340 bytes |

Package SHA-256:
`a07133c9692305f8f1f00432a02c4140c3fc038371d5f759e7c3912b7c87505e`

Installation and readback succeeded, preserving settings, channel, APRS and
theme 3. The package retained all original boot-picture bytes and repeater
records.

The same 420-unit injected clip accepted every unit with no overflow. It
decoded 374 units, with 12 underruns and no codec-budget, ADC-late or DAC-late
increment. Maximum combined work per wake was 3,633 microseconds. Host send
lateness stayed below 1.4 milliseconds. This improves continuity but still
fails the complete-playback check. The unchanged limits were not relaxed.

Settings, channel, APRS and cable baud were restored, the radio returned Home,
and the port was closed. No RF transmission occurred. Further diagnostics will
measure input arrival and work on the radio before choosing another buffer or
codec change. The second clip and live RF speech remain unverified.

## Instrumented playback, 4 December 2026

Private build `6030fdcfcd873290` adds the bounded
[speech timing probe](c4fm-speech-probe.md). Playback rules, codec quality,
buffers and timing limits are unchanged. The exact image passed 36 Rust suites
with 1,630 test executions and five Python suites with 57 tests, plus the ARM,
native-code, stack, packaging and backup-aware dry-run checks.

| Resource | Instrumented speech build |
| --- | ---: |
| Packaged application image | 1,035,264 bytes |
| Application flash remaining | 1,024 bytes |
| Fast flash | 242,252 of 245,760 bytes |
| Static RAM | 72,476 bytes |
| Stack region | 25,828 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 228 bytes |

Package SHA-256:
`8624bea3c0b36dfb83b744b78bad948cf2c6b0db7531a02e84334104e30283ff`

Installation and readback succeeded. Settings, channel and APRS bytes matched,
with theme 3 retained. Package verification preserved all 24,499 original
boot-picture bytes and 704 repeater records.

The same injected clip accepted all 420 units and decoded 369, with 11
underruns. Overflow, rejected, codec-budget and ADC/DAC late deltas were zero.
Maximum combined work was 3,630 microseconds per wake. The frozen probe header,
layout, exact ELF provenance and session comparison passed. Its accounting
balanced: 369 completed units, nine interrupted units and 42 discarded encoded
units total 420. No completed retained frame was discarded.

Completed units took one, two and three elapsed ADC wakes in counts of 141,
161 and 67 respectively. Nine interrupted units occupied 24 wakes in total.
These aggregate counts do not show the order or duration of consecutive slow
units. Begin calls peaked at 2,302 microseconds and advance calls at 747.
There were 310 pending-stage admission stops and no begin deferrals. Nine
underruns had a working unit; one was empty. The last nonempty discard retained
two queued units, a working unit and no software PCM samples.

The longest measured DSP arrival gap between five-unit groups was 113 ms;
the largest within-group gap was 5.5 ms. All units were accepted without
overflow, so this grouping is valid. Arrival variation and groups of slower
units remain possible contributors. The counts identify loss during incomplete
processing, but do not establish the cause of every underrun or prove that
more buffering alone would solve it.

All settings, channel, APRS and cable baud were restored, Home was reached and
the port closed. No RF transmission occurred. This still fails complete
playback; speaker intelligibility, the second clip and live RF speech remain
separate outstanding checks.

## Zero-coefficient optimization, 4 December 2026

Private build `aef337a63ed1c22f` omits inverse-DCT terms whose coefficients are
explicitly zero. The unchanged and modified codecs produced identical status,
PCM and all 4,140 state bytes after each stage over 21,224 units. Separate
whole-PCM and float API comparisons each covered 4,806 units. Sanitizers and
11 codec tests passed. These comparisons establish equivalence for those inputs,
not a handset speed measurement.

The exact firmware passed the same 36 Rust suites with 1,630 test executions,
five Python suites with 57 tests, and full resource, native-code, package and
backup-aware dry-run checks. Final image, static RAM, fast flash and stack
figures are unchanged from the instrumented build above. Installation and
readback succeeded, with all custom assets and settings preserved.

Package SHA-256:
`8e275128fefaa36fc3fb05946bb39c76e35a1526c7cf31ecd0c08791ae3c144c`

| Injected first clip | Accepted | Decoded | Overflow | Underflow |
| --- | ---: | ---: | ---: | ---: |
| First attempt | 419 | 399 | 1 | 6 |
| Repeat | 420 | 414 | 0 | 3 |

Both attempts had zero rejected, codec-budget, ADC-late and DAC-late deltas.
Begin calls peaked at 1,338 and 1,415 microseconds, compared with 2,302 in the
instrumented baseline. Advance calls peaked at 753 microseconds. Combined
work maxima were 3,606 and 3,677 microseconds. These runs improve completion
counts but still fail the complete-playback check.

The first attempt's overflow invalidates interpretation of the modulo-five
arrival groups. The repeat had valid grouping and a largest DSP arrival gap
of 142 ms, with 5 ms within a group. All units were accounted for: 414 completed,
one interrupted and five discarded from the encoded queue. Its completed
one/two/three-wake histogram was 148/204/62. Two underruns were empty, including
the finite tail, and one had work pending. No completed retained frame was lost.
This supports investigating both input reserve and remaining synthesis work;
aggregate counters still do not correlate each underrun with a specific gap.

Both runs restored settings, channel, APRS and cable baud, returned Home and
closed the port. No RF transmission occurred. The second clip and RF listening
remain gated on complete first-clip playback.

## Encoded reserve and synthesis loads, 4 December 2026

Private build `434225eb2a26fe65` adds the
[encoded startup reserve](c4fm-speech-startup.md) and a narrowly scoped alias
contract in harmonic synthesis. The latter removes repeated parameter loads
while preserving PCM, status and all state bytes in the 21,224-unit host
comparison. Separate checks cover whole-frame APIs and 36 explicit voiced and
unvoiced transition cases. ARM synthesis stack use is unchanged.

The exact image passed 36 Rust suites with 1,633 test executions and five Python
suites with 57 tests, plus native-code, resource, packaging and backup-aware
dry-run checks. The actual firmware source also passed the timing-guard and
short-DMA-tail model. These checks do not establish handset continuity.

| Resource | Encoded-reserve build |
| --- | ---: |
| Packaged application image | 1,035,264 bytes |
| Application flash remaining | 1,024 bytes |
| Fast flash | 242,492 of 245,760 bytes |
| Static RAM | 72,516 bytes |
| Stack region | 25,788 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 188 bytes |

Package SHA-256:
`bdc6a71e281c02b9ea93fddca8673fb77e04f681d048ea7f9032ed1915db4d7a`

Installation and readback succeeded. Settings, channel, APRS and theme 3 were
preserved; package checks retained all boot-picture bytes and repeater records.

The first injected clip accepted 420 units and decoded 412, with zero overflow,
rejections, codec-budget or ADC/DAC late increments. Two underruns occurred:
one empty tail and one with work pending. Frozen accounting was exact: 412
completed, one interrupted and seven discarded encoded units. The last loss
had seven queued units, work pending and no software PCM. No retained ready
frame was discarded. This still fails complete playback.

The largest valid batch arrival gap was 120.5 ms, with 5 ms within a batch.
Begin and advance calls peaked at 1,414 and 736 microseconds; combined work
peaked at 3,628. The one/two/three-wake completion histogram was 152/215/45.
No non-tail empty underrun occurred in this run. The remaining loss happened
with input available, but these aggregate measurements do not show its temporal
sequence or establish a worst-case execution bound.

All records and cable baud were restored, the radio returned Home and the
port closed. No RF transmission occurred. Further codec work is needed before
advancing to the second clip or live RF speech testing.

## Hardware square roots and complete first clip, 4 December 2026

Private build `7c1715dcf4838eaf` replaces quarter powers of positive normal
values with two hardware square roots. Other values retain the original
library operation. The two reference clips retain identical PCM16 output;
the broader generated corpus has at most one PCM count of difference in 224
samples. Status, random-state progression and staged control flow agree across
21,224 units. Exceptional-value, rounding-mode and sanitizer checks passed.

The exact image passed 36 Rust suites with 1,633 test executions, five Python
suites with 57 tests, and the full resource, native-code, packaging and
backup-aware dry-run checks. It runs at the existing 120 MHz setting.

| Resource | Hardware-square-root build |
| --- | ---: |
| Packaged application image | 1,035,264 bytes |
| Application flash remaining | 1,024 bytes |
| Fast flash | 242,532 of 245,760 bytes |
| Static RAM | 72,516 bytes |
| Stack region | 25,788 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 188 bytes |

Package SHA-256:
`6b52ec635637641001e108bd8fbacc0a771ae93f325d42aba126366f89a558ec`

Installation and readback succeeded. All settings, channel and APRS bytes
matched, with theme 3 retained. Package checks preserved all 24,499 original
boot-picture bytes and 704 repeater records.

| Injected clip | Accepted | Decoded | Expected rejections | Lost units | Underruns |
| --- | ---: | ---: | ---: | ---: | ---: |
| First, 420 units | 420 | 420 | 0 | 0 | 1 empty tail |
| Second, 290 units | 290 | 269 | 11 | 10 | 1 pending, 1 empty tail |
| Second, repeat | 290 | 274 | 11 | 5 | 1 pending, 1 empty tail |

All three runs had zero overflow, codec-budget, ADC-late and DAC-late increments.
The first clip passed the complete injected-playback check. Its probe recorded
no discarded work, a one/two/three-wake completion histogram of 153/234/33,
and begin/advance maxima of 1,256/827 microseconds. Maximum charged work per
wake was 3,634 microseconds. Its longest valid batch arrival gap was 145 ms.

The second reference contains nine unsupported-tone and two erasure units.
The host codec rejects these same eleven units; they are not new radio errors.
Both attempts lost one working unit plus nine or four queued units at an
underrun. No completed retained frame was discarded. Frozen session accounting
balanced in every run.

The second clip's begin/advance maxima were 1,151/748 and 1,156/791 microseconds.
Its completion histograms were 95/178/7 and 97/179/9. Valid batch arrival gaps
reached 168 and 160 ms, despite host send lateness below 1.6 ms. These maxima
do not identify the timing of the shortage. The displayed combined-work maximum
was already present before these runs and is not a new per-run measurement.

The status bar's `spk` field indicates an external speaker-microphone accessory.
It does not report speech playback or amplifier permission. Historical private
reports named this field `bar_spk`; those values cannot establish audibility.

Each run restored settings, channel, APRS and cable baud, returned Home and
closed the port. No RF transmission occurred. The first passing clip is useful
progress, but the repeated second-clip loss prevents a reliable-playback claim.

## Passive C4FM observation, 4 December 2026

Separate 120-second receive-only observations on 145.6125 and 439.7125 MHz
found no valid C4FM header and no RF speech units. No coordinated transmission
was available, so this does not establish receiver sensitivity or a decoder
failure. USB audio streaming was disabled. Both observations restored the exact
settings, channel, APRS and cable baud, returned Home and closed the port.

## Deferred refill trial, 4 December 2026

Private build `51b855f97fc24e40` combines the
[bounded deferred refill](c4fm-speech-refill.md) with removal of constant-zero
cosine calls. The latter preserves PCM, status and all codec state bytes in
21,224 staged comparisons and 4,806 comparisons of each whole-unit API.
The C4FM screen now describes experimental DN speech; the D-STAR and
metadata-only builds retain their existing wording.

The exact build passed 36 Rust suites with 1,634 test executions and five
Python suites with 57 tests. The portable scheduler model separately passed
against the exact prepared source. Native-code, resource, packaging and
backup-aware dry-run checks passed. The clock remains 120 MHz.

| Resource | Deferred-refill build |
| --- | ---: |
| Packaged application image | 1,036,288 bytes |
| Application flash remaining | 0 bytes |
| Raw application / packaging padding | 1,036,136 / 152 bytes |
| Fast flash | 243,516 of 245,760 bytes |
| Static RAM | 72,516 bytes |
| Stack region | 25,788 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 188 bytes |

Package SHA-256:
`9dc746098b362069de6bdd9726d944c0a2e8c849aeb979958be149c67cb0dec9`

The protected copy and UART polling closure are integer-only and in fast
flash. Conservative instruction and bus allowances estimate a longest UART
service interval of 16.93 microseconds, or 33.87 with an additional factor of
two. The test connection's 230400-baud byte interval is 43.40 microseconds.
These are engineering estimates, not measured timing or formal worst-case
bounds. Operation at 921600 baud during deferred refill remains unverified.
Normal firmware does not expose the cable's hardware error counters, so
complete fixture delivery does not establish zero UART framing or overrun
events.

Installation and asset readback succeeded. Settings, channel, APRS and theme 3
matched their original records. Package checks preserved all original
boot-picture bytes and repeater records.

| Injected clip | Accepted | Decoded | Expected rejections | Lost units | Underruns |
| --- | ---: | ---: | ---: | ---: | ---: |
| First, initial attempt | 420 | 420 | 0 | 0 | 2 empty |
| First, repeat | 420 | 420 | 0 | 0 | 1 empty tail |
| Second | 290 | 272 | 11 | 7 | 1 pending, 1 empty tail |

All runs had zero overflow, codec-budget, ADC-late and DAC-late increments.
The initial attempt processed every unit but had an additional empty-queue
underrun; its maximum measured batch arrival gap was 210.5 ms. The repeat
passed complete playback with a 176.5 ms maximum gap. Neither run discarded
queued, working or retained ready frames.

The second clip still fails. Its accounting is exact: 283 completed units,
one interrupted unit and six discarded queued units total 290. The interrupted
unit had occupied two elapsed ADC wakes. The completed one/two/three-wake
histogram was 96/176/11; begin and advance maxima were 1,144 and 743
microseconds. Maximum batch spacing was 169 ms. The cumulative combined-work
maximum remained 3,642 microseconds from the first clip. This run does not
establish that deferred refill alone resolves the processing shortage.

Each attempt restored settings, channel, APRS and cable baud, returned Home
and closed the port. No RF transmission occurred. Speaker intelligibility and
live RF speech remain unverified; the operator's confirmation applies to the
offline quality-one recording.

## 144 MHz trial, 4 December 2026

Private build `fb84e5454807a2c2` uses the existing optional 144 MHz normal
clock configuration and version 2 of the discard probe. The low clock remains
24 MHz; this is not a permanently fixed clock. The probe retains the accepted
unit position at the last meaningful discard without increasing its 112-byte
allocation. Codec arithmetic, queue sizes and timing limits are unchanged from
the deferred-refill trial.

The exact build passed 37 Rust suites with 1,648 test executions and five
Python suites with 60 tests, including the clock-tree checks. The full native,
resource, packaging and backup-aware dry-run checks passed. The retained ELF,
linked codec objects and firmware feature fingerprint agree with the package.

| Resource | 144 MHz build |
| --- | ---: |
| Packaged application image | 1,036,288 bytes |
| Application flash remaining | 0 bytes |
| Raw application / packaging padding | 1,036,136 / 152 bytes |
| Fast flash | 243,540 of 245,760 bytes |
| Static RAM | 72,516 bytes |
| Stack region | 25,788 bytes |
| Nested stack bound | 24,512 bytes |
| Reserve / additional margin | 1,088 / 188 bytes |

Package SHA-256:
`dc18b90b04acaf358f526284ceda49967b56fc281d1afa130b3f2208e594ae49`

The exact compiled refill path retains its integer-only fast-flash placement
and stack frames. Allowing for the changed 36 MHz peripheral bus, the UART
service gap estimate is 14.86 microseconds, or 29.72 with a factor of two.
The complete masked copy estimate is 237.71 microseconds, or 475.42 with the
same factor. These remain engineering estimates rather than measured timings
or formal bounds. Speech with a 921600-baud cable link remains unverified.

See the [clock experiment](clock144-experiment.md) for hardware limits and
the RF and peripheral checks still required.

Installation and asset readback succeeded. All settings, channel and APRS
bytes matched, with the Hacker theme retained. The original boot picture and
repeater records passed package preservation checks. The handset reported the
expected build and 144 MHz normal clock.

| Injected clip | Accepted | Decoded | Rejected | Lost units | Underruns |
| --- | ---: | ---: | ---: | ---: | ---: |
| First | 420 | 420 | 0 | 0 | 1 empty tail |
| Second | 290 | 279 | 11 | 0 | 1 empty tail |

Both clips passed the complete injected-playback check. The harness also
requires the reference's exact decoded/rejected totals, not just their sum.
The second clip's aggregate rejection count agrees with the reference; the
handset counters do not identify each rejection's subtype.

All 710 units completed within one or two elapsed ADC wakes. First-clip counts
were 167 in one wake and 253 in two; second-clip counts were 114 and 176. There
were no working, queued or retained-ready discards, and frozen accounting and
session checks agreed. Overflow, codec-budget, ADC-late and DAC-late increments
were zero in both tests. The empty underrun at each finite recording's tail is
expected and did not discard work.

Begin/advance maxima were 979/628 microseconds for the first clip and 982/633
for the second. Valid batch gaps reached 112 and 134.5 ms respectively.
Cumulative charged-work maxima reached 3,510 then 3,520 microseconds. These
measurements cover two short recordings, not every possible speech sequence
or the additional work of receiving a valid RF transmission.

Both runs restored the exact settings, channel, APRS and cable baud, returned
Home and closed the port. No RF transmission occurred. The operator has
confirmed the offline quality-one WAV is intelligible; physical speaker
intelligibility and live RF speech remain separate, unverified checks.

Subsequent 120-second receive-only observations on 439.7125 and 145.6125 MHz
with this exact 144 MHz image found no valid C4FM header or RF speech units.
No coordinated signal was available. These observations therefore establish
neither reception success nor a sensitivity or decoder failure. They had no
codec-budget, ADC-late or DAC-late increments, used no USB audio capture, and
restored all original records and cable baud before closing the port at Home.

## Local RF controls, 4 December 2026

The operator supplied an FT-991A at a reported 5 W into a dummy load, with the
RT-950 receiving on its whip at 433.475 MHz. An initial split-frequency setup
selected a different transmit VFO; those early attempts are not evidence of
correctly transmitted C4FM. The operator subsequently confirmed split was off.

Ordinary FM voice was intelligible from the RT-950 speaker. A second ordinary
FM transmission was recorded with the C4FM receiver's Raw9 audio route active;
the operator also confirmed their words were intelligible in that recording.
Both recordings had zero reported USB block loss or sequence discontinuity.
This demonstrates useful received modulation reaches the digital audio input.
It does not establish accurate C4FM symbol levels or native digital speech.

A fresh, separate transmission reported as C4FM DN was then captured while
the RT-950 remained on Signals/C4FM. The 53.008-second capture contained 636,096
samples at 12 kHz in 3,313 blocks, with no reported missing blocks or sequence
discontinuities. The received level rose during the transmission, but the
handset accepted no RF speech units or valid FICH. Offline resampling to
24 kHz and replay also found no sync candidates or valid FICH. USB-only AGC,
filtering and mu-law encoding are part of this recorded path.

Raw ADC windows show lower-rail hits during both noise and stronger signals.
One ordinary FM voice window had no rail hits, while stronger Raw9 windows
had fewer hits than background noise. These observations do not establish
transmitter overload or a fault caused by the 144 MHz clock. Similar raw
asymmetry was recorded earlier at 120 MHz.

Some earlier observation windows were interrupted by screen or mode changes.
The private logger now records and stops on such a departure instead of
continuing to imply that C4FM acquisition remains active. Stopping restores
the saved channel and settings, which can return the display to the usual
APRS memory. The completed FM controls and final DN capture restored their
records and baud and closed COM. The RT-950 did not transmit.

Live C4FM speech is still unverified. The current investigation is the received
waveform and sync acquisition, before the successfully exercised native codec.
Actual recordings, station settings and setup photographs remain private.

An offline diagnostic subsequently recovered valid DN headers from that same
recording. A fixed five-tap equalizer was fitted using only the middle 16
symbols of one known 20-symbol sync pattern. All input samples used in the
fit were inside that sync; no header or voice bits entered the fit. Independent
least-squares and convolution implementations reproduced the coefficients
and both corrected PCM files. Candidate selection was exploratory, so other
frames in this recording are not a blind validation set.

The corrected recording yielded 12 CRC-valid FICH through the unchanged Rust
receiver, covering three frame numbers. Its correlation, symbol-error, FEC
and CRC checks were not relaxed. A three-tap correction still yielded none
through that receiver. Frozen-coefficient checks on noise and the ordinary FM
controls found no valid headers within the documented search bounds.

The five-tap replay extracted 60 V/D2 voice units, but 29 failed padding checks.
Only 31 units, or 0.62 seconds, were synthesized across a 7.9-second output
containing missing-frame and rejected-unit silence. This is evidence of
recoverable C4FM framing, not intelligible speech. The coefficients remain
diagnostic until another capture and native-path tests establish their value.
The installed firmware has not changed.

Further sync-only fitting used an early portion of the recording, froze its
coefficients, and evaluated a later portion. The best unchanged Rust replay
recovered 22 headers, including a terminator, and 105 V/D2 units. Fourteen units
failed padding checks; speech remained fragmented. Noise and both FM controls
again produced no valid headers. This temporal exclusion within an already
explored recording still does not substitute for a fresh capture.

The sampled DN ADC window contained 6,771 of 48,000 samples at codes 0 through
4, with minimum 0, maximum 3,189 and mean 1,241. Background windows contained
17.18 to 18.46 percent near the lower rail. The ordinary FM voice window had
none. These measurements justify a separate receive-gain experiment; they
do not identify RF overload or prove that clipping causes the decode failure.
Re-encoding already CRC-valid FICH for waveform diagnosis also showed a strong
inter-symbol distortion component. Those reconstructed headers were not used
to invent missing received headers or speech bits.

### Host speech recovered from two RF recordings

A private 16-state sequence detector then modelled the interference from the
previous two symbols. Its fixed channel coefficients were fitted to re-encoded,
independently CRC-valid FICH from the early part of the controlled recording.
No expected speech bits entered training or decoding. Every recovered header
still passed the original FICH checks, and the voice renderer retained its
padding checks and silence for rejected units.

The first replay recovered 100 communication frames and 500 voice units without
missing-frame gaps; 23 units failed padding. The operator described a later
3.8-second segment, excluded from training, as recognisable but choppy, with
some words clearer than others. This establishes partial host intelligibility
from RF received by the handset, not native handset speech.

An acquisition pass using the same frozen channel model then searched every
sample position, without prior frame timings. It recovered 112 valid headers
and 550 voice units from the controlled recording. Applied unchanged to a
separate, earlier recording, it recovered 150 headers and 670 voice units in
six speech segments. The operator recognised their speech in a 6.3-second
segment and found it clearer than the first clip. The earlier recording has
less certain operator timing and ended when the receiver left C4FM mode.
Noise and both FM controls produced no acquisition candidates in the recorded
search scopes. Eight focused host-tool tests and independent review passed.

These results support further native receiver development. They do not yet
establish real-time handset decoding, speaker playback, or performance on
another radio, receive configuration or signal source. The decoder, channel
model, recordings and recovered speech remain private experimental artifacts.

### Receive-gain trial and speaker check

Build `558d1718a3352bdc` applies the separate
[receive-gain comparison](digital-receive-gain.md). Its verification completed
38 Rust suites with 1,654 test executions and five Python suites with 60 tests.
The image uses 1,036,232 raw application bytes, leaving 56 padding bytes in the
allowed packaged area. Static RAM remains 72,516 bytes. The nested stack bound
remains 24,512 bytes, with the 1,088-byte reserve and 188 additional bytes.
Fast flash uses 243,636 bytes. The protected refill/UART instructions, literals
and masked call graph match the previously reviewed image after relocation.

Installation and readback passed. Settings, APRS and channel records matched
exactly, with the Hacker theme retained; all 24,499 original boot-picture bytes
and 704 repeater records passed the package checks.

Two injected 420-unit trials each decoded all units with zero rejects,
overflow, codec-budget or ADC/DAC-late increments. Each had the expected empty
tail. The operator was absent during the first trial and reported silence from
the handset during the repeat. Successful processing counters therefore do
not establish speaker output; the native audio path requires investigation.

A subsequent 157.408-second receive capture had 9,838 USB blocks and no reported
loss or sequence discontinuity. Background ADC levels remained approximately
19 percent near the lower rail, with maximum around 3,193 and mean 1,242.
The sampled DN window had 7,146 of 48,000 samples near the lower rail, maximum
3,191 and mean 1,242. These values show no material level reduction from the
gain setting. No ordinary software overwrite after the gain hook was found;
Raw9 bypassing that stage is a hypothesis, not a measured register conclusion.

The handset still accepted no native RF speech units. The frozen host decoder,
without new fitting, recovered 102 CRC-valid headers and 470 voice units from
the fresh capture, with 20 padding failures. The capture and both injected
trials restored their records and cable baud, returned Home and closed COM.
No RF transmission was made by the RT-950.

### Receive buffer and bounded decoder checks

Three bounded receive-tone probes completed without USB sequence loss and
restored the channel, settings and cable baud. Comparing the received 1 kHz
component before and during DAC and amplifier operation gave inconsistent
results against a much larger noise background. These recordings do not prove
speaker output or adequate isolation. The operator missed the listening check;
further listening and controlled transmissions are deferred until their return.

A separate optional integer sequence-detector component reproduces all 404
retained host sequences exactly, including 367 RF candidates and 37 synthetic
cases. Nine public synthetic tests cover arithmetic limits, reset, invalid
input, incremental output and tails. The component retains a 64-symbol history
and accepts a generic immutable prediction model. Its source and private
cross-language evidence passed independent review. It is not yet connected to
the native receiver, and this parity result does not establish acquisition,
real-time performance or speech from the handset.

Build `8bfbc43b95055d16` enables the DAC output buffer for receive speech while
retaining the existing unbuffered transmit setting. It also replaces a large
AFSK decoder initializer with a typed initializer. The exact prepared HAL passes
register-model checks for receive and transmit ownership, ADC preservation and
DAC2 preservation. These are software checks, not analogue measurements.

The build passed 41 Rust suites with 1,660 test executions and five Python suites
with 60 tests. Raw application size is 1,031,208 bytes, 5,024 fewer than the gain
trial. The packaged application leaves 4,096 bytes plus 984 padding bytes.
Fast flash uses 238,612 bytes. Static RAM remains 72,516 bytes, with the same
24,512-byte nested stack bound, 1,088-byte reserve and 188 additional bytes.
Exact compiled-code review passed. The protected refill instructions, literals,
call graph and 184-byte stack chain match the baseline. Receive startup changes
only the DAC1 output-buffer bit; the transmit register trace is unchanged. The
AFSK initializer copies 1,848 bytes before setting its initialized marker, with
no large temporary. The original strict whole-source comparison still records
the intentional audio-source mismatch; a separate review accounts for it.

Installation and readback passed with the settings, channel, APRS records and
Hacker theme unchanged. A subsequent 420-unit injected trial decoded all units
with zero rejects, overflow, codec-budget or ADC/DAC-late increments. It had one
expected empty tail, restored all records and baud, returned Home and closed
the port. The operator was away, so key beeps, the earlier tone probe and this
playback remain untested by ear. This build has not established native RF
speech or resolved the speaker silence by a listening test.

### Measured speaker-path diagnostic build

Build `4f8b2bb1d2f33f85` adds the restricted
[output diagnostic](c4fm-output-probe.md). Its exact verification passed 44 Rust
suites with 1,675 test executions and five Python suites with 60 tests. Forty
private host tests also passed for exact-image lookup, fixed-format parsing,
current-session checks, playback and cleanup after failures.

Raw application size is 1,031,708 bytes, leaving 4,096 packaged bytes plus 484
padding bytes. Fast flash uses 238,988 bytes. Static RAM is 72,564 bytes: the new
40-byte output object plus eight alignment bytes accounts for the increase.
The nested stack bound remains 24,512 bytes, with the full 1,088-byte reserve
and 140 additional bytes. The added DAC interrupt counter raises its direct
stack chain from 88 to 96 bytes; it does not raise the priority group's maximum.
These checks describe the exact binary, not speaker audibility.

The independent refill review passed after accounting for one compiler address
simplification in UART polling: the same receive buffer is addressed directly,
removing one addition. The protected call graph and 184-byte stack chain remain
unchanged. Output observations and the bounded PCM-peak scan stay outside the
masked refill and inside the existing service-time accounting.

Installation and readback preserved settings, channel and APRS records, the
Hacker theme and the verified boot artwork. A 420-unit injected trial decoded
all units with zero rejects, overflow, budget failures or ADC/DAC-late increments.
It recorded one expected empty tail and a maximum combined work time of
3,520 microseconds. The new frozen diagnostic matched the current session:

| Measurement | Result |
| --- | --- |
| Native PCM absolute peak before receive attenuation | 32,760 |
| New DAC starts / refusals | 1 / 0 |
| Observed DMA half/full flags | 526 |
| Hardware observations | 1,052 |
| PB8 and PE4 speaker-control output latches | High in every observation |
| DAC, output buffer, DMA and timer enable bits | Set in every observation |
| PC12 transmit-injection output latch | Low in every observation |

This establishes nonzero published PCM, observed DMA activity and enabled
software-controlled output routing during the injected test. It does not measure
DAC voltage or sound at the speaker. Records and cable baud were restored, Home
was reached and COM closed. No RT-950 RF transmission was made. Listening and
native over-the-air speech remain unverified.

### Additional received-signal checks

Replaying an earlier 89.936-second passive recording with the unchanged frozen
host model recovered 24 CRC-valid FICH records in five bursts. All identified
the Data FR type; none supplied DN/V/D2 speech units. The original handset
receiver had accepted no headers. This recording came from a different RF
source and receive configuration from the controlled local speech tests.
Station identity and data payload contents were not decoded.

A second host model, fitted only to each candidate's known sync symbols,
recovered 13 matching headers. All matched distinct frozen-model headers
within one 24 kHz sample. One adjacent pair had overlapping payload windows,
so this comparison used metadata-only mode and extracted no voice. The
original recording lost four USB blocks, totalling 64 ms, without gap padding.
Its recovered bursts are incomplete. Three other completed passive recordings
produced no valid headers with either model.

These are two model variants applied to the same recording with shared FICH
validators, not independent receivers or proof of native decoding. Captures,
station details and decoded header bytes remain private.

Two fresh receive-only captures on 4 December used the installed diagnostic
build and the handset whip indoors. The operator reported that this setup may
compromise reception. The UHF capture lasted 120.224 seconds with 7,514 USB
blocks; the VHF capture lasted 120.208 seconds with 7,513 blocks. Neither had
reported loss or sequence discontinuity. Neither host model recovered a valid
header, and the handset accepted no RF speech units. These results do not
establish whether a suitable signal was present. Both sessions restored
channel, settings, APRS records and cable baud, returned Home and closed COM.

### Adaptive receiver host verification

The optional speech build now selects the integer `AdaptiveReceiver`. The
metadata-only receiver remains unchanged. Channel fitting uses known sync
symbols and fixed acceptance rules; it does not use expected speech or decoded
headers to choose a model. Complete payloads wait up to 99 observed samples
to detect an overlapping successor; a recognised nonoverlapping successor can
release them earlier. Reset, range errors and overlapping successors discard
provisional payloads. A short sync-coalescing interval prevents the
same received sync from repeatedly replacing its own model.

The crate passed 52 tests with the adaptive feature and 13 default-feature
tests. Independent checks covered 120 combinations of early overlapping syncs
and 61 shortened-predecessor cases. Clean synthetic frames and counters match
the existing receiver across both polarities, five phases and clock offsets.
Payload publication is deliberately later, and EOF does not invent samples
to release a held frame. Distorted signals with clock drift can still have
tail-bit errors; a misleading scalar candidate can prevent adaptive recovery.

Actual Rust replay then processed nine retained USB audio inputs, including a
noise excerpt from the controlled recording. Every input used the same
declared conversion: 12 to 24 kHz polyphase resampling, fixed
half gain and nearest-even i16 quantization, with no clipping or equalization.
The receiver applied its own FIR once. These inputs are not sample-identical
to the handset's native ADC stream, and the fixed gain reduces weak-signal
acquisition margin.

| Recording | CRC-valid FICH | Complete frames | V/D2 units | Units with bad padding |
| --- | ---: | ---: | ---: | ---: |
| Controlled local DN | 101 | 94 | 465 | 30 |
| Earlier local DN | 132 | 123 | 540 | 32 |
| Local DN with receive-gain trial | 89 | 86 | 390 | 26 |
| Earlier passive Data FR | 9 | 8 | 0 | 0 |

All 311 complete-frame headers match distinct frozen-model reference headers
within one 24 kHz sample. This comparison uses the same recordings and shared
FICH validators; it does not independently validate every voice bit. The
existing receiver recovered no frames from these same transformed inputs.
The noise and two ordinary-FM controls produced no valid headers. Both indoor
whip recordings also produced none, with signal presence still unknown.

A reference host-codec rendering of the controlled recording completed with
465 units, no nonfinite samples and no output limiting. It retains 1.6 seconds
of missing-frame silence and silences the 30 units with bad padding. Two units
were codec-flagged. The resulting 10.9-second recording has not been checked by
ear. It does not establish intelligibility or playback from the handset.

An isolated Cortex-M4 probe measured a 1,992-byte receiver, with an eight-byte
constructor frame and no large anonymous initialization template. A separate
typed SSTV initializer reduces its template from 6,944 to 6,048 bytes without
growing the decoder union. These were isolated object measurements; the
complete linked-image checks and hardware results follow below.

### Adaptive speech firmware build

Build `e5283667539a1f67` selects that receiver for the optional speech feature.
Its complete verification passed 50 Rust suites with 1,731 test executions and
five Python suites with 60 tests, followed by fast-flash placement, nested-stack
and backup-aware flash dry-run checks. All 24,499 original boot-picture bytes
and 704 repeater records matched the selected private profile.

| Resource | Compiled result |
| --- | ---: |
| Raw application | 1,032,796 bytes |
| Free packaged application space | 3,072 bytes, plus 420 padding bytes |
| Fast flash | 240,220 of 245,760 budgeted bytes |
| Static RAM | 72,540 bytes |
| Nested stack bound | 24,592 bytes |
| Full stack reserve | 1,088 bytes |
| Space beyond the bound and reserve | 84 bytes |

Compared with the diagnostic image, raw application size grows by 1,088 bytes
and static RAM falls by 24 bytes. The common DSP feed frame grows from 744 to
824 bytes, accounting for the 80-byte increase in the nested bound. The other
priority shares remain unchanged. Typed zero initialization removes the old
2,016-byte receiver template, and SSTV uses its smaller typed template.
These compiled checks do not establish live decoding speed or speaker output.

Independent review of the retained binary confirmed the selected adaptive
receiver and its fast tables. ADC/DAC interrupts and playback startup match
the installed diagnostic image after relocation. The protected refill call
graph and 184-byte stack chain are unchanged. Six changed operands match the
24-byte shift in named Voice fields. Output-observation ownership and elapsed
service timing remain valid, including jump-table paths. Eleven negative
controls reject incorrect offsets, control flow or timer preservation. The
original strict comparison failure is retained separately from this scoped
review of the intended layout change.

### Installation and injected playback, 4 December 2026

The verified adaptive image was installed successfully. Readback confirmed its
build ID, original settings, channel and APRS records, Hacker theme and valid
calibration. The handset returned Home with no transmit state, and the cable
was closed. The custom boot image had already passed the exact build check.

Two fresh native playback tests used injected voice units, bypassing RF
demodulation. Each restored the original records and cable speed and returned
Home before closing the port.

| Measurement | First fixture | Second fixture |
| --- | ---: | ---: |
| Units submitted | 420 | 290 |
| Units decoded | 420 | 279 |
| Expected codec rejections | 0 | 11 |
| Maximum charged work | 3,511 us | 3,524 us |
| Peak absolute PCM sample | 32,760 | 13,815 |
| Observed DAC DMA flags | 526 | 363 |
| Hardware observations | 1,052 | 726 |

Both tests had zero overflow, work-budget faults and late ADC/DAC events.
Every unit reached the codec's ready state within two ADC wakes, with no aborted units or
queued/ready loss. Each test recorded one expected underflow after its final
buffer emptied. Both started DAC playback once without a refusal. Every fresh
hardware observation showed the output gates, DAC buffer, DMA and timer enabled,
with the microphone-injection pin low. An independent review recomputed the
counters from the raw telemetry and checked the retained image and readbacks.
These results establish native processing and peripheral activity for injected
data. They do not establish audible output or live RF decoding performance.

### Receive processing checks

Two one-minute receive-only checks used the handset whip indoors, with no
coordinated transmitter. Neither accepted an RF speech unit. The antenna and
location may compromise reception, so the result does not establish whether a
suitable signal was present or whether the receiver would decode one.

Without USB audio, the steady sampled awake-time load was 85% at 144 MHz. With
USB audio it was 93-94%. The diagnostic field named `cpu120` is the historical
label for the non-24 MHz bucket; the actual clock was 144 MHz. The USB recording
contained 3,767 blocks over 60.272 seconds, with no reported missing blocks or
sequence discontinuities. Neither check reported a work-budget fault, overflow
or late ADC/DAC event. The displayed 3,524 us maximum remained from the earlier
injected fixture and is not a measurement of adaptive demodulator work.

An initial USB comparison failed during the baud-change handshake before audio
started. Recovery verified the original baud, records and Home state and closed
the port. Its failed report is retained. The unchanged-code retry completed and
restored the same state without cleanup errors. The cause of that startup
timeout is not established.

Raw ADC low-rail counts were substantial in these uncoordinated captures. They
describe the input presented to the receiver, not just USB audio conversion;
they do not measure clipping or bit errors on a known wanted signal. The short
checks and injected playback tests do not establish sufficient processing
headroom for simultaneous live demodulation and speech synthesis. Controlled RF
and speaker listening remain required when the operator is available.

### Receive CPU optimization

The optional adaptive receiver now avoids a software 64-bit division in its
per-sample scalar sync gate. The replacement inequality preserves the original
integer-floor boundary. Circular-history copying uses explicit wrap handling,
and the symmetric receive filter uses 16 widened products in place of 31.
Its coefficients, rounding, output and storage are unchanged. Search work is
also skipped while the existing holdoff rules prevent either path from using
it. The metadata-only receiver is unchanged.

Boundary and full-range checks covered the scalar threshold and filter
regrouping. Independent isolated ARM inspection confirmed removal of the
software division, 20 history-index divisions and filter-index divisions.
Receiver storage remains 1,992 bytes. These object measurements do not replace
the final firmware resource checks.

An independent benchmark compared the exact committed receiver against its
predecessor on 15 inputs. All complete frames, header fields, sample timestamps,
callback block boundaries, extracted voice bits and counters matched exactly.
The inputs included the nine retained audio inputs and six generated cases,
with continuous clean and distorted frames, bad CRCs, interrupted acquisitions
and noise. The generated cases exercised 300 clean frames, 300 adaptive frames,
300 CRC rejections and 6,000 interrupted adaptive admissions.

Six measured runs per implementation and input used both baseline-first and
candidate-first ordering after warmup. Host median processing times fell by
54.2-69.9%; the three retained DN inputs improved by 55.7%, 58.2% and 57.8%.
These are host measurements, not Cortex-M4 utilization or a real-time guarantee.

Injected speech tests now keep the normal receiver processing live ADC samples
while discarding its output before any header, voice queue, terminator or RF
counter side effect. The test source, ten-second lease, cancellation rules and
timing guards are retained. The shared callback avoids a second modem
instantiation. This allows concurrent receive-search and injected-codec checks;
it does not supply a known RF signal or exercise RF payload delivery into the
speech queue. Host isolation checks compare exact injected PCM in the presence
of synthetic valid voice, nonvoice and terminator frames, and check partial
receiver cancellation at explicit stop and lease expiry.

Build `a5cbe3065a51962e` passed the full 50-suite Rust pipeline with 1,735 test
executions and five Python suites with 60 tests. All original boot-picture
bytes and repeater records passed their profile checks. The raw application is
1,032,860 bytes, 64 bytes larger than its predecessor; packaging still leaves
3,072 free bytes, plus 356 padding bytes. Static RAM remains 72,540 bytes.
The nested stack bound is 24,600 bytes, retaining the full 1,088-byte reserve
and 76 additional bytes. The eight-byte increase comes from the common DSP
feed frame. The strict protected-refill comparison passed with the same
184-byte stack chain and normalized instructions.

The image was installed successfully with exact settings, channel and APRS
readback, Hacker theme, valid calibration and Home state. A one-minute check
on the same frequency with the indoor whip and USB audio off showed steady
76% awake-time load at 144 MHz, compared with 85% previously. No work-budget,
ADC/DAC-late or overflow event was reported during that receive-only interval.

The subsequent concurrent test failed. Of 420 submitted speech units, only 12
entered the queue and 408 overflowed; none decoded. Frozen telemetry recorded
1,115 begin deferrals over 1,118 DSP wakes, with no codec begin or advance call,
PCM output or DAC start. Receive work consistently missed the existing 2.5 ms
begin-admission window. Zero hard-budget faults in this test therefore do not
establish adequate headroom. Cleanup restored all records and baud, returned
Home and closed the port. This failure is retained separately from the earlier
successful codec tests that bypassed receive processing.

The next build, `53d645c9fa82602c`, shares the scalar and coarse sync window
statistics instead of calculating both separately. Its exact output matched
the preceding receiver on all 15 retained and generated inputs, including
headers, timestamps, callback boundaries, voice fields and counters. This was
an equivalence run, not a repeated performance benchmark.

Version 3 of the private timing probe measures DSP wake delay, work before the
modem, modem feed time and elapsed time before synthesis. It retains the
existing admission and hard-budget limits. Component maxima are independent
and must not be added as if they came from the same wake.

The full build passed 50 Rust suites with 1,738 test executions and five Python
suites with 60 tests. Its raw application is 1,033,020 bytes; packaging leaves
3,072 free bytes and 196 padding bytes. Static RAM is 72,564 bytes. The nested
stack bound remains 24,600 bytes, retaining the full 1,088-byte reserve and
52 additional bytes. The timing probe accounts for the 24-byte RAM increase.
All boot-picture bytes and repeater records passed their profile checks.

The build was installed with unchanged settings, channel and APRS records,
Hacker theme and calibration. Its concurrent test again accepted only 12 of
420 units, with 408 overflows and no synthesis or DAC start. Version 3 recorded
1,118 pre-synthesis observations ranging from 2,659 to 3,454 us, all past the
2,500 us begin window. The independent maxima were 5 us of wake delay,
1,149 us before modem feed and 2,367 us in modem feed. These maxima can belong
to different wakes. No hard-budget or late ADC/DAC event occurred; that does
not make the unsuccessful speech test a pass. Cleanup verified all records,
baud and Home state and closed the port.

A subsequent one-minute receive-only comparison with USB audio off showed
steady 71-72% awake-time load at 144 MHz, compared with 76% for the first CPU
optimization and 85% before it. No RF speech unit was accepted and no
work-budget, overflow or late ADC/DAC event was recorded. The indoor whip and
absence of a coordinated signal still limit this to a receive-search workload.

The next candidate targets both measured receive costs. Selected adaptive
receiver helpers use the pinned compiler's speed optimization. Idle FEC work
returns early only when no candidate is ready and no phase wait is pending.
Sync correlation reads the ring directly and copies the complete history only
when a scalar candidate needs residual checks. Scalar residual failures still
fall through to the original coarse fit gate. All 15 retained and generated
inputs produced identical frames, headers, timestamps, callback boundaries,
voice fields and counters. The isolated ARM main receive frame fell by eight
bytes, with unchanged 1,992-byte receiver storage.

The shared ADC decimator also pairs symmetric taps, using 16 widened products
instead of 31. Normal and wide filter coefficients, DC tracking, priming,
output phase, rounding and clamping are unchanged. Independent reference
checks covered 790,408 ADC updates, including full-range history values,
both filters and all ring positions. These changes require final-image
resource checks and handset timing; isolated object results are not a claim
of sufficient runtime headroom.

Build `5df125ae37683f15` passed 51 Rust suites with 1,761 test executions and
five Python suites with 60 tests. The raw application is 1,033,308 bytes,
288 bytes larger than the timing build. Its package leaves 2,048 free bytes
and 932 padding bytes. Static RAM remains 72,564 bytes. The nested stack bound
is 24,608 bytes, leaving 44 bytes beyond the full 1,088-byte reserve. This
eight-byte increase is in the DSP poll frame; the smaller isolated adaptive
receiver frame is not on the deepest nested stack path. The strict protected
refill comparison against the timing build passed, including the unchanged
184-byte masked stack chain and initialized SRAM. Boot-picture and repeater
profile checks passed.

The image was installed with unchanged settings, channel and APRS records,
Hacker theme and valid calibration. Two runs of the 420-unit injected fixture
completed with live receive processing: 420 decoded, no rejection, overflow,
aborted unit or discarded audio, and no work-budget or late ADC/DAC event.
Each finite clip ended with one empty tail underflow, without an RF terminator.
In the first run, 167 units completed in one ADC wake and 253 in two; one begin
was deferred and recovered. Pre-synthesis time ranged from 1,896 to 2,521 us.
The independent maxima were 6 us wake delay, 961 us before modem feed and
1,624 us in modem feed. Maximum charged codec/DAC work was 3,509 us.

A one-minute receive-only check with USB audio off showed steady 58% awake-time
load at 144 MHz, down from the original 85%. It accepted no RF speech unit and
reported no overflow, budget failure or late ADC/DAC event. All checks restored
the configuration and closed the port. These results cover receive search
with injected speech, not a controlled active RF signal.

Listening has not yet verified intelligible handset speech. The operator first
reported silence and very faint normal beeps. After increasing the volume until
beeps were clear, the repeated clip produced static. Three brief Raw9 isolation
tones also produced choppy static. A matched Low key-beep control was very faint
and uncertain, so it did not distinguish routing from signal level. Its first
setting command was rejected; the corrected run verified exact restoration.

The native output diagnostics showed nonzero PCM, one DAC start and continuing
DMA activity. Source and retained assembly checks found matching buffer
addresses, halfword transfers and DAC configuration. The retained reference
rendering, however, averages about 16 dB below a Mid beep after the experimental
one-eighth attenuation. Its rare high peaks make peak-only telemetry misleading.
The next candidate removes that attenuation and retains the normal bounded
signed-PCM-to-DAC conversion and physical volume control.

Raw9 receiver audio remaining active alongside DAC speech is also a possible
source of masking noise. The three USB isolation recordings did not demonstrate
a reproducible 1 kHz signal in the ADC input before or after speaker enable.
Their low probe level, strong receive noise, USB AGC/companding and approximate
host-to-sample alignment make weak coupling inconclusive. No independent
receiver-to-speaker mute path has been established from the available source.

The second injected fixture subsequently passed on the same installed build:
290 accepted units produced the expected 279 decoded and 11 rejected units,
with no overflow, budget failure, late ADC/DAC event or discarded work. All
290 codec decisions completed in one or two ADC wakes. Pre-synthesis time
ranged from 1,845 to 2,474 us. One empty tail underflow followed the finite
clip. This was an automated timing test, not a listening confirmation.

An earlier attempt stopped before playback because B was in VFO mode. The
existing receive-only memory was reselected before the successful run. The
private beep-control helper now checks that MENU has actually opened a screen
before sending BACK, to guard against an unexpected Home-screen action. The
cause of the mode change was not established. Both the precondition failure
and successful timing report are retained.

A separate one-minute receive-only comparison with USB audio enabled measured
77-79% awake-time load at 144 MHz, compared with 93-94% before the CPU changes.
It captured 3,765 blocks, 722,880 samples or 60.24 seconds, with no missing
blocks or sequence discontinuities. No RF speech unit or timing fault was
reported. This did not combine USB streaming with speech playback. Cleanup
restored the original records, baud and Home state and closed the port.

Build `7452419c438b9038` removes the experimental one-eighth output attenuation
and uses the normal signed PCM range, with listening level set by the volume
knob. The scheduler model now requires its nonzero input samples to retain
their amplitude through ordinary and deferred copies. Both tests pass for the
new production source and reject the old attenuated version. Core DAC tests
retain their zero and signed endpoint checks.

The same build subtracts the bounded MLSE observation and prediction in i32
before widening for the unchanged signed square. Independent checks cover all
196,608 possible residuals and exact output parity on all 15 inputs. The final
ARM image uses the intended subtraction and signed wide multiply. This is an
active-receiver optimization; its handset timing benefit is not yet measured.

All 51 Rust suites with 1,761 executions and five Python suites with 60 tests
passed. The raw application is 1,033,268 bytes, 40 bytes smaller, with 2,048
packaged bytes free and 972 padding bytes. Static RAM, the nested stack bound
and its 1,088-byte reserve remain unchanged, with 44 additional stack bytes.

The original strict refill comparison correctly rejected the changed copy
frame and is retained. A separate review of the exact compiled change checked
all 65,536 signed input encodings and midpoint silence for missing samples.
The seven other protected helpers, masks, UART polling, interrupt handlers,
playback startup and initialized SRAM are unchanged. The copy frame fell from
56 to 48 bytes and its masked chain from 184 to 176 bytes. Register allocation
and spill changes were reviewed explicitly. This permits a bounded hardware
trial; it does not establish speaker intelligibility or active RF headroom.

## Controlled active reception, 4 December 2026

The corrected-level build was installed with exact settings, channel and APRS
readback, Hacker theme and valid calibration. Its 420-unit reference clip
completed while receive search remained active: no rejection, overflow, budget
failure or late ADC/DAC event. All units completed in one or two ADC wakes.
Pre-synthesis time ranged from 1,860 to 2,454 us. The operator reported silence.
The output diagnostics recorded nonzero PCM, one DAC start and continuing DMA;
they do not establish audible output.

A coordinated C4FM DN transmission then produced valid FICH headers and 420 RF
speech units. Only 52 units decoded and two were rejected. The radio recorded
33 queue overflows and five underflows, without a budget failure or late
ADC/DAC event. The operator heard noise with no recognisable words. Each RF
queue overflow clears accumulated input and partial work; the overflow count
is not a count of individual lost speech units.

A second transmission triggered the same known reference clip while the live
receiver continued processing the RF signal. RF callbacks were suppressed
during injection, so the reference bits remained the speech source. Of 420
offered reference units, 149 were accepted and 45 completed; the frozen probe
accounted for the other 104 accepted units as discarded queued work. There
were 971 begin deferrals in 1,119 ADC wakes. Pre-synthesis time ranged from
1,866 to 4,205 us, repeatedly exceeding the 2,500 us admission window. The
independent maxima were 6 us wake delay, 877 us before modem feed and 3,424 us
in modem feed. These maxima must not be added together.

The comparison isolates active receiver workload as a speech-scheduling
bottleneck: no-RF reference playback completes, but the same playback loses
work while processing the controlled signal, even with RF speech callbacks
suppressed. The second test also produced noise without recognisable words.
Zero hard-budget faults does not establish adequate throughput when work is
deferred before it starts. Both RF checks restored the original records,
baud and Home state and closed the port. Native intelligible speech remains
unverified; the next work is reducing active receive cost while retaining the
existing timing and memory limits.

## Active receiver optimization and staged preparation

The MLSE detector now evaluates its four predecessors explicitly and retains
the first minimum-cost state during the same pass. Unsigned metric comparisons,
unreachable-state handling and tie order remain unchanged. A cached reciprocal
also replaces per-symbol division during sample normalization. One remainder
correction recovers the exact quotient before the existing nearest-even rounding
and sign handling. The cache occupies padding: Fit remains 32 bytes and the
adaptive receiver remains 1,992 bytes. Model-table quantization is unchanged.

Both optimizations together preserve complete frame bytes, headers, timestamps,
voice fields, callback blocks and counters on all 15 retained inputs. Additional
normalization checks cover every signed 16-bit sample for three fitted channels
and denominator, rounding and range boundaries. The survivor change alone
reduced the continuous-MLSE host benchmark by 10.8%; recorded DN inputs improved
by 2.5-3.7%. These are host measurements, not handset timing results.

The survivor-only image `c11638010c7e93ff` passed the full 51 Rust suites with
1,761 executions and five Python suites with 60 tests. Its raw application is
1,033,332 bytes. Static RAM and the nested stack bound are unchanged. The strict
comparison against the corrected-level image passed, including the 176-byte
masked refill chain. This intermediate image was retained but not installed.

Codec preparation is now available as bounded stages. Its 620-byte workspace
shares the existing 640-byte float output area before synthesis begins; codec
state remains 4,140 bytes. A valid unit needs at most one staged start and 48
advances, including harmonic synthesis. The synchronous interfaces retain their
previous behavior. Native playback uses the staged interface and permits up to
64 calls per wake, stopping after one completed unit or at a timing boundary.

Every staged call reserves 1 ms. The cumulative 4 ms codec/DAC limit, 6.5 ms
whole-wake limit, minimum clock and additional deferred-refill reserve remain
intact. The old 2.5 ms start gate reserved 4 ms for indivisible preparation;
the new admission rule is coupled to the staged interface. It must not be used
with the old synchronous start. Deferred refill still cannot begin replacement
work after cancellation.

Checks cover 21,224 exact status, Ready-state, final-state and PCM comparisons,
4,806 whole-frame comparisons through each output interface, sanitizer runs
and reset at every stage boundary. Independent exceptional-history checks
also match the previous implementation. Fifteen core tests and three scheduler
tests pass, including 180 deferred-refill combinations. The old scheduler fails
the new 4,205 us receive-delay regression at the intended start assertion.

The combined image `1b17f5350c5767a2` passed 51 Rust suites with 1,766 executions
and five Python suites with 60 tests. Its raw application is 1,033,780 bytes,
512 bytes larger than the corrected-level build. The package retains 2,048
free bytes and 460 padding bytes. Static RAM is unchanged at 72,564 bytes.

The native C stack bound falls from 1,776 to 656 bytes. The conservative whole
firmware bound nevertheless rises by 16 bytes to 24,624: the shared DSP feed
frame grows from 832 to 848 bytes on the existing SSTV setup path. The full
1,088-byte reserve remains intact, with 28 additional bytes. Fast flash uses
241,180 of its 245,760-byte budget. Boot-picture preservation checks pass.

The original strict comparison rejects the changed scheduler source as
expected, and that result is retained. Separate compiled review confirms all
eight protected audio helpers, the 349-instruction masked path and its
176-byte stack chain, ADC/DAC interrupts, startup and initialized SRAM are
unchanged. The native call site reaches staged preparation; the large
synchronous wrappers are absent. The compiled scheduler retains its timing,
route, PTT and deferred-copy checks.

These checks support a guarded receive-only trial, not a formal 1 ms worst-case
execution-time claim. Device timing under active RF and intelligible speaker
output remain unverified.

The combined build was subsequently installed and read back successfully.
Settings, channel and APRS records, Hacker theme and calibration were retained.
The first reference clip processed all 420 units without rejection, overflow,
discarded work, budget failure or late ADC/DAC event. The longest staged start
was 70 us, compared with 978 us for synchronous preparation in the previous
matching clip. Remaining preparation now runs in advance calls; this comparison
does not mean the same proportion of total codec work was removed. The longest
advance was 627 us. All units completed in one or two ADC wakes, with no begin
deferral and pre-synthesis time of 1,930-2,461 us.

The second clip processed all 290 units with the expected 279 decoded and 11
rejected outcomes. Its longest start and advance were 154 and 622 us. Again,
all decisions completed in one or two wakes, with no overflow, discarded work,
begin deferral, budget failure or late ADC/DAC event. Pre-synthesis time was
1,840-2,409 us. The boot-wide maximum charged codec/DAC slice was 3,549 us.

Each finite reference clip had one expected empty tail underflow, without an
RF terminator. Both recorded one DAC start and continuing DMA activity, and
restored the exact records, baud and Home state before closing the port.
These were automated tests with receive search running and no coordinated RF
signal. The operator was unavailable to listen. Active-signal throughput and
physical speaker intelligibility therefore remain open checks.

## Controlled RF and quiet-carrier speaker checks

A subsequent controlled DN transmission on the installed staged build produced
725 accepted RF speech units, 666 decoded and 52 rejected outcomes, no queue
overflow and 17 underflows. Budget and ADC/DAC late counters stayed clear. The
seven-unit difference between accepted input and published outcomes cannot be
assigned a cause from these RF counters alone. Underflows also occurred during
the transmission, so they cannot all be treated as an exhausted tail. The
operator heard noise without recognisable words. The earlier overflow problem
did not recur, but live speech continuity and intelligibility remain unresolved.

The first attempt to play the reference clip over a quiet FM carrier still
received C4FM data and is not a valid FM control. Its generic result correctly
fails because RF decisions before the injected session contaminate the counter
deltas. The frozen session nevertheless accounts for all 420 injected units,
with no discarded work or timing fault, while pre-synthesis time reached
3,685 us. That is timing evidence under additional receiver load, not an
intelligibility result or a controlled continuous-DN measurement.

The repeated control used an ordinary-FM carrier. No C4FM RF speech
units arrived; all 420 reference units decoded, with no rejected units,
overflow, discarded work, budget fault or late ADC/DAC event. There was one
expected empty tail underflow. Units completed in one, two and three wakes
with counts of 163, 256 and one respectively. The longest staged start was
60 us and advance was 625 us. One DAC start and continuing DMA activity were
observed throughout playback.

The operator initially reported quiet recognisable speech, then clear speech
after raising the volume. A further repeat was described as clear without
feedback. Both repeat sessions processed all 420 reference units with the
same clean decode and timing outcome. The operator subsequently clarified
that the audible speech was their own voice arriving live from the FM
transmitter, not the injected reference. These results therefore establish
ordinary FM audio reaching the speaker during the test, not native speech
audibility. The intended unmodulated-carrier listening control was not
established. Native reference audibility and live C4FM intelligibility remain
unverified. All sessions restored the original records, baud and Home state
and closed the port.

### Isolating the recorded voice

A second-reference attempt with the microphone disconnected still received
C4FM frames. The operator confirmed the transmitter was in DN. It is retained
as a failed FM control; all 290 injected decisions were accounted for in the
frozen probe, without discarded work or timing faults. The private carrier
harness now rejects newly arriving C4FM speech units before playback and checks
the resulting counters afterward for arrivals in the pre-start window. RF
callbacks are suppressed during injection, so these counters cannot verify
carrier mode throughout playback. They cannot prove an unmodulated carrier or
identify what the listener hears.

The subsequent test explicitly confirmed FM on the transmitter, disconnected
its microphone and used its manual transmit control for the carrier. All 290
reference units were accepted, with the expected 279 decoded and 11 rejected
outcomes. There were no RF speech units, overflow, discarded work, budget
faults or late ADC/DAC events; one empty tail underflow was expected. Units
completed in one or two wakes, with longest staged start and advance times of
97 and 629 us. The operator specifically heard faint, quiet recorded speech.

This establishes native reference playback under that controlled carrier.
It does not establish intelligible live C4FM. The radio returned Home with its
records and baud restored, and the port closed.

### Bounded playback gain

Build `eb1da27bb7624b87` applies fourfold saturating gain to each published
speech sample. The conversion runs once on the existing 160-sample PCM frame,
after raw codec telemetry and outside the masked refill. Codec history,
rejected silence, receive routing, buffers and timing limits are unchanged.
Host analysis of the two retained references predicts additional clipping on
0.430% and 0.817% of samples. This is a level trial, not a repair for RF errors.

Sixteen focused Voice tests pass, including all 65,536 signed input values and
buffered playback compared with independent raw codec output. The full image
passes 51 Rust suites with 1,767 executions and five Python suites with 60
tests. Strict Clippy checks encountered existing dependency and core warnings;
package Clippy completes with the unchanged core warnings retained separately.

The image adds 48 raw application bytes, reaching 1,033,828 bytes. Package
free space remains 2,048 bytes, with 412 padding bytes. Static RAM remains
72,564 bytes. The conservative nested stack bound is unchanged at 24,624 bytes,
with the full 1,088-byte reserve and 28 additional bytes. Fast flash uses
241,228 of its 245,760-byte budget. Boot-picture preservation checks pass.

The strict comparison against the installed staged build passes: the eight
protected helpers, 176-byte masked chain and initialized SRAM are unchanged.
Separate compiled review confirms 160 in-place integer operations with signed
saturation, raw telemetry before gain and queue publication afterward. The
publication function's local frame grows from 24 to 32 bytes without changing
the overall stack bound. Codec objects, ADC/DAC interrupts and playback startup
remain unchanged. Target timing and physical listening still need verification.

The gain build was then installed successfully. The reported build matches,
settings, channel and APRS records are unchanged, and Hacker theme and
calibration remain valid. The radio returned Home and the serial port closed.
No listening result is claimed for the new level until a separate trial.

The isolated second-reference trial subsequently passed with all 290 input
units, the expected 279 decoded and 11 rejected outcomes, no discarded work,
overflow, budget faults or late ADC/DAC events, and one expected empty tail
underflow. The operator heard clearly louder, understandable recorded speech
at the same volume setting. All decisions completed in one or two wakes;
the longest staged start and advance were 97 and 646 us.

A separate live DN transmission still produced noise without recognisable
words: 730 RF units, 656 decoded, 73 rejected, 16 underflows and no overflow,
budget fault or late ADC/DAC event. One accepted unit is not assigned a
disposition by these aggregate counters.

The same injected reference was then played during a confirmed DN carrier,
again with the transmitter microphone disconnected. The frozen session
accounts for all 290 decisions in one, two and three wakes (98, 186 and six),
without discarded work, pending underflow, budget failure or late ADC/DAC event.
Its raw PCM peak and DMA-activity count match the ordinary-FM trial. The
operator heard noise and described any voice as buried in it. The generic
assessment is retained as failed because five RF units and one extra decode
arrived between its baseline snapshot and the injected session; the frozen
session measurements are separate evidence.

This comparison supports receiver audio masking the native playback, rather
than loss of injected codec work, as a remaining problem. It does not locate
the analogue summing point or prove that an independent receiver-audio mute
exists. All three trials restored the original records, baud and Home state
and closed the serial port. Live reception also still has rejected units and
continuity gaps that the playback gain does not address.

A further DN reference trial gradually lowered the analogue volume. The noise
became quieter, but the operator still could not hear the recorded speech. This
did not demonstrate useful separation between receiver noise and native output;
it does not locate either branch in the analogue circuit.

The private harness now waits for two stable injected-source observations
before sending RF-triggered fixture data. This removes the pre-start RF counter
race without extending the existing 0.5-second startup allowance or 10-second
test lease. Twenty-eight offline harness tests pass. The volume trial and
subsequent matched FM/DN recording trials each pass with all 290 units, the
expected 279 decoded and 11 rejected outcomes, no discarded work or timing
faults, and one expected empty tail underflow. Original failed assessments are
retained. All sessions restore records and baud, return Home and close the port.

### Phone recording comparison

The operator supplied speaker recordings with the transmitter microphone
disconnected, first in ordinary FM and then in C4FM DN, with the same radio
volume and phone position. The first FM phone recording failed; a replacement
was captured in a separate completed session. Its 290 injected units produced
the expected 279 decoded and 11 rejected outcomes, without discarded work,
overflow or timing faults. Records, baud and Home state were restored.

The FM recording strongly matches the known reference. The DN recording has a
much weaker matching component beneath stronger unwanted audio. Independent
analysis reproduced the comparison. This supports receiver audio masking the
reference, but does not establish intelligibility, calibrated sound levels or
the electrical point where the signals combine. The operator cannot hear the
reference in DN. Actual recordings and detailed fingerprints remain private.

These comparisons do not establish usable live C4FM speech. The next hardware
check should use live DN speech after a concrete receive-audio change. A silent
DN transmission should not produce loud digital modulation at the speaker.

### Receiver AF DAC control

Build `3bca51876835deb2` adds the scoped [receiver AF DAC level
experiment](c4fm-af-attenuation.md). C4FM starts at level 12; an optional
diagnostic command can select levels 0 through 15 for the current receive
session. D-STAR retains its previous level, and other receive modes restore
their normal recipe. Explicit mode tracking also makes a same-frequency
D-STAR/C4FM change invalidate captured audio and retune. The speech codec,
playback gain, receive thresholds and RF filters are unchanged.

The full build passes 51 Rust suites with 1,772 executions and five Python
suites with 60 tests, including the actual gain-handler transition checks.
All 704 repeater records and all 24,499 original boot-picture bytes pass the
selected-profile checks. Raw application size is 1,034,700 bytes; the packaged
application has 1,024 bytes free and 564 padding bytes. Static RAM grows by
eight bytes to 72,572. The nested stack bound remains 24,624 bytes, with the
full 1,088-byte reserve and 20 additional bytes. Fast flash uses 241,580 of
245,760 bytes.

The original strict comparisons flag changed initialized SRAM and compiled
memory offsets. Those failed results are retained. A separate exact-image
review resolves all seven changed initializer pointers and 35 changed memory
operands to the same original buffers and counters. Both masked control-flow
graphs retain 349 instructions and a 176-byte stack chain. Protected sources,
codec objects, playback startup and publication remain equivalent. Independent
reviews confirm the relocation scope and the guarded register-write sequence.
These checks preserve the earlier timing assumptions; they do not measure
actual Raw9 attenuation or establish live speech intelligibility.

Installation completed with the reported build matching and settings, channel
and APRS records unchanged. Hacker theme and calibration remained valid.

Three subsequent 15-second passive receive checks confirmed chosen levels 12,
15 and 0. Post-settling ADC windows respond to the setting: the minimum level
has a much narrower background-sample range and no rail samples in those
windows. No RF voice units or valid FICH were observed, and no overflow or
timing faults were recorded. All three checks restored records and baud,
returned Home and closed the port. Initial ADC windows may span a gain change
and are excluded from the level comparison. This establishes a working level
control on the receive path, not successful live speech or a calibrated
attenuation measurement.

A coordinated live DN session at level 6 then produced some recognisable words,
with noise and breaks reported by the operator. No reference audio was injected.
The session admitted 2,245 RF speech units, decoded 2,126 and rejected 110; nine
units remain unassigned by the aggregate counters. There were 93 playback
underflows, no overflow, no timing-budget faults and no late ADC/DAC events.
The observed signal windows had far fewer low-rail samples than the earlier
full-level trial. This is partial live intelligibility, not continuous usable
speech or proof of an independently muted analogue receiver path. Records,
baud and Home state were restored and the port closed.

The following level comparison kept the speaker volume unchanged. At level 9,
the operator reported similar clarity. The final counters, including work
completed during cleanup, were 745 admitted, 702 decoded and 39 rejected,
with 27 underflows and four unassigned units. Level 3 sounded clearer and less
noisy: 575 admitted, 549 decoded and 22 rejected, with 21 underflows and four
unassigned units. All 19 conservatively settled lightweight ADC windows at
level 3 had zero low- or high-rail samples. Neither trial recorded overflow,
timing-budget faults or late ADC/DAC events; both restored records, baud and
Home state and closed the port.

The transmissions differed in duration and PTT pattern, so the counts do not
establish a comparative loss rate. Underflows count audio shortages, not lost
RF frames. These trials identify level 3 as the better listening result among
levels 3, 6 and 9 in this setup; they do not yet establish reliable continuous
speech or a general weak-signal setting.

At level 0, the operator reported another reduction in noise but clarified that
only occasional words were understandable. The session admitted 1,240 units,
decoded 1,093 and rejected 122, with 90 underflows and 25 units unassigned by
the aggregate counters. No overflow or timing faults occurred. All 61 settled
lightweight sample windows had zero rail samples. Reception and speech
production continued at this setting, but usable live voice remains unverified.
Records, baud and Home state were restored and the port closed. No further
operator transmissions are needed for the software investigation of these gaps.

The level changes in these trials were temporary. The installed image still
starts new C4FM sessions at level 12. The lower settings have not been validated
for weak signals, and the current diagnostics cannot distinguish every RF
acquisition gap from delayed or discarded codec work.

### RF continuity diagnostic build

Build `4ea3e58482685173` reuses the existing 136-byte speech probe for a separate
RF schema. It records frame-arrival gaps, accepted padding failures, speech
publications, deferred work and audio discarded by resets or shortages.
Injected tests retain schema 3. The receive algorithm, buffers, codec and
timing guards are unchanged. See the [probe layout](c4fm-speech-probe.md) for
the distinct field meanings and session boundaries.

The full build passes 51 Rust suites with 1,778 executions and five Python
suites with 60 tests. Four additional private integration tests exercise
synthetic C4FM through the actual receiver and codec, checking publication,
discard accounting, route replacement and injected-source handoff. The private
reader passes nine checks, the receive harness passes 31 lifecycle checks, and
all 18 existing injected-probe reader checks still pass.

Raw application size grows by 424 bytes to 1,035,124. The packaged application
still has 1,024 bytes free, with 140 padding bytes. Static RAM remains 72,572
bytes; the nested stack bound remains 24,624 bytes with the full 1,088-byte
reserve and 20 additional bytes. Fast flash uses 242,004 of 245,760 bytes.
All 704 repeaters and all 24,499 original boot-picture bytes pass verification.
These are build and diagnostic checks, not evidence of improved live speech.

The original strict comparison flags the four-byte growth in the speech service
function. A separate exact-image review retains that failure and accounts for
the intentional diagnostic predicate. The long refill path still has the same
349 reachable instructions and 176-byte stack chain. The shorter startup
critical section adds one instruction to exclude RF sessions from injected
output counters. RAM objects, initialized RAM and codec objects are identical.
Independent reviews also check the DAC predicate, inlined output observation,
publication and RF hook ordering. These checks support a bounded diagnostic
trial; they do not establish new hardware timing or reception performance.

Installation completed with the expected build and unchanged settings, channel
and APRS records. Hacker theme and calibration remained valid. A subsequent
15-second passive receive check at temporary level 0 recorded no RF or injected
speech units, no playback shortages and no overflow or timing faults. The
frozen schema-4 block matched the current session and accounted for all units,
with 2,061 DSP wakes. Records and baud were restored, the radio returned Home,
and the port closed. This validates diagnostic collection without a coordinated
signal; live RF continuity and speech quality still need a new transmission.

The first coordinated live trial of this diagnostic build accounted for all
1,595 accepted units: 1,378 decoded publications, 163 rejected publications,
13 aborted working units, 31 discarded queued units and 10 discarded held
units. There were 133 observed arrival intervals over 150 ms, with a maximum
of 1,264 ms, and 87 empty playback shortages. No pending-work shortages,
begin-stage deferrals, overflow or timing faults occurred. There were 1,139
pending-stage deferrals. These count deferred work, not automatically lost
units. All 33 settled lightweight ADC windows had zero rail hits.

The operator heard only occasional word endings, with very choppy speech but
less noise and digital distortion. PTT was released afterward. The operator
clarified that the longer transmission may have been broken up a few times.
Reception continued over roughly a minute of snapshots, so this cannot be
treated as a fixed ten-second or uninterrupted trial. Arrival gaps may include
transmission pauses.
The final route exit discarded five queued units, one held unit and 320 of the
11,904 total discarded published PCM samples. Published PCM must not be added
again to the unpublished-unit accounting. Padding failures on 159 accepted
inputs cannot be subtracted from the 163 rejected publications to obtain an
exact codec-only failure count. The results establish interrupted delivery and
local audio discards, without isolating every cause. Records and baud were
restored, the radio returned Home, and the port closed.

### Preserving audio across RF gaps

Build `6e5fce0408fddc2d` preserves accepted speech across an arrival gap when
queue capacity is available. An internal marker resets codec history before
the first post-gap unit is decoded. Earlier queued, working, held and published
audio can finish in order. Nonvoice, route, source and congestion cancellation
remain unchanged. The change does not reconstruct missing RF frames or insert
their elapsed silence; real shortages and bounded playback delay remain.

The old code fails the same missing-frame playback regression by stopping DMA.
The new code passes 34 focused probe-enabled tests, 17 probe-disabled tests and
seven private serial RF accounting tests. Full verification passes 51 Rust
suites with 1,784 test executions, five Python suites with 60 tests, and the
retained native-code stack audit. All 704 repeater records and all 24,499
original boot-picture bytes pass verification.

The change adds 96 bytes to the raw application, now 1,035,220 bytes. The
packaged application has 1,024 bytes free and 44 padding bytes. Static RAM
remains 72,572 bytes. The nested stack bound remains 24,624 bytes with the full
1,088-byte reserve and 20 additional bytes. Fast flash uses 242,100 of 245,760
bytes. These results verify the build and host playback model; a new live trial
is required to assess audible improvement.

Exact-image review confirms unchanged interrupt, refill, startup and publication
code. The conservative DSP comparison initially flags a relocated waker table
and an anonymous constant; a separate review binds their contents and consumers
and confirms equivalence. That initial mismatch remains retained. The RF
callback adds eight local stack bytes without increasing the full nested bound.
The synthesis frame remains 136 bytes; its new initialization path is 204 bytes,
below the existing 260-byte BEGIN path. Initialization is bounded, but its live
elapsed time still needs measurement under the unchanged timing guards.

Installation completed with the expected build, unchanged settings, channel
and APRS records, Hacker theme and valid calibration. A 15-second passive check
at temporary level 0 returned a valid frozen RF probe with 2,062 DSP wakes,
zero accepted or injected units and no playback or timing faults. Session and
accounting checks passed. Records and baud were restored, the radio returned
Home, and the port closed. This checks installation and passive operation;
marked-unit processing and audible improvement await a new live transmission.

The subsequent live trial sounded much better to the operator, but speech
remained very choppy, with only occasional word endings initially reported.
One settled reception plateau accounted for all 845 accepted units as 770
decoded and 75 rejected publications. Reception later resumed. Final accounting
was 1,115 accepted, 997 decoded, 113 rejected and five unpublished units discarded
at route exit. All five units and all 224 discarded published PCM samples match
the final route-exit snapshot. No earlier working, queued, held or published
audio loss was recorded, confirming the intended preservation behaviour.

There were still 109 observed arrival gaps over 150 ms and 84 empty playback
shortages, with no pending-work shortages or BEGIN deferrals. Maximum observed
BEGIN and advance times were 209 and 671 microseconds. No overflow, timing-budget
faults or late ADC/DAC events occurred. The 16.56-second maximum arrival gap
includes a pause between reception periods. Different transmission patterns
prevent a controlled loss-rate comparison with the earlier build. Improved
sound quality does not yet establish continuous intelligible speech. Records
and baud were restored, the radio returned Home, and the port closed.
