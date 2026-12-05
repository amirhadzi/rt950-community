# Private speech timing probe

This diagnostic exists only when both `c4fm-speech` and `rx-audio-probe` are
compiled. It does not change the playback rules, buffer sizes or timing guards.
It adds a 136-byte RAM block and bounded counter updates. Those updates remain
inside the existing timing measurements. The exact image still needs its own
flash, stack and timing checks.

Run the approved five-unit-per-100-ms private playback fixture. Stop the test and
return Home before requesting `voice-test diag`. The command accepts no address
or length and exposes only these 34 words. General `mem` and `mem32` access stays
behind `bench`, which this probe does not enable. The response contains eight
four-word rows and a final two-word row, using uppercase eight-digit hexadecimal
words. Each row starts with two
spaces, an eight-digit byte offset, and two spaces before the first word:

```text
  00000000  43565031 00000003 00000088 00000000
```

Offsets are `00000000`, `00000010`, through `00000080`. No 136-byte snapshot is
placed on the task stack; each word is loaded atomically as its row is written.
An active test is refused. Do not start another test during the response; a
restart produces a busy or incomplete response, which the host must reject.
The simulator can show the empty header but supplies no handset measurements.

The ELF symbol is `RT950_C4FM_PROBE`, a `repr(C)` array of 34 aligned 32-bit
atomic words. Bind a capture to the exact build and retained ELF hash. An ELF
symbol-table lookup such as `arm-none-eabi-nm -S --defined-only firmware.elf`
can verify that this symbol is 136 bytes (`0x88`) in RAM. Its address is provenance
only; the diagnostic command neither receives nor dereferences a user address.

| Word | Meaning |
| --- | --- |
| 0 | Magic `0x43565031` |
| 1 | Schema version, 3; versions 1 and 2 use the original 112-byte block |
| 2 | Block size, 136 bytes |
| 3 | Flags: bit 0 active test, bit 1 unit being processed; zero when frozen |
| 4 | Test units accepted by DSP |
| 5 | Largest gap between the first accepted units of consecutive five-unit groups, in 2000 Hz wall-clock ticks |
| 6 | Largest gap between accepted units within a group, in the same ticks |
| 7 | Longest begin call, microseconds |
| 8 | Longest advance call, microseconds |
| 9 | New-unit admissions stopped at the current work or total admission limit |
| 10 | Pending-stage admissions stopped at the work or total admission limit, including the reduced allowance for a deferred DAC refill |
| 11 | Units completed in one elapsed ADC wake |
| 12 | Units completed in two elapsed ADC wakes |
| 13 | Units completed in three elapsed ADC wakes |
| 14 | Units completed in four or more elapsed ADC wakes |
| 15 | Incomplete working units discarded |
| 16 | Sum of elapsed ADC wakes for those discarded working units |
| 17 | Underflows with no queued input, working unit or retained ready unit |
| 18 | Underflows with an incomplete working unit |
| 19 | Encoded queue entries discarded by underflow or reset |
| 20 | Completed retained float frames discarded before PCM publication |
| 21 | Last nonempty discard reason: 1 underflow, 2 reset/cancellation |
| 22 | State immediately before that discard, packed as described below |
| 23 | ADC service wakes observed during the test |
| 24 | ADC wake index where the most recent unit began |
| 25 | Most recent accepted input's wall-clock tick value |
| 26 | Most recent five-unit group's first wall-clock tick value |
| 27 | Greatest completed-unit elapsed ADC wake count |
| 28 | Shortest elapsed time from the ADC interrupt timestamp to just before synthesis, microseconds; `0xffffffff` if never observed |
| 29 | Longest elapsed time at the same observation point, microseconds |
| 30 | Largest delay from the ADC interrupt timestamp to DSP wake processing, microseconds |
| 31 | Longest DSP time before modem feed, including DAC service, front-end conversion, USB and routing checks, microseconds |
| 32 | Longest modem feed time, microseconds |
| 33 | Number of pre-synthesis observations |

Version 3 appends words 28 through 33 without changing the earlier fields.
The component maxima are independent; do not add or subtract them as if they
belonged to one wake. Component updates may precede cancellation without a
pre-synthesis observation. With zero observations, word 28 retains its sentinel
and word 29 is zero. The values include preemption while the DWT timer runs.
Observations include active test wakes with no ready speech unit or a skipped
receive block; their minimum is not restricted to deferred begin attempts.
The pre-synthesis timestamp excludes its own counter stores and subsequent
admission checks; those operations remain charged to the unchanged timing
limits. These measurements describe the injected test's live receive workload,
not controlled RF acquisition or a worst-case execution bound.

## RF continuity mode, version 4

The same 136-byte block starts an RF session when DSP installs a new C4FM voice
decoder claim. It does not allocate another buffer or change decoding, playback,
queue limits or timing guards. Internal resets and missing frames keep this
session running. Leaving the route or replacing the decoder records its final
software state and freezes the block. Read it with the existing `voice-test diag`
command after returning Home. No gain setting or received payload is included.

Version 4 requires magic `0x43565031`, size 136 and flags exactly 4 for a frozen
RF result. Flags 5 and 7 mean active RF and must be rejected by a frozen reader.
An empty boot block is version 3, not RF evidence. Starting an injected test
replaces the block with the unchanged version 3 layout; stopping that test leaves
version 3 frozen until a new C4FM claim starts an RF session. RF mode does not
enable or reset the separate injected-output measurements or their DMA counter.

The following words change meaning in version 4. Words 7 through 10, 15,
17 through 24 and 28 through 33 otherwise retain the descriptions above, with
RF units in place of injected units. Word 20 is a completed but unpublished
float frame and is therefore included in RF input accounting.

| Word | RF meaning |
| --- | --- |
| 3 | Bit 2 identifies RF; bit 0 active and bit 1 working retain their meanings |
| 4 | Accepted RF voice units, including padding-failed markers |
| 5 | Largest gap between consecutive complete VD2 frame callbacks, in observed 24 kHz samples |
| 6 | Count of those gaps strictly greater than 3600 samples (150 ms) |
| 11 | Decoded units published to software PCM |
| 12 | Rejected units published as silence, all codec rejection statuses combined |
| 13 | Accepted units whose fixed VD2 padding failed |
| 14 | Nonvoice header/mode clear events |
| 16 | Already-published software PCM samples discarded before DAC copying |
| 21 | Last nonempty discard reason, using the RF codes below |
| 25 | Observed-sample clock at the latest complete VD2 frame callback |
| 26 | Wrapping observed-sample clock since this RF claim |
| 27 | Reset/clear events, reasons 2 through 6; excludes underflow events |

RF reasons are 1 underflow, 2 route/claim exit, 3 a history boundary after an
arrival gap over 150 ms, 4 nonvoice header/mode, 5 queue congestion and 6 an internal
Voice reset. Every destructive software clear is observed first. The last
nonempty snapshot survives later empty resets and the final stop.

When a gap arrives with room for five units, prior queued, working and completed
audio is retained. The first new unit carries an internal packed history marker.
Only when that unit reaches BEGIN does the codec reset, before decoding it;
already-published PCM and DMA audio remain in order. That reset records reason 3
with a zero-loss snapshot. It increments word 27 without changing any discarded
unit/PCM counter or replacing the last meaningful loss snapshot. A first burst
after a long wait may also carry a marker, but has no preceding arrival gap.
Markers removed by a later hard clear do not count as executed history resets.

Route/source changes, nonvoice headers, queue congestion and real underflow
retain their existing clearing rules. A simultaneous gap and congestion is
reported as congestion, since preserving that input would exceed the queue.
The normal startup reserve, quiet fallback and DMA tail drain still apply;
preservation does not promise uninterrupted output or recover missing RF units.
No silence is inserted for missing RF airtime: this preserves received audio
order rather than its original wall-clock spacing. Retained backlog can add
latency within the existing fixed queue capacity.
The marker uses packed bit 7; invalid-padding units keep bits 1..6 set with bit 7
clear until explicitly marked. The public injected-input guard still rejects
all upper bits. The wire layout and schema 4 accounting equation are unchanged.

The clock advances by the actual number of samples passed to Voice. Callback
timestamps have input-block resolution, normally 192 samples or 8 ms. First
arrival has no previous gap. Subtraction handles one clock wrap; intervals of
one complete 32-bit wrap or more are not distinguishable. These are sample
intervals, not PTT duration, RF airtime or a measured missing-frame denominator.

After a complete freeze without saturated counters, accepted word 4 should equal
published words 11+12 plus discarded pending/queued/held words 15+19+20. Word 16
overlaps published units and is not added to that equation. The two physical DMA
halves remain outside the software snapshot. Published PCM is not proof that
every sample reached the speaker or that the decoded voice bits were correct.

Padding word 13 counts admitted input, whereas rejection word 12 counts output
publication. A bad-padding marker can itself be discarded, so subtracting 13
from 12 does not identify codec-only failures. Empty and pending shortages remain
separate; a missing terminator can produce an empty final-tail shortage. Reset
and underflow event counts are not missing-packet or missing-voice-unit counts.

The RF claim can start before a requested runtime AF gain is applied. Its setup
and internal retune remain in the same diagnostic session. A level-specific
trial must confirm the selected gain and zero admitted RF units before asking
for its controlled transmission. Existing adaptive/FICH attempt counters and
individual codec rejection statuses are not included in this minimal mode.

Word 22 packs encoded queue length into bits 0 through 3, working into bit 4,
retained ready frame into bit 5, received terminator into bit 6, test source into
bit 7, and remaining software PCM samples into bits 8 through 17. Version 2 adds
the accepted-input count at that discard in bits 18 through 31, saturated at
16383. That value is unavailable as an exact position when it equals 16383.
Version 1 requires those upper bits to be zero and provides no position.

The snapshot is captured before the destructive clear. A later empty tail or
stop does not replace it, even if more input was accepted after the loss. The
two DMA halves are outside this snapshot. No RAM or wire-length change is needed
for version 2; old readers must reject its version rather than interpreting the
new upper bits as a PCM count.

For a pending unit, its one-based accepted-input ordinal is the captured accepted
count minus the captured queue length. Subtract one more for a zero-based fixture
index. Mapping that ordinal to an original fixture requires complete expected
acceptance, zero overflow and matching session/accounting checks. A legacy,
saturated or inconsistent snapshot cannot identify a fixture unit.

Stage times include any immediate PCM publication performed by that call.
Publication during DAC service is charged to the existing overall work counter,
not to these begin/advance maxima. Word 10 counts admission stops after useful
work as well as stops before a pending stage can run. The unit histogram measures
inclusive elapsed ADC wakes from begin to ready, including intervening deferral
wakes. It does not count C function calls. Aborted working units are recorded
separately, so they cannot disappear into a success-only timing distribution.

Arrival timing uses the existing TMR3 time driver, which continues while the
CPU sleeps. One tick is 0.5 ms. DWT cycle differences measure synchronous codec
and receive work, including the delay from the ADC event. They do not measure
arrival intervals across sleeping periods. Five-unit arrival-group interpretation is
valid only when all expected fixture units were accepted without overflow or
loss; one missing unit shifts the subsequent modulo-five grouping. Host send
and ACK timestamps do not establish these DSP arrival times.

The header is present at boot with zero measurements, except for the version 3
minimum-time sentinel. An accepted test start clears the measurement fields,
restores that sentinel and sets active. Underflow captures losses and keeps
the session active. Reset, lease expiry, cancellation and replacement of the
voice decoder capture losses first and freeze the block. Another start clears
it again. A frozen block is read-only until that next start. Counter increments
saturate at `u32::MAX`; input timing stops updating once its accepted counter
saturates. Wall-clock subtraction wraps modulo 32 bits, safe for this ten-second
test lease; no interpretation of a multi-wrap interval is supported.

After a complete stopped fixture, accepted units should equal completed histogram
entries plus aborted working units plus discarded encoded queue entries. A
retained-ready discard is already in the completed histogram, so do not add it
again. PCM publication counters and listening evidence remain separate. An empty
finite test can add one tail underflow because it contains no RF terminator.
