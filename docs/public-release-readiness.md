# Public release checklist

Reviewed on 3 December 2026. Tracked in
[issue #10](https://github.com/amirhadzi/rt950-community/issues/10).

No concrete privacy blocker was found in the source, retained GitHub records or
build artifacts reviewed below. The firmware can be published as experimental
source without waiting for every decoder or battery test to finish. Those limits
must stay clear in the README and release notes.

The repository is still private. This review did not change visibility, merge
pull requests, tag firmware or operate a radio.

## Source and release version

The current GitHub default branch is `main` at
`f1dc2715182d1a2b8e938f8d93652d8b3ac42a03`, which merged PR #4. Some local
checkouts still point to the earlier initial commit; use GitHub's current head
when preparing the release.

The tested firmware implementation is
`8a0c2b86fd3b414684ced682f99d7192c10af2d4`, based on upstream revision
`6dfee849f9b43fed4978e9ded2ab74854a9b57b1`. Firmware inputs in `overlay/`,
`tools/` and `profiles/` are unchanged between that implementation and web-client
integration `9d20a910e4c40ba5c2947323e99423a72dab9fbc`.

The public [experimental release](https://github.com/amirhadzi/rt950-web/releases/tag/v0.1.0-experimental)
already contains the verified neutral `tx-bench` and `rx-game` packages, source
archive, checksums and notices. The firmware repository currently has no releases.
Do not present private personal images, normal TX builds or old artifacts as
additional verified downloads.

## Audit completed

| Area | Coverage and result |
| --- | --- |
| Pushed Git history | Five pushed branch heads and all seven advertised PR refs: 85 commits, 534 file blobs, 15,591,663 bytes. No detected credentials, personal filesystem paths, radio backups, WADs, field recordings or private game packs. |
| Local development history | The initial all-ref review covered 142 commits and 558 blobs. Local-only work was checked separately; it is not exposed just by changing GitHub visibility. |
| Public assets | The game pack matches the original fixture generator. Large settings/APRS golden files are generated test fixtures. Four apparent credential assignments were synthetic test tokens. |
| GitHub discussions | Six issue bodies and four PR bodies reviewed. No issue comments, inline reviews, review summaries or commit comments existed at this snapshot. Repository Discussions are disabled. |
| Actions logs | All 17 retained run-log archives downloaded and scanned. |
| Actions artifacts | All 30 retained artifact archives downloaded and scanned. They contain 27 neutral verification logs and three static web previews. No firmware binaries, backups, recordings or game packs were present. |
| Log/artifact text | 184 text files, 10,227,821 bytes scanned. No matches for the configured credential, operator-path, radio-identity, private-network or received-message patterns. |
| Wiki | Wiki setting is enabled, but its Git endpoint returned Repository not found with authentication that could read the private source repository. No readable wiki history was available. |

This was a pattern scan and targeted content review. It is not proof that every
possible secret or private phrase is absent. No dedicated secret scanner was
installed. Raw audit downloads and detailed receipts remain in ignored local
storage. No history rewrite is indicated by the findings.

Keep private profiles, captures and artwork under `private/` or outside the repo.
Ignore rules do not prevent an arbitrary JSON, PNG, JSONL or log elsewhere from
being committed. Continue reviewing staged filenames and contents.

## Before changing visibility

1. Review and merge the intended documentation and web-client changes into the
   chosen default branch. PRs #7 and #9 are stacked web work; PR #5 is separate
   companion work and need not ship with this release. Record which revision is
   the public starting point. Do not publish an unreviewed branch merely to make
   the issue list look finished.
2. Check any new commits, PR text, logs and artifacts added since this audit.
   Preserve the upstream licence, required notices and RT950 Community branding.
   Keep the project described as noncommercial community source.
3. Choose whether the existing `rt950-web` experimental release remains the
   download source, or whether the firmware repository gets its own prerelease.
   If copying the existing release, preserve the source/archive pairing and exact
   hashes. A new firmware image or variant needs its own build, resource, package
   and dry-run evidence.
4. Check that the default README links to [Getting started](getting-started.md),
   [Web flashing](web-flasher.md), [recovery](install-recovery.md), current
   downloads, [Contributing](../CONTRIBUTING.md) and the limitations below.
5. Obtain the owner's approval for the visibility change. Changing the web repo
   to public did not authorize publishing this separate repository. Review the
   [GitHub visibility consequences](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility)
   before the switch, including public Actions history and logs.
6. After the switch, check the anonymous clone, README links and downloads. Set
   branch protection and required checks on `main`, enable available secret
   protection, and establish a working private security-reporting route. `main`
   was unprotected at the time of this audit.

## Keep these limits in the release notes

- The images are experimental and unsigned. A matching checksum checks integrity,
  not publisher authenticity.
- Supported pager implementations are POCSAG 1200/2400 and FLEX 1600/2. Header or
  sync counts do not prove complete message reception. Independently matched live
  pager accuracy remains open.
- ADC rail events, sustained operation and battery life still need measurements.
- Surveying uses one receiver sequentially. It is not wideband I/Q capture and
  can miss bursts while tuned elsewhere.
- USB and Bluetooth web control were reported working by the operator. Physical
  browser flashing and the new audio/picture/tool operations are not yet verified
  on the handset.
- Browser updates require compatible installed firmware and the original
  same-radio recovery inputs. Stock migration uses the native Console workflow.
- The public game is an original test room. E1M1/WAD assets and personal artwork
  are not included.
- The neutral bench image has no spare application flash blocks. Follow the
  [recorded resource budgets](reception-update-verification.md) before adding code
  or assets.

A supervised browser flash is required before describing the web updater as
hardware-validated. It is not required just to publish experimental source with
the limitation stated. Record the exact package hash, dry run, complete install,
post-restart build ID, settings/appearance checks and recovery outcome for any
future hardware claim.
