# Local work items prepared for GitHub

These records keep ownership and acceptance checks with the source. They have not been posted as new GitHub issues or comments.

The three profiles in [historical verification](verification.md) were checked at
implementation commit `206cfcb`. The later private Signals build has separate
[build](signals-verification.md) and [handset](signals-handset-verification.md)
records. Those results remain tied to their exact inputs. The final reception
update now has a [completed three-profile matrix](reception-update-verification.md)
at `8a0c2b8`, with matching neutral local/CI firmware hashes. Publication,
independent reception comparisons, physical pixels and battery measurements
remain separate open work.

## Reception integrity — Codex reception agent

Related: existing issues [#1](https://github.com/amirhadzi/rt950-community/issues/1)
(independently matched live pages) and [#3](https://github.com/amirhadzi/rt950-community/issues/3)
(companion diagnostics).

Discard interrupted FIFO pages rather than presenting truncated text as complete. Preserve already completed pages, prevent cross-frequency duplicate suppression, and expose receive discontinuity diagnostics. Acceptance: synthetic baud/polarity/batch interruptions, new synchronisation, queue and diagnostic tests; ARM fast-flash/stack checks. Independent live-page validation remains open and needs the shared hardware lease.

## Observation records and survey — Codex root and survey agent

Add a bounded 16-channel receive survey, fresh acquisition timestamps, explicit observation gaps and versioned JSONL export. Acceptance: no stale-meter exposure, no mixed RF path plan, no persistent channel edits, exit restores reception, PTT cannot transmit during a session, host capture handles loss/restarts, simulator screen and ARM resource checks.

## Optional E1M1 game — Codex game agent

Build an original reduced engine and a local WAD-to-asset converter. Acceptance: authentic E1M1 geometry in a private asset build, bounded state and rendering, movement/collision/doors/shooting/pickups/exit checks, BACK exit, no radio transmit actions used as game input, build resource checks. Public source includes only original code and synthetic assets; original game data stays outside version control. This is not a Doom95 executable or the complete original Doom engine.

## Release preparation — Codex root

Related: existing issue [#2](https://github.com/amirhadzi/rt950-community/issues/2)
(clean build and private profile boundary). Keep neutral community defaults,
pinned upstream inputs, asset/profile separation, synthetic reproductions and
precise evidence claims. Publication follows the final source, artifact and CI
gates below. Hardware installation and independent reception claims have their
own evidence boundaries.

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
private. Build verification alone does not establish a handset installation;
the later [acceptance record](signals-handset-verification.md) documents its
separate installation and the remaining physical-display confirmation.

Implemented and verified: [opening-area build results](opening-game-verification.md).
That opening-only image had 25 KiB free application flash, up from 2 KiB.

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
The historical Signals image has 29 KiB free application flash, retains the personal assets,
and passes the unchanged hardware resource limits. Installation and bounded
[handset acceptance](signals-handset-verification.md) are now recorded; the
remaining display and reception evidence is listed there explicitly.
The current reception update supersedes it with a verified 26 KiB margin in the
normal private TX game image; see [current results](reception-update-verification.md).

## Key-tone reception continuity — Codex root

Related: Reception integrity and existing issue #1. Investigate and reduce
avoidable pager receive interruptions caused by navigation tones while preserving
the intended user feedback and receive ownership. Acceptance: focused tone/route
regressions, unchanged receiver configuration outside the intended path, normal
user-build and bench-build audits, and separate steady-state versus navigation
counter evidence. A reduction in deliberate skips is not an independently
verified decoding improvement. Integrated and build-verified at `8a0c2b8`;
the separate [handset record](reception-update-handset.md) owns the navigation
comparison and its limits.

## Normal-build ADC diagnostic telemetry — Codex reception agent

Related: Reception quality and existing issues #1/#3; Codex root owns integration.
Expose the bounded evidence needed to investigate persistent ADC rail events in
normal user builds. Define the sample path, acquisition interval and scope of
each measurement; distinguish raw capture from conditioned audio and RF gain.
Acceptance: synthetic bounds/rollover/inactive-state checks, no content retention
or receiver changes from reading telemetry, bounded RAM and task/interrupt cost,
and normal-build resource audits. The analog cause and independently matched
pager performance remain separate field checks. Integrated and build-verified
at `8a0c2b8`; see [counter definitions](adc-diagnostics.md) and
[current verification](reception-update-verification.md).

## Calibrated FLEX polarity and stage evidence — Codex reception agents

Related: Reception integrity and existing issues #1/#3. The calibrated fallback
now supports both polarities with independent bounded synchronization candidates.
Synthetic tests cover inversion, modest clock drift, resets, message integrity
and unchanged format filtering. Eight passive stage counters distinguish primary
FIW acceptance, calibrated completed frames and phase/parser outcomes; totals
are attempts across both demodulators, not unique traffic or a success rate.
Integrated in the final matrix. Neither change establishes the historical
missed-page cause or independently matched live decoding.

## Final release matrix and publication — Codex root

Related: Release preparation and existing issue #2. Codex release agent owns the
documentation audit; implementation owners supply focused results. GitHub issues
and publication have not been changed by this local documentation work.

Acceptance before publication:

1. Freeze the merged reception changes and record the exact community commit,
   generated source tree and pinned upstream revision. Inventory the neutral
   `rx`, `tx`, `tx-bench` and supported `rx-game`/`tx-game` variants intended for
   release; do not carry older-profile results forward as current evidence.
2. Complete the selected host/simulator checks, ARM flash and nested-stack audits,
   packaging verification and unsigned flash dry run for every published variant.
   Recheck the private operator/game profile locally, including exact preservation
   of its assets, without adding those inputs or outputs to public artifacts.
3. Run the neutral CI matrix on the final candidate and link its actual results.
   Meet issue #2's synthetic-override and clean-checkout acceptance as well as the
   neutral build. Record hashes, build IDs, resource margins and remaining limits
   in the release evidence; update the historical CI snapshot in project status.
4. Review the source/archive and reachable history for private operator inputs,
   radio traffic, personal paths and credentials. Package only the selected
   neutral firmware, original fixtures, checksums, source and required notices.
   Provide the exact unsigned installation/dry-run and recovery prerequisites.
5. Reconcile issue ownership and outstanding acceptance, then publish the reviewed
   source/tag and experimental release. State the supported pager modes and the
   unresolved independent-decode, ADC, sustained-performance and battery limits.
   Keep private builds, WAD-derived assets and field records local.

Status: implementation frozen at `8a0c2b86fd3b414684ced682f99d7192c10af2d4`;
neutral `tx-bench`, neutral `rx-game` and the private normal `tx-game` completed
their local pipeline. The neutral artifacts match
[successful CI run 46992597397](https://github.com/amirhadzi/rt950-community/actions/runs/46992597397).
The repository remains private and [PR #4](https://github.com/amirhadzi/rt950-community/pull/4)
is a draft. The source/history privacy review excludes operator inputs and field
traffic. The candidate bundle pairs only the two verified neutral images with
source, checksums and required notices; private firmware and stale local audit
files are excluded. [Installation and recovery prerequisites](install-recovery.md)
now cover the backup-aware dry run and complete package installation.
Issue reconciliation and reviewed publication remain separate steps; no public
release or visibility change is claimed here.
Only the two verified neutral variants are current public-artifact candidates.

## Static radio web client — Codex root

Related: [issue #6](https://github.com/amirhadzi/rt950-community/issues/6), with
protocol, updater and hosting agents owning their isolated modules. Add direct
Chrome USB serial and BT513 BLE control, local survey observations/exports,
validated cable firmware updates and static GitHub Pages delivery. Acceptance
includes framed protocol and failure-path tests, explicit preflight/install
boundaries, complete MCU/SPI verification, private-data packaging boundaries and
responsive synthetic browser checks. Initial stock migration remains outside the
compatible-update path. Physical browser hardware claims require separate checks.
See [the client guide](web-client.md) for hosting, releases and support limits.
