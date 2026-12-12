# RT950 Community

RT950 Community is unofficial noncommercial firmware for the Radtel RT-950 Pro, built from Ferrite v0.9.9. The Ferrite project does not support this derivative. The default build has a neutral boot screen and an empty operator callsign. A callsign, boot picture, palette and repeater table can be supplied per operator.

## Start here

**[New to RT950 Community?](docs/start-here.md)** ·
**[Open the web guide](https://amirhadzi.github.io/rt950-web/#start)** ·
**[Firmware releases](https://github.com/amirhadzi/rt950-community/releases)**

You do not need Ubuntu, Git or Rust to use a downloaded release. Choose the
route that matches the firmware already on your radio:

| Your radio | Next step |
| --- | --- |
| Still running the original Radtel firmware | [First installation in the browser](docs/install-recovery.md#first-installation-in-the-browser): install the reader, save and reopen the original backup, then install community firmware. Physical stock-radio validation is pending. |
| Already running compatible Ferrite or RT950 Community | [USB update guide](https://amirhadzi.github.io/rt950-web/#update): the web client checks compatibility before offering a community update. |
| An update failed, or you want to return to stock | [Recovery guide](https://amirhadzi.github.io/rt950-web/#recovery). Keep the error and your own radio's backup. |
| You want to build or change the firmware | [Developer instructions](#for-developers). |

RT950 Web has a separate experimental first-install route. Its backup reader
replaces the stock MCU program before reading the original data; keep the matching
stock `.BTF` for recovery. See [installation and recovery](docs/install-recovery.md)
for the backup checks and the difference between an update and a return to stock.

## Choose a release

The [receiver update](docs/receiver-update.md) adds longer pager records, a
UK airband directory and changes to ACARS timing and survey wake-up. Look for
`v0.4.0-experimental` on the [releases page](https://github.com/amirhadzi/rt950-community/releases).
The neutral image uses the experimental 144 MHz clock, supports normal
analogue transmission and receives D-STAR and C4FM station data. Personal
boot pictures and palettes require a separate operator build.

The `v0.3.0-experimental` community-test release adds D-STAR callsigns, short
text and supported GPS reports alongside C4FM station data. It contains a
neutral, transmit-capable image with receive-only digital data and the existing
experimental 144 MHz clock. It has no digital speech codec. Live D-STAR
reception on the handset remains unverified. See the
[community test guide](docs/dstar-community-testing.md) and
[release verification](docs/dstar-community-release.md).

| Download | Intended use |
| --- | --- |
| [D-STAR + C4FM station data (`tx-digital-data-dstar-144`)](https://github.com/amirhadzi/rt950-community/releases/download/v0.3.0-experimental/rt950-community-tx-digital-data-dstar-144-unsigned.ffw) | Community reception testing; normal analogue TX support, digital data reception, 144 MHz clock. |
| [Receive-only + test room (`rx-game`)](https://github.com/amirhadzi/rt950-community/releases/download/v0.1.0-experimental/rt950-community-rx-game-unsigned.ffw) | Receive-only firmware with the original test-room game fixture. |
| [TX + bench diagnostics (`tx-bench`)](https://github.com/amirhadzi/rt950-community/releases/download/v0.1.0-experimental/rt950-community-tx-bench-unsigned.ffw) | Transmit-capable firmware with receive diagnostics and bench commands. |

The older v0.1.0 and v0.2.0 releases remain available. Each release includes
its source archive, manifest, checksums and required notices. Public images
contain no personal callsign, boot picture or repeater directory.

Read the release notes and keep the original backup from your handset before
installing community firmware. The ordinary web updater requires an already
compatible installation; original stock radios use the separate
[first-install route](docs/install-recovery.md#first-installation-in-the-browser).
Use your own compatible personal package to retain compiled artwork and game
assets. USB and Bluetooth web control have been reported working; a complete
physical browser flash remains unverified. The browser client and its user guides
are maintained separately in [rt950-web](https://github.com/amirhadzi/rt950-web).

## Using the radio

Set your callsign on the handset at **MENU 0 8 6 1**. This changes the saved
radio setting; you do not need to compile a personal image for it.

The firmware includes receive-only BPSK31 and RTTY and a dedicated pager mode for POCSAG 1200/2400 and FLEX 1600/2. On the radio, select slot C's Pager mode. In **MENU 0 4 2**, choose **3 Frequency**, **6 Protocol** and, for POCSAG, **5 Speed**. Open **1 Pages** for received messages. Pager mode gives slot C to the pager receiver and keeps APRS off that slot.

**C4FM station data:** the v0.3.0 image shows who is transmitting on a System Fusion channel: source and destination callsigns, the repeater, and the station's position, locator, distance and bearing when it sends one. Open **MENU 0 3 9** and press **5** until the page reads C4FM. It is receive-only and plays no audio. It is included in the v0.3.0 community-test image. See [what is decoded and how it was checked](docs/c4fm-station-data.md).

**D-STAR station data (experimental):** the v0.3.0 image includes callsigns, 20-character text and supported GPS reports alongside C4FM station data. Live D-STAR reception still needs validation. See the [D-STAR guide](docs/dstar-station-data.md) and report community test results in [issue #16](https://github.com/amirhadzi/rt950-community/issues/16).

**Digital voice:** decoded C4FM speech was reached on the handset and then stopped. The radio's audio wiring puts the raw receiver audio and the decoded speech on one analogue node, so the speech cannot be separated from the noise in software. The measurements and the attempts are in [digital voice limits](docs/digital-voice-limits.md). No published image contains a voice codec.

This is experimental community firmware. Synthetic decoder tests and the recorded
handset checks do not establish independently matched live pager decoding.
Persistent ADC rail events, sustained performance and battery use remain under
investigation. See the [evidence and current release gates](docs/status.md).

**Receive surveys:** open **MENU 0 3 9**, then **6** and **MENU** to survey eight adjacent channels. A 32-pass channel waterfall shows accepted readings and missing observations; **#** switches to occupancy and gap statistics. The companion captures up to 16 explicitly selected channels to JSONL and CSV. See [survey operation and measurement limits](docs/survey.md), [companion capture](docs/survey-companion.md), and [reception reliability](docs/reception-reliability.md).

**Reception quality:** open **MENU 0 4 2 7** for passive ADC, pager FIFO and pager-audio diagnostics in normal user builds. Turn the knob for the next page. These counters help locate loss or clipping; sync/header detections and queued candidates do not establish successful message reception. See [the counter definitions and controls](docs/reception-quality.md).

**Game:** the older `rx-game` release contains an original test room, entered by holding **9** from About. The v0.3.0 station-data image has no game. Private game assets and build options are covered in the [game guide](docs/radio-game.md).

## For developers

The sections below are for compiling firmware, creating a personal image or
contributing code. For a normal install or update, use the guides above.

### Build and verify

Use Ubuntu, Git, Python 3.10 or newer and Rustup. The pinned upstream checkout supplies its Rust toolchain file. Install the ARM inspection tools and the simulator's native dependencies with the following command.

```sh
sudo apt install binutils-arm-none-eabi pkg-config libx11-dev libxkbcommon-dev libwayland-dev libxcursor-dev libxrandr-dev libxi-dev
```

```sh
python3 tools/build.py
```

The default `tx-bench` image includes the receive diagnostics used in field testing. Use `--kind rx` for receive-only firmware, or `--kind tx` for the user transmit build. The build tests the decoders and menu paths, checks flash and stack usage, packages the image, runs a flash dry run and prints its SHA-256. Find the default image and its verification log in `out/community/tx-bench/`. Building requires no connected radio.

The [v0.3.0 verification](docs/dstar-community-release.md) records the current
station-data image and its matching local/CI hash. Resource margins depend on
the selected features and assets; every image must pass its own checks.
Earlier [reception-update](docs/reception-update-verification.md),
[three-profile](docs/verification.md) and [quality/waterfall](docs/signals-verification.md)
results remain available as historical records. See [status](docs/status.md)
for the distinction between build checks and hardware observations.

For physical installation, follow [unsigned flashing and recovery prerequisites](docs/install-recovery.md),
including the same-handset backup, image checksum and backup-aware dry run.

### Build a personal image

For a personal build, copy [the example profile](profiles/example.json) into your own `private/` directory or outside this repository. An optional profile callsign seeds a blank configuration. Existing radio settings take precedence.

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

### Source and contributions

`overlay/` holds the editable source changes relative to upstream commit `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`. To change another upstream file, copy it into `overlay/` at its original path and edit it there. The build combines the two trees in `.work/`. To inspect the complete source without building it, run `python3 tools/prepare.py`. To use an existing Git checkout as the upstream source, pass `--upstream /path/to/ferrite` to either tool. Only the pinned Git revision is read from it.

Claim work in a GitHub issue, then use a branch and a pull request. The radio and serial port have one operator at a time. See [the collaboration guide](AGENTS.md) and [the verification status](docs/status.md) for ownership and evidence.

The upstream [license](notices/LICENSE.md), [trademark terms](notices/TRADEMARKS.md) and [third-party notices](notices/THIRD-PARTY-LICENSES.md) accompany this source. Required Notice: Copyright 2026 Alex Harvey (https://ferritefw.dev)
