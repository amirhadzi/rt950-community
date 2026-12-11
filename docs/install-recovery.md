# Install, update and recover RT950 Community

RT950 Community images are experimental, unsigned builds for the **Radtel
RT-950 Pro**. Use the image and SHA-256 from your selected release. The
[v0.3.0 station-data verification](dstar-community-release.md) covers the
`tx-digital-data-dstar-144` community-test image: normal analogue TX support,
receive-only D-STAR/C4FM data, no digital speech and an experimental 144 MHz
clock. Live D-STAR reception remains unverified.

The older [v0.1.0 verification](reception-update-verification.md) covers
`rx-game` (receive-only with the original Test room) and `tx-bench` (transmit
and bench commands). Public images contain no privately imported E1M1 assets
or operator artwork, palette profile or repeater table.

## Choose your route

| Situation | Use this route |
| --- | --- |
| The radio still runs stock Radtel firmware | [First installation on Windows](#first-installation-on-windows). |
| Compatible Ferrite or RT950 Community is already installed | [Update over USB](#update-an-existing-installation). |
| An update failed or the radio does not connect | [Recovery and troubleshooting](#recovery-and-troubleshooting). |
| You need the Python flasher | [Manual flasher prerequisites](#manual-flasher-prerequisites), then the commands below. |

A firmware file (`.ffw`) installs the program and its packaged data. A
whole-radio backup preserves the original contents needed for recovery.
A channel/settings export is useful, but does not replace that backup.
Keep the backup made from this specific handset before its first firmware
replacement, plus a second copy somewhere safe. You also need the matching
stock firmware file from the radio maker or dealer for a return to stock;
the backup does not replace that file. Do not publish these files.

Find the stock firmware on the maker's
[Radtel download page](https://www.radtels.com/pages/software-download),
under **RT-950 PRO**, then **Firmware**, or ask your dealer. Match the model
and the stock version associated with your backup; do not choose a file
just because it is the newest. The separate RT-950 section and CPS
programming software are not the stock firmware for this handset.

## First installation on Windows

This route uses the native Ferrite Console app. No Ubuntu, WSL, Rust or
command-line build is needed for these steps.

1. Check that the handset is a **Radtel RT-950 Pro**. Charge its battery
   above 50%, connect its programming cable to the PC, and power it on
   normally. Close other radio programs and browser tabs using that cable.
2. Download the Windows portable `.exe` from the official
   [Ferrite Console releases](https://github.com/FerriteFW/console/releases)
   and open it. Follow that release's instructions and Console's connection
   prompts.
3. Open **Install** in Console. Its documented workflow reads the whole
   radio and requires you to save the backup before installation can
   continue. Confirm where you saved it and keep a second copy.
4. Continue with Console's installation of **Ferrite**. Follow the prompts
   and let the operation finish before disconnecting or turning the radio
   off. This installs upstream Ferrite. The community update is a separate
   step below.
5. After completion and restart, finish Console/Ferrite's first-run setup
   and check that the radio operates normally. Close Console before opening
   RT950 Web, so only one program owns the cable. Continue with
   [Update an existing installation](#update-an-existing-installation).

These steps follow the
[pinned upstream installation instructions](https://github.com/FerriteFW/ferrite/blob/6dfee849f9b43fed4978e9ded2ab74854a9b57b1/README.md#start-here-use-ferrite-on-your-radio)
and [Console v0.9.12's installation workflow](https://github.com/FerriteFW/console/blob/v0.9.12/src/lib/components/InstallWizard.svelte).
Console is maintained separately and its releases can change. The version it
installs is not automatically a tested starting point for this community
build. The web client's compatibility check must pass before an update;
if it refuses, keep the reported versions and ask for help rather than
forcing a different layout or a firmware downgrade.

## Update an existing installation

Open the [USB update guide](https://amirhadzi.github.io/rt950-web/#update)
in desktop Chrome and choose **Open the firmware updater**. Use the programming
cable for flashing; Bluetooth is for
supported control functions, not firmware updates. Keep Console and other
serial clients closed.

1. Connect to the radio over USB in RT950 Web.
2. Select the release's complete `.ffw` package and the original whole-radio
   backup from this handset. For a raw `.bin` backup, also select its saved
   `marker.bin` and `icons.bin` companions. A `.fbin` can contain those parts.
   The source ZIP and a bare `.btf` are not substitutes for the `.ffw` package.
3. Read the release notes, compare its checksum, and complete the checklist
   shown by the flasher. The selected backup is read locally in the browser;
   it is not uploaded. Keep your recovery copies safe afterward.
4. Choose **Check compatibility**. This is a read-only check of the connected
   radio, package and backup. Choose **Install verified package** only after it
   passes and you are ready to write the radio.

A neutral release replaces compiled personal artwork and theme choices;
use your own compatible personal package to retain those.

Let every write and verification stage finish. After restart, check the
build ID on About, settings, channels and ordinary FM reception. USB and
Bluetooth web control have been reported working; a complete physical
browser flash remains unverified in this project's test record.

## Recovery and troubleshooting

- **No COM port:** check that Windows detects the programming cable in
  Device Manager. Close other programs using the port. Follow the cable
  maker's driver instructions if Windows does not recognise it.
- **Compatibility or package check refused:** keep the exact message,
  installed build/version and selected release. Use the appropriate
  first-install or update route; do not bypass the check.
- **A write failed:** wait until the tool reports the failure, then save the
  error and last completed stage locally. Do not disconnect during an
  active write. Follow the [recovery guide](https://amirhadzi.github.io/rt950-web/#recovery)
  or the [manual recovery notes](#if-the-installation-does-not-complete).
- **Return to stock:** open **Firmware**, then **Back to stock** in Console.
  Have the handset's original `.fbin` or `.bin` backup and matching stock
  `.BTF` ready, and follow the prompts. If the firmware will not run, the
  page offers **Start from the bootloader**. See the
  [Console recovery workflow](https://github.com/FerriteFW/console/blob/v0.9.12/src/lib/pages/Restore.svelte).
  Reinstalling a community `.ffw` is a repair/update, not a factory restoration.

For a web connection or flashing issue, use
[rt950-web support](https://github.com/amirhadzi/rt950-web/issues/new/choose).
For firmware behaviour, use
[rt950-community support](https://github.com/amirhadzi/rt950-community/issues/new/choose).
Include the model, Windows/browser or Console version, build ID and error.
Remove received messages, callsigns, positions and other identifying data;
do not attach radio backups.

The first-install and stock-recovery routes above are documented upstream.
This project has not physically validated them for the current release.
The remaining sections cover the manual flasher.

## Manual flasher prerequisites

- Keep a whole-radio backup from **this handset**, made before replacing its
  stock firmware, plus its matching stock firmware. The flasher accepts a
  Ferrite `.fbin` backup or a whole-SPI `.bin` of 2, 4 or 8 MiB. A settings export
  or calibration-only dump is not a whole-radio backup.
- Preserve the original MCU marker and menu icons with that backup. A `.fbin`
  can contain them; a raw backup uses companion `marker.bin` and `icons.bin`
  files. The marker is the original 16 bytes at MCU address `0x080F0000`, not
  something to recreate from a different radio. The larger community image
  reaches this area.
- The pinned upstream [installation instructions](https://github.com/FerriteFW/ferrite/blob/6dfee849f9b43fed4978e9ded2ab74854a9b57b1/README.md#start-here-use-ferrite-on-your-radio)
  describe Ferrite Console's backup-first installation workflow. This overlay
  does not provide a separate initial-backup tool. If the original backup is
  missing, establish that recovery path before following the flash command below.
- Use the programming cable and a stable power supply or charged battery. Close
  other serial clients, including pager loggers, survey capture and Console,
  before opening the port with the flasher.
- When updating a personal build, retain its full profile. Installing a neutral
  image replaces compiled artwork and theme choices even if saved radio settings
  remain. See [personal game profiles](radio-game.md#build-from-your-own-wad).

The backup checks detect invalid size, blank calibration and a pending stock
phone/Bluetooth update. They do not prove that a backup belongs to the connected
handset. Keep that association yourself. If a pending update is reported, finish
or clear it using the stock update workflow and make a new backup; do not bypass
the refusal.

## Prepare the tool and check the image

Run from the community repository on Ubuntu, or Ubuntu under WSL. The prepared
checkout supplies the pinned upstream flasher; it is not at this repository's
top-level `tools/flash.py`. These steps do not contact a radio.
For a downloaded candidate bundle, first extract its source ZIP and run these
commands from that source directory. Set `rt950_image` to the chosen `.ffw` in
the bundle; the example below instead uses the local build output location.

```sh
rt950_root="$PWD"
rt950_source="$(python3 tools/prepare.py)"
python3 -m venv .venv
.venv/bin/python -m pip install pyserial

# Choose one verified image; replace the backup path with this handset's backup.
rt950_image="$rt950_root/out/community/tx-digital-data-dstar-144/rt950-community-tx-digital-data-dstar-144-unsigned.ffw"
rt950_backup="/absolute/path/to/this-radio.fbin"
sha256sum "$rt950_image"
.venv/bin/python "$rt950_source/tools/flash.py" --dry-run - "$rt950_image" \
  --backup "$rt950_backup" --dev-unsigned
```

For a downloaded package, use its actual location instead of that build-output
path. For another variant, select that release's exact `.ffw` file.
Compare the printed SHA-256 with the chosen release before proceeding.
`--dev-unsigned` permits this community package; it does not disable the image,
part-size, target-region or per-file hash checks. A CI dry run without a backup
only checks the package. The backup-aware dry run above checks your supplied
recovery input as well.

## Install

Use the actual programming-cable device accessible to the Python process. The
example below uses Linux `/dev/ttyUSB0`; WSL must have access to the cable. Native
Windows Python uses the same flasher arguments with its actual `COM` port and
Windows paths.

```sh
rt950_port="/dev/ttyUSB0"
.venv/bin/python "$rt950_source/tools/flash.py" "$rt950_port" "$rt950_image" \
  --backup "$rt950_backup" --dev-unsigned
```

This command writes the MCU image, waits for the firmware, then installs and
CRC-checks the package's SPI parts. Let all stages finish. Do not power-cycle
during writing. Keep the complete result locally and check the build ID on About
after restart. Then verify the settings, channels, receive operation and any
personal appearance you intended to preserve. Do not publish backups or logs
that identify the radio or contain received traffic.

## If the installation does not complete

The pinned [flasher](https://github.com/FerriteFW/ferrite/blob/6dfee849f9b43fed4978e9ded2ab74854a9b57b1/tools/flash.py)
uses the stock bootloader independently of the running application. While it is
printing that it is **waiting for the bootloader**, it documents power-cycling
the radio, or holding the bottom two side buttons at power-on, to enter that
bootloader. This is a connection step before writing, not a step to perform
during a transfer.

For an interrupted community update, retain the error, recheck the same package
and backup with the dry run, and retry the complete `.ffw` command. MCU success
alone does not establish that the SPI parts were installed. Reinstalling a known
good community `.ffw` uses the same process. This requires a responding stock
bootloader and a working cable; these instructions do not cover damaged hardware
or a damaged bootloader.

For a full return to stock, the pinned upstream README documents **Ferrite
Console → Back to stock**, restoring both the saved backup and stock firmware.
Keep the original backup and matching stock image for that workflow. This is an
upstream-documented recovery path; the release's host dry run does not itself
verify a physical stock restoration or a particular installed Console version.

The lower-level `flash.py PORT stock.BTF --backup BACKUP` command documented by
the flasher restores the stock MCU image and uses the saved marker/icons. It
does **not** restore the whole SPI backup by itself. Do not describe that command,
or a successful community reflash, as a complete factory restoration.
