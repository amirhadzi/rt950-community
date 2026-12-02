# Local work items prepared for GitHub

These records keep ownership and acceptance checks with the source. They have not been posted as new GitHub issues or comments.

Implementation and the selected host, simulator, ARM and packaging checks are
complete for the three profiles in [release verification](verification.md).
Independent reception comparisons and the listed handset measurements remain open.

## Reception integrity — Codex reception agent

Related: existing issues #1 (independently matched live pages) and #3 (companion diagnostics).

Discard interrupted FIFO pages rather than presenting truncated text as complete. Preserve already completed pages, prevent cross-frequency duplicate suppression, and expose receive discontinuity diagnostics. Acceptance: synthetic baud/polarity/batch interruptions, new synchronisation, queue and diagnostic tests; ARM fast-flash/stack checks. Independent live-page validation remains open and needs the shared hardware lease.

## Observation records and survey — Codex root and survey agent

Add a bounded 16-channel receive survey, fresh acquisition timestamps, explicit observation gaps and versioned JSONL export. Acceptance: no stale-meter exposure, no mixed RF path plan, no persistent channel edits, exit restores reception, PTT cannot transmit during a session, host capture handles loss/restarts, simulator screen and ARM resource checks.

## Optional E1M1 game — Codex game agent

Build an original reduced engine and a local WAD-to-asset converter. Acceptance: authentic E1M1 geometry in a private asset build, bounded state and rendering, movement/collision/doors/shooting/pickups/exit checks, BACK exit, no radio transmit actions used as game input, build resource checks. Public source includes only original code and synthetic assets; original game data stays outside version control. This is not a Doom95 executable or the complete original Doom engine.

## Release preparation — Codex root

Related: existing issue #2 (clean build and private profile boundary). Keep neutral community defaults, pinned upstream inputs, asset/profile separation, synthetic reproductions and precise evidence claims. Produce local reviewable commits and verified update images. Publishing and hardware installation are separate steps.

## Opening-area game asset reduction — Codex root

Related: Optional E1M1 game and Release preparation above. Import only the original
starting area up to the first progression door, which becomes the demo finish.
Remove later geometry and unreferenced artwork while retaining the existing
16-pixel artwork quality. Keep full-level import available and preserve the
operator's boot artwork, palette and other profile inputs.

Acceptance: synthetic crop/remapping and closed-boundary tests; privately verify
the starting view and a walkable route to the finish; rebuild the personal image
with the normal flash, stack and packaging checks; compare actual packaged sizes
with the installed full-level image. Game assets and personal builds remain
private. This work item does not install the resulting image on the handset.

Implemented and verified: [opening-area build results](opening-game-verification.md).
The personal build now has 25 KiB free application flash, up from 2 KiB.

## Reception quality in user builds — Codex reception agent

Related: Reception integrity and companion diagnostics. Add a passive handset
view of existing audio health and narrowly exposed pager counters without
enabling the full bench feature. Distinguish global ADC rail counts, lost audio,
header/sync detections, queued pages and queue drops; lifetime totals must not
imply current-channel validation. Acceptance: meaningful scope/inactive-state
tests, UI clipping and navigation checks, no receive or transmit configuration
changes from the view, normal user-image flash and nested-stack audits.

## Survey channel waterfall — Codex survey agent

Related: Observation records and survey. Add bounded channel-by-pass history
from accepted RF readings, preserving missing-data cells and partial passes.
Keep measured acquisition time separate from UI time and retain the original
statistics view. Acceptance: stale/wrong-frequency/gap/wrap cases, bounded state,
selection and view changes while sampling, start/stop/restoration and transmit
refusal, rendered UI and integrated resource checks. The display remains a
sequential survey, not simultaneous multichannel reception.

## Lossless repeater-table packing — Codex assets agent

Related: Release preparation. Dictionary-code repeated record fields to recover
MCU flash while retaining every operator record and exact field value. Keep raw
format support where packing is unsuitable. Acceptance: synthetic round trips
and malformed-input checks, unchanged nearest-repeater selection, independent
verification of the packaged personal table, and measured net flash/stack use.

## Integrated signals release — Codex root

Integrate the three work items above with the opening-area game and all existing
personalisation. Run the required host, simulator and packaging checks, inspect
the new views, report measured flash/RAM/stack margins, and prepare a public
source archive containing only original code and synthetic test data. Hardware
installation and live reception claims remain separate from these checks.

Implemented and build-verified: [integrated signals results](signals-verification.md).
The new image has 29 KiB free application flash, retains the personal assets,
and passes the unchanged hardware resource limits. Installation and bounded
[handset acceptance](signals-handset-verification.md) are now recorded; the
remaining display and reception evidence is listed there explicitly.
