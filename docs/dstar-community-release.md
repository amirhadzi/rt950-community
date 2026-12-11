# D-STAR community-test release verification

The neutral `v0.3.0-experimental` package was verified offline on 11 December
2026. It is intended for community reception testing. This image has not been
installed or RF-tested on a handset, and live D-STAR reception remains
unverified. Results belong in [issue #16](https://github.com/amirhadzi/rt950-community/issues/16).

## Exact image

- Firmware: `rt950-community-tx-digital-data-dstar-144-unsigned.ffw`
- Build ID: `be8320c86e85ce3c`
- SHA-256: `d263772df97025d0b865cca8764fe52a85669987ee9c92c6e90dfb211203e806`
- Implementation: `27e30c7dd6ff854ff4cc70fb04aeca420290090c`
- Prepared source tree: `fa0d559c06b2297fd1f5425e6e464a8d75b66353`
- Pinned Ferrite revision: `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`

Build command, with no personal profile:

```sh
python3 tools/build.py --kind tx --dv-metadata --c4fm-data --dstar-data --clock-mhz 144
```

The firmware retains normal analogue transmission support. D-STAR and C4FM
are receive-only data decoders. No digital speech codec, game or audio probe
is enabled. The 144 MHz clock remains experimental.

The default callsign is empty, the boot screen and palette are neutral, and
there is no personal repeater directory. The packaged build identity matches
the empty-profile inputs. Binary checks found no custom boot-art marker,
private callsign, nonempty repeater table, local user paths or native voice
symbols. ELF-derived image bytes match the package with only erased-byte
padding. Private profiles, logs, debug binaries and field recordings are not
release assets.

## Completed checks

The full pipeline passed 1,801 Rust test invocations across 50 suite results.
These include repeated tests with different features, not 1,801 unique tests.
Six existing capture-dependent or diagnostic cases remained ignored.

| Check | Result |
| --- | --- |
| D-STAR modem | 27 tests passed, including CRC/FEC, slow data, polarity, phase, drift, modeled audio-path variations, gaps and late entry |
| Combined station-data core | 19 passed; one existing private-recording C4FM case ignored |
| Shared decoder lifecycle | 18 passed |
| Radio gain and route restoration | 9 passed |
| App | 1,284 passed; one existing redraw-cost diagnostic ignored |
| Other selected suites | Pager, APRS/AFSK, audio, survey, simulator, store, rendering and build tools passed |
| ARM and package | Fast-flash audit, nested-stack check, package validation and flash dry run passed |

The release manifest records the source archive and release commits and links
the GitHub CI run. `SHA256SUMS` covers the firmware, source archive, manifest
and notices. Compare hashes with the chosen release; the earlier personal
build in [station verification](dstar-station-verification.md) is a different
file and is not distributed.

## Resource limits

| Resource | Neutral image |
| --- | --- |
| Raw application image | 983,888 bytes |
| Padded application image | 984,064 bytes, 961 KiB of 1,012 KiB |
| Free application flash | 52,224 bytes, 51 KiB |
| Fast flash | 213,840 of 217,088 bytes; 3,248 bytes spare |
| Static RAM | 73,024 bytes |
| Physical stack room | 25,280 bytes |
| Nested stack estimate | 24,132 bytes |
| Unchanged stack reserve | 1,088 bytes |
| Additional stack margin | 60 bytes beyond the reserve |

The stack pass is narrow and uses the project's existing path bounds. No
checker exemption or budget increase was added. Static estimates do not
measure runtime stack use. The typed Morse initializer, introduced while
checking this build, initializes only its 308-byte payload; ARM inspection
confirmed that no decoder-sized temporary or flash template remains.

## Community validation

Follow the [test guide](dstar-community-testing.md) for known callsigns, text,
supported GPS, late entry and restoring ordinary FM. The audio compensation
and AF level 3 have model coverage, but need checks through the actual RF
path. Runtime stack use, receive timing, stability and battery use remain
unverified for this image.

Use the [installation and recovery guide](install-recovery.md) before updating.
The firmware is an unofficial RT950 Community derivative. Keep the source
and required notices with redistributed packages.
