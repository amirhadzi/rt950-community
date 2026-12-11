# D-STAR community-test release verification

The neutral `v0.3.0-experimental` package was verified offline on 11 December
2026. It is intended for community reception testing. This image has not been
installed or RF-tested on a handset, and live D-STAR reception remains
unverified. Results belong in [issue #16](https://github.com/amirhadzi/rt950-community/issues/16).

## Exact image

- Firmware: `rt950-community-tx-digital-data-dstar-144-unsigned.ffw`
- Build ID: `d388d477291d2ce2`
- SHA-256: `6e768c49788ef9c6c71b50b557ca7436261dcc51a0b5b5eb803b115826b54946`
- Implementation: `81fb59210e13feecf7d696b773efbc31b913d9ff`
- Prepared source tree: `bf353f9cd02c7f4bd7c17f1d4ae855b9b09b8f52`
- Pinned Ferrite revision: `6dfee849f9b43fed4978e9ded2ab74854a9b57b1`

Build command, with no personal profile:

```sh
python3 tools/build.py --kind tx --dv-metadata --c4fm-data --dstar-data --clock-mhz 144
```

The local release rebuild uses the exact committed bytes from a Git source
archive. Use the attached source ZIP to reproduce it; changed line endings
or other working-tree edits change the build identity.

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

## Verification

The release requires a successful five-variant GitHub firmware matrix and a
matching SHA-256 from a local ARM rebuild of the exact committed source.
The workflow covers the following checks; its logs and the release manifest
record the results and test-invocation totals. Tests repeat under different
feature combinations, so totals do not count unique tests.

| Check | Result |
| --- | --- |
| D-STAR modem | CRC/FEC, slow data, polarity, phase, drift, modeled audio-path variations, gaps and late entry |
| Station-data core | Callsigns, ordered text, supported GPS, reset and identity boundaries |
| Shared decoder lifecycle | Mode changes, typed initialization and interrupted input |
| Radio routing | Gain selection and restoration after retuning or leaving a decoder |
| App and simulator | Display rows, control characters, position bounds and screen journeys |
| Other selected suites | Pager, APRS/AFSK, audio, survey, store, rendering and build tools |
| ARM and package | Fast-flash audit, nested-stack check, package validation and flash dry run |

Existing capture-dependent and diagnostic cases remain explicitly ignored in
the log. No skipped recording test is counted as a successful RF check.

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
confirmed that no decoder-sized temporary or flash template remains. The
header-only configurations use a separate typed D-STAR initializer to remove
a 7,184-byte setup frame found by the wider matrix. Its receiver template
stays in fast storage; the station-data build does not include that helper.

## Community validation

Follow the [test guide](dstar-community-testing.md) for known callsigns, text,
supported GPS, late entry and restoring ordinary FM. The audio compensation
and AF level 3 have model coverage, but need checks through the actual RF
path. Runtime stack use, receive timing, stability and battery use remain
unverified for this image.

Use the [installation and recovery guide](install-recovery.md) before updating.
The firmware is an unofficial RT950 Community derivative. Keep the source
and required notices with redistributed packages.
