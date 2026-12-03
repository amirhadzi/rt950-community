# RT950 Community

RT950 Community is unofficial noncommercial firmware for the Radtel RT-950 Pro, built from Ferrite v0.9.9. The Ferrite project does not support this derivative. The default build has a neutral boot screen and an empty operator callsign. A callsign, boot picture, palette and repeater table can be supplied per operator.

[Getting started](docs/getting-started.md) ·
[Web flashing guide](docs/web-flasher.md) ·
[Open the web client](https://amirhadzi.github.io/rt950-web/) ·
[Experimental downloads](https://github.com/amirhadzi/rt950-web/releases/tag/v0.1.0-experimental)

The firmware includes receive-only BPSK31 and RTTY and a dedicated pager mode for POCSAG 1200/2400 and FLEX 1600/2. On the radio, select slot C's Pager mode. In **MENU 0 4 2**, choose **3 Frequency**, **6 Protocol** and, for POCSAG, **5 Speed**. Open **1 Pages** for received messages. Pager mode gives slot C to the pager receiver and keeps APRS off that slot.

This is experimental community firmware. Synthetic decoder tests and the recorded
handset checks do not establish independently matched live pager decoding.
Persistent ADC rail events, sustained performance and battery use remain under
investigation. See the [evidence and current release gates](docs/status.md).

**Receive surveys:** open **MENU 0 3 9**, then **6** and **MENU** to survey eight adjacent channels. A 32-pass channel waterfall shows accepted readings and missing observations; **#** switches to occupancy and gap statistics. The companion captures up to 16 explicitly selected channels to JSONL and CSV. See [survey operation and measurement limits](docs/survey.md), [companion capture](docs/survey-companion.md), and [reception reliability](docs/reception-reliability.md).

**Reception quality:** open **MENU 0 4 2 7** for passive ADC, pager FIFO and pager-audio diagnostics in normal user builds. Turn the knob for the next page. These counters help locate loss or clipping; sync/header detections and queued candidates do not establish successful message reception. See [the counter definitions and controls](docs/reception-quality.md).

**Optional E1M1 easter egg:** an original compact engine can play the first Doom map using privately imported WAD assets. Public builds use an original test room. See [controls, build instructions and reductions](docs/radio-game.md). Build with `--kind rx --game` or `--kind tx --game`; from About, hold **9** to enter.

## Build and verify

The [browser client](docs/web-client.md) adds direct desktop Chrome USB serial
and BT513 Bluetooth control, receiver readback, survey capture/export and cable
updates for compatible installed firmware. It is a static application that can
be served from GitHub Pages. Radio data and selected backup files remain local.
Use the synthetic demo to explore the interface without connecting hardware.

```sh
node --test web/test/*.test.mjs
node web/scripts/build.mjs --output out/web-preview
python -m http.server 8080 --directory out/web-preview --bind 127.0.0.1
```

Open `http://localhost:8080`. The [client guide](docs/web-client.md) explains
browser support, release catalogs and the separate Pages deployment step.
The commands below build the radio firmware itself.

Use Ubuntu, Git, Python 3.10 or newer and Rustup. The pinned upstream checkout supplies its Rust toolchain file. Install the ARM inspection tools and the simulator's native dependencies with the following command.

```sh
sudo apt install binutils-arm-none-eabi pkg-config libx11-dev libxkbcommon-dev libwayland-dev libxcursor-dev libxrandr-dev libxi-dev
```

```sh
python3 tools/build.py
```

The default `tx-bench` image includes the receive diagnostics used in field testing. Use `--kind rx` for receive-only firmware, or `--kind tx` for the user transmit build. The build tests the decoders and menu paths, checks flash and stack usage, packages the image, runs a flash dry run and prints its SHA-256. Find the default image and its verification log in `out/community/tx-bench/`. Building requires no connected radio.

The [current reception-update verification](docs/reception-update-verification.md)
records three completed profiles at `8a0c2b8`; both neutral firmware hashes match
the successful GitHub CI run. The normal private TX game image has 26 KiB of
spare application flash. The neutral bench image fills all application flash
blocks and has 84 bytes of additional stack margin beyond the unchanged
1,088-byte reserve. See the exact resource table before adding features or assets.
The [handset record](docs/reception-update-handset.md) separates installation and
bounded receive checks from unverified independent decoding, physical pixels
and battery life. The firmware repository remains private; PR #4 has been merged.
The web client and two neutral images are already public in the separate
`rt950-web` repository. The [public-release checklist](docs/public-release-readiness.md)
records the audit and remaining publication steps.
Earlier [three-profile](docs/verification.md) and
[quality/waterfall](docs/signals-verification.md) results remain historical.

For physical installation, follow [unsigned flashing and recovery prerequisites](docs/install-recovery.md),
including the same-handset backup, image checksum and backup-aware dry run.

## Personalize a radio

An operator can set their callsign on the handset at **MENU 0 8 6 1**. For a personal build, copy [the example profile](profiles/example.json) into your own `private/` directory or outside this repository. An optional profile callsign seeds a blank configuration. Existing radio settings take precedence.

```sh
mkdir -p private
cp profiles/example.json private/portable.local.json
python3 tools/build.py --kind tx --profile private/portable.local.json
```

Edit the copied JSON to use your callsign. Its `name` selects a separate output directory. Optional fields are listed below. Relative file paths are resolved from the profile file's directory.

Use the normal `tx` build for personal assets: the verified neutral `tx-bench`
image already occupies every MCU application flash block. Add `--game` when the
profile supplies a game pack; every selected profile must pass its own resource
and packaging checks.

| Field | Value |
|---|---|
| `boot_image` | A packed boot picture. Convert your own 240 × 320 PNG with `python3 tools/mkboot.py personal.png private/boot.idx`. The converter uses Pillow. |
| `palette` | `default` or `hacker` |
| `repeaters` | A local RPT1 table. The build checks the supplied records against the packaged MCU image. |
| `backup` | A local backup from the intended radio, for the matching flash dry run. |
| `game_level` | A private `.r95` asset pack made by `tools/import_doom.py`; requires `--game`. |

Keep personal profiles, artwork, backups, WADs, converted game assets and radio captures outside version control. A personal build stays in its operator's output directory. Game builds use a separate `-game` output directory. Build identity includes the source, feature selection and private asset contents. CI uses only neutral profiles and the original synthetic game fixture.

Repeater tables are packed losslessly at build time when repeated field values
make that smaller. Every original row and its order are verified after
packaging. Tables that do not benefit retain raw rows; firmware reconstructs
only the selected row rather than holding the whole table in RAM.

## Development

`overlay/` holds the editable source changes relative to upstream commit `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`. To change another upstream file, copy it into `overlay/` at its original path and edit it there. The build combines the two trees in `.work/`. To inspect the complete source without building it, run `python3 tools/prepare.py`. To use an existing Git checkout as the upstream source, pass `--upstream /path/to/ferrite` to either tool. Only the pinned Git revision is read from it.

Claim work in a GitHub issue, then use a branch and a pull request. The radio and serial port have one operator at a time. See [the collaboration guide](AGENTS.md) and [the verification status](docs/status.md) for ownership and evidence.

Read [Contributing](CONTRIBUTING.md) before reporting bugs or submitting changes.

The upstream [license](notices/LICENSE.md), [trademark terms](notices/TRADEMARKS.md) and [third-party notices](notices/THIRD-PARTY-LICENSES.md) accompany this source. Required Notice: Copyright 2026 Alex Harvey (https://ferritefw.dev)
