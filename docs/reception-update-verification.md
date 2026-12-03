# Reception update build verification: 2 December 2026

The final reception update passed the build, test, resource and packaging gates
for the three profiles below. The two neutral firmware files also match the
successful [GitHub CI run](https://github.com/amirhadzi/rt950-community/actions/runs/46992597397)
byte for byte. The corresponding
[pull-request CI run](https://github.com/amirhadzi/rt950-community/actions/runs/46992646089)
also passed at the same implementation commit.

Publication update, 3 December 2026: the repository is public,
[pull request #4](https://github.com/amirhadzi/rt950-community/pull/4) is merged,
and the two neutral images are available in
[v0.1.0-experimental](https://github.com/amirhadzi/rt950-community/releases/tag/v0.1.0-experimental).
The release targets merge commit `f1dc2715182d1a2b8e938f8d93652d8b3ac42a03` and
retains the verified firmware bytes recorded below. Publication does not add an
independent live-decoding claim or change the historical build inputs.

Implementation commit: `8a0c2b86fd3b414684ced682f99d7192c10af2d4`.
Generated source tree: `fe1991077ca8ffc0bf48c887d99483a651dde006`.
Pinned upstream: `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`.
Toolchain: `nightly-2026-10-01`, target `thumbv7em-none-eabihf`, Ubuntu/WSL.
Later documentation commits do not change these recorded implementation inputs.

The update includes pager navigation-tone continuity, passive raw ADC windows,
FLEX stage diagnostics and calibrated FLEX reception in either polarity. It
retains the existing message integrity checks and format limits: POCSAG
1200/2400 and FLEX 1600/2; multi-frame FLEX alphanumeric reassembly is not added.
The polarity tests establish synthetic coverage, not the cause of historical
missed pages. See [raw ADC telemetry](adc-diagnostics.md) and
[FLEX counter definitions](flex-stage-diagnostics.md).

## Test and artifact matrix

| Profile | Build ID | Rust test executions | Rust result summaries | Python test executions |
| --- | --- | ---: | ---: | ---: |
| Neutral `tx-bench`, no game | `409511aa66290952` | 1,570 | 29 | 30 |
| Neutral `rx-game`, original Test room | `668bed5c61a8d856` | 1,548 | 28 | 38 |
| Private normal `tx-game`, opening-area E1M1 | `b0097b0b553cbf64` | 1,548 | 28 | 38 |

Counts are test **executions**, not unique tests. Some suites exercise overlapping
code with different features. The pipeline runs the full app library suite with
the selected firmware features, alongside selected decoder, storage, simulator,
UI and Python suites; it does not run every test in the upstream workspace.
Existing optional/report-only ignored tests are not counted as passes.

Host golden fixtures use neutral callsign, artwork, palette and repeater inputs,
including the original game fixture when the game feature is enabled. The
operator-profile storage test, ARM build, packaging and backup-aware dry run use
the exact selected profile environment. Cargo tracks changes to those inputs.
The final package must contain the expected build identity, and independently
checked boot, repeater and game assets when supplied. Neutral fixture success
cannot substitute for these selected-profile checks.

All three profiles passed fast-flash and nested-interrupt stack audits, unsigned
update validation and flash dry runs. The normal private image has no bench
commands. CI builds only the two neutral variants; the private profile and its
artifacts remain local.

| Artifact | SHA-256 |
| --- | --- |
| `rt950-community-tx-bench-unsigned.ffw` | `ad089c728b4406d8e838c732ef2e9e6acb84a467f8d0a25bd80699576608cfdb` |
| `rt950-community-rx-game-unsigned.ffw` | `449a0b0a167cbcab790e4d371a1bfd404dfbca72c9d411c29a66b75611d101fe` |
| Private normal TX game image, retained locally | `87af8928e5f6c77925093eca210568120e23e8d6e6edfd637891b1c1c29df66e` |

## Hardware budgets

The application region remains 1,036,288 bytes, RAM 98,304 bytes, and the
fast-flash limit 217,088 bytes. MCU padding is included below; the `.ffw`
container also includes the ordinary SPI text, logo and template parts.

| Profile | Raw MCU bytes | Padded MCU bytes | Application flash free | Fast flash used | Static RAM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Neutral `tx-bench` | 1,035,348 | 1,036,288 | 0 B | 216,024 B | 72,736 B |
| Neutral `rx-game` | 952,208 | 952,320 | 83,968 B (82 KiB) | 162,016 B | 70,352 B |
| Private normal `tx-game` | 1,009,136 | 1,009,664 | 26,624 B (26 KiB) | 183,768 B | 71,288 B |

| Profile | Nested stack estimate | Usable stack after reserve | Additional margin |
| --- | ---: | ---: | ---: |
| Neutral `tx-bench` | 24,392 B | 24,476 B | 84 B |
| Neutral `rx-game` | 24,292 B | 26,864 B | 2,572 B |
| Private normal `tx-game` | 24,308 B | 25,928 B | 1,620 B |

Every usable-stack figure already excludes the unchanged **1,088-byte reserve**.
The bench image's 84 bytes are additional to that reserve, not its entire safety
allowance. The audit is a conservative compiled call-path estimate with an
indirect-call allowance; it is not a physical stack high-water measurement.
No hardware budget or audit reserve was raised to obtain a pass.

The neutral bench image occupies every application flash block after padding
(940 raw bytes remain before padding). It has no spare block for operator art.
Use the normal `tx` user build for personal assets and re-run all gates for each
profile. Its measured 26 KiB margin supersedes the 29 KiB figure for the older
[Signals image](signals-verification.md); neither margin applies to arbitrary
future assets or features.

## Private profile preservation

Packaging independently verified all **24,499 original boot-picture bytes**, all
**704 repeater records** in their original order, and the exact **14,972-byte**
opening-area game pack. The profile retains its callsign input and Hacker
palette. No WAD, imported artwork, operator configuration, backup or field
recording is included in the neutral artifacts or public-source inputs.

The installed image is build `b0097b0b553cbf64`, with the private-image SHA-256
above. Separate runtime checks preserved all 424 settings bytes and the selected
theme. The [handset verification record](reception-update-handset.md) owns the
installation, settings and receive-counter evidence; build checks alone do not
establish those physical outcomes.

## Reproduce and remaining limits

```sh
python3 tools/build.py --kind tx-bench
python3 tools/build.py --kind rx --game
python3 tools/build.py --kind tx --game --profile private/operator.local.json
```

The last command requires the operator's own local inputs. Retain the resulting
verification log and exact artifact hash. CI and local builds stop at a dry run;
physical installation is a separate, explicitly authorized operation.

Independently matched live pager decoding, physical pixel/display confirmation
and battery life remain unverified. Bounded receive and navigation tests are
reported separately in the handset record. They do not establish a reception
success rate, sustained throughput across all modes, or battery runtime. Raw ADC
rail counts and FLEX header/phase counts have their documented acquisition and
attempt scopes; they are not BER or unique-message counts.

Public visibility and experimental release publication are complete. Remaining
issue acceptance is tracked in
[the release work item](work-items.md#final-release-matrix-and-publication).
The earlier [three-profile](verification.md) and [Signals](signals-verification.md)
reports remain historical evidence for their own exact images.
