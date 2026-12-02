# Release verification — 2 December 2026

All three profiles below completed their host/simulator checks, ARM build,
fast-flash audit, nested interrupt stack audit, update packaging and flash dry run.
No physical handset was opened or flashed for these checks.

Subsequent authorised installation, the corrected personal E1M1 profile and
physical acceptance results are recorded in [handset verification](handset-verification.md).

Implementation commit: `206cfcb19e990b348d198ac88ce104551bcb2379`.
Generated source tree: `6fb060e54d2aedd9c41e2bbe1e5d112686601712`.
Upstream: `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`.
Toolchain: `nightly-2026-10-01`, target `thumbv7em-none-eabihf`, Ubuntu/WSL.
Later documentation-only commits do not change these firmware inputs.

## Verified profiles

| Profile | Build ID | Rust test executions | Python tests |
| --- | --- | ---: | ---: |
| Public `tx-bench`, game disabled | `d2104f083a77ce11` | 298 | 25 |
| Public `rx-game`, original Test room | `e798162b219d18d5` | 306 | 30 |
| Private `tx-game`, balanced E1M1 assets | `940811e779c984d9` | 306 | 30 |

These are the selected suites in `tools/build.py`, not a claim that every test in
the upstream workspace was run. They cover pager codecs and interruptions,
digital receive routing, decoder initialization and SSTV pixel equivalence,
survey timing/ownership/restoration, companion gaps/export, storage queuing,
operator identity, UI clipping/readback, game interaction and asset validation.
Two optional SSTV image-output tests remain ignored.

## Hardware budgets

The MCU application region is 1,036,288 bytes; RAM is 98,304 bytes. The fast-flash
tripwire remains 217,088 bytes. MCU usage below includes update-block padding;
the larger `.ffw` container also carries the ordinary SPI text/logo/template parts.

| Profile | MCU bytes written | MCU flash free | Fast flash used | Nested stack estimate / usable |
| --- | ---: | ---: | ---: | ---: |
| Public `tx-bench` | 1,026,048 | 10,240 | 213,176 | 24,644 / 25,200 |
| Public `rx-game` | 943,104 | 93,184 | 161,432 | 24,368 / 27,644 |
| Private E1M1 `tx-game` | 1,010,688 | 25,600 | 183,980 | 24,408 / 26,708 |

“Usable” already excludes the audit's existing 1,088-byte reserve. The remaining
margin is 556, 3,276 and 2,300 bytes respectively. The audit follows compiled call
paths and excludes documented impossible text-readback drawing paths. It is a
static estimate with an allowance for indirect calls, not a physical stack
high-water measurement. No RAM/flash budget was raised to make these builds pass.

The historical `sizelog` comparison also prints a growth warning. Its last
`ferrite-tx` baseline is `0be4816` from 21 November (780,156 ELF section bytes),
411 upstream commits before this project's pinned revision. The private image's
1,010,428 section bytes produce the reported cumulative 224.9 KiB increase.
That interval includes inherited SSTV, ACARS and APRS additions as well as this
project's changes and private assets. There is no historical ELF with the same
profile here to attribute the increase exactly. This historical comparison is
separate from the current flash, RAM and nested-stack limits reported above.

## Assets and image identities

The public game image contains the exact 9,218-byte original synthetic Test room
fixture once. Its compiled asset inputs were independently checked against that
fixture. Public builds use no WAD or operator profile.

The private E1M1 image contains the exact 53,216-byte imported pack once: world
textures at 16 pixels, sprites/weapons/face at 32. Its asset SHA-256 is
`438e14501f58897ff436bd6ea447c84e11f92282ed51cb8cbf0fbb9075f03cea`.
That pack and the image containing it remain outside version control. The game
retains the original map geometry and has a 284-byte active state. Route testing
finds the authentic exit with doors pre-opened; separate interaction tests check
door use, collision, pickups, shooting and exit activation.

| Update file | SHA-256 |
| --- | --- |
| `rt950-community-tx-bench-unsigned.ffw` | `db900d7f3f1ba2175824160b1d65369ea92d6def9c37c461f2aa2a17e7fe82c6` |
| `rt950-community-rx-game-unsigned.ffw` | `a4ab15cf75f655b4ca01a9450aceda9b9d09e7f5b8f86f296ef06f2e57fc11cc` |
| `rt950-e1m1-balanced-tx-game-unsigned.ffw` | `b71a96860e07e8fac28a5083932863ae8ab86ec6db26ff3593f0e9e298998f28` |

## Reproduce

```sh
python3 tools/build.py --kind tx-bench
python3 tools/build.py --kind rx --game
python3 tools/build.py --kind tx --game --profile private/e1m1-balanced.local.json
```

The last command needs a private profile and an operator-supplied WAD converted
as described in [the game guide](radio-game.md). Each output directory contains
its `verification.log`; private logs should stay local because compiler output
contains workstation paths. CI runs the first two public commands.

## Evidence still needed on the handset

The existing live pager evidence and outstanding independent comparisons remain
in [project status](status.md). Survey RF settling, RSSI accuracy, short-burst
detection, battery use, physical stack high-water, and game display rate/receiver
coexistence need hardware measurement. The host tests and dry runs establish no
new over-the-air decoding claim.
