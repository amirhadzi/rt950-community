# Start here

RT950 Community is experimental firmware for the **Radtel RT-950 Pro**.
RT950 Web is its browser companion. They are separate from the upstream
Ferrite firmware and Ferrite Console app.

You can use a downloaded release without compiling anything. Start with
what is already installed on your radio:

| Your starting point | Guide |
| --- | --- |
| Original Radtel firmware | [First installation in the browser](install-recovery.md#first-installation-in-the-browser), or open [First install](https://amirhadzi.github.io/rt950-web/#first-install). Install the reader, save and reopen the original backup, then install community firmware. Physical stock-radio validation is pending. |
| Ferrite or RT950 Community | [USB update guide](https://amirhadzi.github.io/rt950-web/#update). The connected radio must pass the web client's compatibility check. |
| A failed update or a return to stock | [Recovery guide](https://amirhadzi.github.io/rt950-web/#recovery) and [local recovery notes](install-recovery.md#recovery-and-troubleshooting). |
| You only want to connect and control the radio | [RT950 Web start guide](https://amirhadzi.github.io/rt950-web/#start). |

Keep the original whole-radio backup from this handset and its matching
stock firmware. A channel/settings export is not a replacement. Use a
programming cable for firmware updates; Bluetooth control does not provide
Bluetooth flashing.

The browser first-install route writes a backup reader to MCU application flash
before it can read the original data. The reader remains installed if you stop.
The `.fbin` backup contains original SPI storage, identity, marker and menu icons,
not the original MCU program, so keep the matching stock `.BTF` too. The browser
requires you to reopen and verify the complete saved backup before community
installation. Read the [current step-by-step guide](https://github.com/amirhadzi/rt950-web/blob/main/docs/start-here.md#first-installation-from-stock)
before starting. Console remains an alternative for installation and full stock
restoration.

## Choose the right download

Use the `.ffw` file from a [community release](https://github.com/amirhadzi/rt950-community/releases)
and its checksum. The source archive supplies code, manual recovery tools and
the matching installation/recovery instructions.
Public images contain neutral artwork and no personal operator profile.

The [v0.3.0 community-test image](https://github.com/amirhadzi/rt950-community/releases/tag/v0.3.0-experimental)
includes ordinary analogue transmit support and receive-only D-STAR/C4FM
station data. It has no digital speech codec or game. It uses the experimental
144 MHz MCU clock. Live D-STAR reception on the handset remains unverified;
see the [test guide](dstar-community-testing.md) if you have a known signal.
Older images have different features, so read the notes for the file you choose.

## After installation

Check the build ID on About, your settings and channels, then ordinary FM
reception. Set your callsign at **MENU 0 8 6 1** if needed. The
[README feature guides](../README.md#using-the-radio) cover surveys, pager
reception and station data.

For help, report the release/build ID, radio model, connection method and
exact error in [web issues](https://github.com/amirhadzi/rt950-web/issues/new/choose)
or [firmware issues](https://github.com/amirhadzi/rt950-community/issues/new/choose).
Keep backups and received traffic private. D-STAR observations belong in
[issue #16](https://github.com/amirhadzi/rt950-community/issues/16).

If you want to compile or customise an image, continue with
[the developer instructions](../README.md#for-developers).
