# Opening-area game build — 2 December 2026

The optional `--opening-only` importer retains the starting area through the
first progression door. Using that solid door finishes the demo. The staircase,
raised decorations and original normal-difficulty pickups remain. Five window
recesses end in solid sky backdrops; the courtyard and later rooms are removed.
This opening contains no enemies on the selected difficulty.

The private personal-profile build is `7d2278fe4b9c4bee`, with firmware SHA-256
`01a27ac05130b7b21343a2050fdd80a559dbb7b556a6aa17b422c5774def78c1`.
It was built and verified, **not installed on the handset**. The opening asset
was subsequently installed as part of the newer signals build; see
[signals handset acceptance](signals-handset-verification.md).
No serial port or reference receiver was used for this change.

## Measured space recovery

Both builds retain 16-pixel world and sprite artwork, the original personal boot
picture, Hacker palette, callsign seed and all 704 repeater records.

| Resource | Full E1M1 | Opening only |
| --- | ---: | ---: |
| Private game pack | 38,624 B | 14,972 B |
| Unpadded application image | 1,033,480 B | 1,009,776 B |
| Application bytes with flash padding | 1,034,240 B | 1,010,688 B |
| Free application flash after padding | 2,048 B | 25,600 B |
| Fast flash used / budget | 183,184 / 217,088 B | 183,184 / 217,088 B |
| Static RAM | 70,508 B | 70,508 B |
| Nested stack estimate / usable budget | 24,408 / 26,708 B | 24,408 / 26,708 B |

The application limit remains 1,036,288 bytes. The asset pack shrinks by 23,652
bytes (61.2%). The packaged application recovers 23,552 bytes, or 23 KiB, bringing
free flash to 25 KiB. Compiler layout and flash padding account for the different
asset, unpadded and padded deltas. No resource limit was increased.

The crop retains 111 vertices, 137 walls, 24 sectors, 18 placed objects,
26 textures and nine sprites. Fixed weapon/HUD sprite indices remain compatible
with the existing engine. The runtime source is unchanged; this reduction is
produced by the optional importer and selected private profile asset.

## Verification

- Eight synthetic importer tests passed, including reversed-side boundaries,
  closed door/window cuts, index and unused-asset removal, and refusal of an
  ambiguous or missing first door. No real game assets are used in public tests.
- Full-map conversion remained byte-for-byte and report-for-report identical
  to the previous importer at 16/16, 16/32 and 32/32 texture/sprite sizes.
- Independent boundary inspection found all retained sectors closed and all
  retained objects inside the retained geometry. The finish door has no portal
  to the removed map.
- The full build passed 302 Rust test executions across 28 result summaries and
  32 Python checks. Its importer suite ran before the new tests were integrated;
  the complete eight-test importer suite also passed separately after integration.
- The game host tests accepted the actual private pack and found a traversable
  route to its finish. Synthetic tests exercised collision, doors, pickups,
  shooting, game exit and input without game-generated transmit commands.
- Actual game rendering passed clipping checks. Compared with the full 16-pixel
  pack, the starting screen differed in only 342 pixels, confined to the changed
  scenery through the right-hand windows. The weapon and HUD retained their art.
- ARM fast-flash and nested-interrupt stack audits passed. Packaging verified
  the exact game pack, all 24,499 original boot-picture bytes, all 704 repeater
  records and the input-derived build identity. The backup-aware flash dry run
  passed.

These are import, host-rendering, build and packaging checks. Physical gameplay,
display timing and reception on the new image have not been measured. The
existing reception limitations remain open. Personal firmware, WADs, previews,
profile inputs and detailed local build logs remain outside the public source.
