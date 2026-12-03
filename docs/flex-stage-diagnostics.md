# Passive FLEX stage diagnostics

Local work item: expose where live FLEX attempts stop after header detection, without changing decoding, integrity gates, routing or inbox acceptance. This change retains no samples, message text, addresses or identities.

Normal user builds include a compact `flexstage` line in ordinary UI readback:

```
flexstage primary_fiw=4 calibrated_frames=2 read=2 idle=1 unreadable=1 bad_words=9 lost_entries=1 rejected=2 scope=attempts
```

All eight counters are saturating unsigned 32-bit totals since boot across all pager routes. The line is omitted when the source does not implement hardware quality measurements. Bench replay bypasses the live callback and does not enter these totals. A single line uses one coherent snapshot; separate lines/pages may be read at different times.

| Field | Meaning |
|---|---|
| `primary_fiw` | The primary demodulator accepted a frame information word. The payload has not necessarily arrived. |
| `calibrated_frames` | The calibrated demodulator collected a complete frame, before phase/message parsing. |
| `read` | A completed phase had a usable block information word and was walked by the parser. This does not establish payload integrity. |
| `idle` | A completed phase's block information word indicated idle. |
| `unreadable` | A completed phase's block information word or structure could not be used. |
| `bad_words` | Uncorrectable/erased codewords reported by completed phases. This is not BER. |
| `lost_entries` | Entries reported unusable by the existing phase parser, including invalid message bounds. This is not an exhaustive error count or a count of known messages. |
| `rejected` | Parser page attempts withheld by the calibrated filter or the existing application conversion gates. This combines checksum/error, fragment, unsupported-type and address-conversion failures; it does not diagnose one particular cause. |

Completed phase attempts are `read + idle + unreadable` (each component saturates independently). Both demodulators see the same input and can report the same RF frame, so these are **decode attempts, not unique frames, messages or transmissions**. Their counts should not be divided to claim a reception success rate. The existing deduplicated header and queued-candidate totals retain their existing behavior; rejected counts exclude duplicate valid pages.

The only streaming-parser API change is returning the existing phase summary from `Frame::pages`; its callback filter is unchanged. Core wrappers forward content-free stage events. The live firmware updates a small protected aggregate; `Device` adds one 32-byte copy. No decoder instance grows and no additional event queue is allocated. Integrated ARM flash/RAM/nested-stack checks remain required.

Acceptance uses synthetic inputs: valid and corrupted BIW/address words, full-message checksum failures beyond the display cutoff, calibrated tone/fragment rejection, repeated-frame deduplication, counter saturation and worst-case text-line length. Tests also verify that readback issues no radio commands or settings changes.

Focused selectors in an isolated prepared checkout:

```
cargo test --locked -p ferrite-core --lib flex_
cargo test --locked -p ferrite-app --features hacker --lib uistate::flex_stage_tests
```

The separate calibrated-polarity change also exercises `Frame::pages` summaries and unchanged filters in `uflex --test stream`. No physical performance improvement is claimed by these diagnostics alone.

Validation: the commands above passed all eight selected tests (seven core, one readback) with the pinned `nightly-2026-10-01` toolchain and offline dependencies. User-build readback was tested with `hacker`, without `bench`. The aggregate itself is exactly 32 B; the firmware lock's borrow state and one `Device` copy bring the expected ARM persistent increase to about 68 B before linker layout. Final ARM resource audits remain the integration gate.
