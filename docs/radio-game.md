# Optional E1M1 player

The `radio-game` feature is a small original map player, written for this radio.
It imports the actual E1M1 geometry, low-resolution textures, sprites, pistol,
shotgun and status face from an operator-supplied classic Doom WAD. It is not the
Windows Doom95 executable, a port of id's engine, or a complete Doom implementation.

The public repository contains an original two-room test level with simple test
artwork. That screen says **Test room**. It becomes **E1M1** only when a private
asset pack is supplied. No id Software game artwork, maps, WADs or GPL engine code
is included in this repository. Keep converted packs and builds that contain game
assets in `private/` or another private location; those assets are not covered by
this project's source licence.

## Build from your own WAD

```sh
mkdir -p private
python3 tools/import_doom.py /path/to/DOOM1.WAD private/e1m1.r95
```

If the combined firmware's measured flash budget requires smaller assets, add
`--texture-size 16` to the importer. The default is 32; both formats retain all
the geometry and placed objects. The original v1.9 shareware E1M1 converts to
95,456 bytes at 32 or 38,624 bytes at 16. These are asset sizes, not total firmware
sizes. The normal build's flash and stack audits still decide whether it fits.

For a balance of detail and flash use, keep weapons, the face and enemy sprites
at 32 while reducing world textures to 16:

```sh
python3 tools/import_doom.py /path/to/DOOM1.WAD private/e1m1.r95 --texture-size 16 --sprite-size 32
```

That E1M1 pack is 53,216 bytes. It has the same map and objects; only image
sampling changes. Existing packs remain readable.

For a much smaller playable opening, stop at the first closed door:

```sh
python3 tools/import_doom.py /path/to/DOOM1.WAD private/e1m1-opening.r95 --texture-size 16 --opening-only
```

The original v1.9 shareware opening becomes a 14,972-byte pack, saving 23,652
bytes against the full 16-pixel map. It keeps the starting rooms, staircase,
raised decorations and their original pickups. The first progression door keeps
its original artwork; **MENU/OK** at that door completes the shortened level.
The door stays solid. Window recesses remain, with solid sky backdrops at their
outdoor edges; the courtyard and later rooms are removed. No enemies occur in
this opening on the importer's normal difficulty. Unused vertices, sectors,
things, textures and dynamic sprites are removed; the four fixed weapon/HUD
sprite slots remain compatible with the existing player.

This option requires a single closed manual door bordering the starting area
and refuses maps with no such door or an ambiguous boundary. The default import
still preserves the full map unchanged. Point your personal profile's
`game_level` at the opening pack while retaining its other fields. These savings
are asset bytes; verify the resulting firmware's measured fit with the normal
build pipeline.

The [measured opening-area build](opening-game-verification.md) recovers 23 KiB
of padded application flash while retaining the personal boot artwork and
palette. This is a verified build, not a new handset acceptance result.

If you already have a personal build profile, **keep its existing fields** and
add `game_level` to that profile (or a copy). Boot artwork, the Hacker palette,
callsign seed and repeater database are build inputs; a game-only profile does
not inherit them from the installed firmware. File paths are relative to the
profile file, so adjust them if moving a copy. Saved radio settings alone cannot
restore omitted artwork or palettes.

For a new profile with community appearance, save `private/e1m1.local.json`:

```json
{"name": "e1m1", "game_level": "e1m1.r95"}
```

Build from the community checkout:

```sh
python3 tools/build.py --kind rx --game --profile private/e1m1.local.json
```

The profile selects a private asset and a separate output at
`out/e1m1/rx-game/`. Use `--kind tx` for the normal transmit build. The build
tests the game and receiver, checks fast flash and nested stack usage, verifies
the exact asset in the packaged image, and runs a flash dry run. Game features
and asset contents contribute to the unofficial build identity. Omit `--profile`
to build the original test room without any WAD.

Use the `rx` or `tx` profiles for the game. The larger `tx-bench` profile is the
separate reception-diagnostics build; CI checks it with the game disabled.

For simulator development, `RT950_DOOM_LEVEL=/absolute/path/private/e1m1.r95
cargo simw --features hacker,radio-game` runs from the prepared source directory.
Leave that variable unset for the original test level. Release builds use the
profile tool above, which clears ambient personal asset settings. The normal
firmware without `radio-game` has no game state or assets. The game never
repartitions flash or writes saved games.

## Play

Open **About (MENU 0 9 8)** and hold **9**. Arrows move forward/back and turn;
the knob turns too. **1/3** strafe, **5** fires, **MENU/OK** opens doors or activates
switches, and **BACK** returns to About. Numeric **2/8/4/6** also move/turn.
After death or the exit switch, **#** restarts. **PTT retains its radio function**
and leaves the game through the ordinary transmit screen; it is not the fire key.

The full-map import retains the original linedefs, sector heights,
stairs, doors, keys, pickups, enemies and exit switch. It uses 32-by-32 imported
or 16-by-16 textures and sprites and an 80-column view. Deliberate reductions: enemies remain
at their placed positions and attack periodically when visible; weapons share a
small simplified ammo model; doors stay open; barrels are decoration; there is no
music, sound, save game, multiplayer, demo compatibility or later-level support.
This is not intended to reproduce the original game's rules exactly.

## Resource and verification contract

The level is read directly from MCU flash. Asset packs are limited to 180,000
bytes, 2,048 walls/vertices, 256 sectors, 192 placed objects, 64 textures and
64 sprites. The active state is capped by a host assertion at 320 bytes. Rendering
uses one 180-pixel colour/depth column and a bounded list of visible portals,
rather than a framebuffer. UI work stays below the receiver/DSP interrupts,
checks for pending input and does not replay missed game ticks after a busy UI.
The game generates no radio commands for movement, use or fire.

Run the public checks without a WAD:

```sh
python3 -m unittest discover -s tools -p test_import_doom.py
cargo test --locked -p ferrite-app --features radio-game --lib doom::
```

The first command runs in the community checkout; Cargo runs in its prepared
source. The game tests exercise malformed packs, walls/doors, pickups, firing,
the exit switch, time rollover, visibility, UI clipping, the hidden entry and
the return path. An optional `RT950_GAME_PREVIEW=/path/preview.ppm` saves the
render test's image privately. Physical display rate and receiver performance
while the game runs must be measured on a handset before claiming field readiness.
