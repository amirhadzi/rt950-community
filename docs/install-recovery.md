# Installing an unsigned community build and keeping a recovery path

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

## Before installation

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
