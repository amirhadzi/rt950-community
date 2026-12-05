# UI stack bounds

The firmware stack check follows the linked image, including linked self-calls.
Its memo and active-path keys include drawing exclusions and recursion counts.
An unrecognised call cycle fails the check. Sorting calls only makes the report
stable; it is not the recursion bound.
Only instructions within unambiguous ELF function extents are used, excluding
linker fill that can resemble branches. An unlinked self-branch is omitted only
for a zero-frame loop or a complete immediately preceding unconditional stack
restoration. Direct branch targets may enter at the first restore, but none may
enter later in the epilogue or at the self-tail and skip restores.
Single-register stack pre-index saves and post-index restores are counted too.

`canvas::Rec` accepts at most four nested `OP_BAND` records. A fifth entry marks
the recording unusable, and the existing drawing fallback produces its pixels.
Failed entries do not consume depth and are not paired with a leave. The drawing
closure still runs when recording fails, preserving the existing fallback
behaviour. As before, the fallback requires a repeatable drawing closure; it
does not roll back arbitrary captured state. The recording buffers in `fresh`
and `band_out` keep their capacity. `band_rec`'s temporary pixel buffer is
smaller. `band_out` retains its maximum recording plus two full-width pixel
rows. Both transfer more bands to reduce stack use.
In-screen regions stream those consecutive pixel chunks through one address
window, avoiding extra LCD command traffic as the buffer shrinks. The clock hook
still runs after each chunk. Out-of-screen regions keep per-band windows because
the physical controller clips address windows rather than their pixel payload.
Current radio callers request at most 240 columns, so the 480-pixel minimum tail
does not further clamp their width. The generic drawing API can accept larger
values; future callers must preserve that condition or revisit this buffer size.

The construction invariant is local to the current firmware: `Rec` is the sole
`Record` implementation, all raw recording writes are in `canvas.rs`, and
`region` emits nested region headers and ends through paired helpers. Recording
buffers are private and never populated from received traffic. Adding another
writer requires preserving this invariant or validating its output before replay.

The stack checker counts the outer invocation plus four nested invocations of
both `Rd::op` and `replay`. This includes the valid path from `fresh` through
`replay`, `band_rec`, `bands` and a second `replay`. A source-consistency test ties
the checker's limit to `REC_MAX_DEPTH`. Existing drawing exclusions and the
1,088-byte reserve are unchanged.

Other bounded calls are documented beside `RECURSION_LIMITS` in
`overlay/tools/stackcheck.py`: outlined fills recurse with black once; Compose
and Log resolve their invalid selection once; ACARS can resolve its unchecked
state and then its hidden selection; the console changes Start to Run before
recalling itself; decimal grouping divides a `u32` by 1000. These count at most
2, 2, 2, 3, 2 and 4 active invocations respectively. Log and ACARS rendering use
the same store snapshot throughout the call.

`remote_unkey` calls `press` with `false`, so its descendant key-down branch is
infeasible; key-up remains in the graph. An ordinary press outside that context
still includes key-down. These source invariants must be reviewed when the
corresponding branches change.

Validation covers pixel equality at the recording limit and after fallback,
refusal leaving the panel untouched, matching successful entries and exits,
call-order independence, exact recursive frame counts, unknown-cycle rejection,
and linked-call versus conditional-branch parsing. The full image must still
pass the stack and flash checks after linking. Host rendering tests do not prove
radio timing or physical stack high-water usage.
