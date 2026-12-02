# Reception-quality and waterfall build — 2 December 2026

This is a historical record for build `4973a9f4df76e77b`. The newer installed
reception update has [separate build verification](reception-update-verification.md)
and [handset evidence](reception-update-handset.md). Its private normal TX game
image has 26 KiB free application flash; the 29 KiB measurements below apply only
to this earlier Signals image.

The normal transmit build now includes passive reception-quality screens,
a 16-channel by 32-pass survey waterfall, and lossless repeater-table packing.
The private profile retains the opening-area game, original boot artwork,
Hacker palette, callsign input and all 704 repeater records.

Build `4973a9f4df76e77b` has firmware SHA-256
`c37720d2e33501184c7fbe27c8b6d3108ac8384723df97e9b60bb3dcd7819cfc`.
It was built, packaged and dry-run verified without hardware access, then
installed under the operator's explicit instruction. The subsequent
[handset acceptance record](signals-handset-verification.md) covers installation,
personalisation, reception, waterfall and opening-game checks and their limits.

## Measured resources

Compared with the previous [opening-only build](opening-game-verification.md):

| Resource | Opening only | With new views and packing |
| --- | ---: | ---: |
| Unpadded application | 1,009,776 B | 1,006,288 B |
| Application with flash padding | 1,010,688 B | 1,006,592 B |
| Free application flash | 25,600 B (25 KiB) | 29,696 B (29 KiB) |
| Fast flash used | 183,184 B | 184,400 B |
| Static RAM | 70,508 B | 71,100 B |
| Nested stack estimate | 24,408 B | 24,560 B |
| Usable stack budget after reserve | 26,708 B | 26,116 B |
| Additional stack margin | 2,300 B | 1,556 B |

Application and fast-flash limits remain 1,036,288 and 217,088 bytes. The nested
audit still reserves 1,088 bytes beyond its estimate. No hardware resource limit
was raised. The combined change adds 592 bytes of static RAM and consumes
744 bytes of the previous additional stack margin. RAM and stack therefore
remain a tighter constraint on future additions than the 29 KiB of spare flash.

The repeater rows shrink from 18,304 bytes to an 8,182-byte packed table including
its header: 10,122 bytes saved before decoder and new-feature code. Every byte
and the original row order are retained. Firmware reconstructs one 26-byte row;
it does not allocate a full-table buffer. A raw-row fallback supports tables
that do not compress or need more than 256 distinct values in a field.

After all new code and layout changes, the unpadded application is 3,488 bytes
smaller. Flash padding makes the usable recovery 4 KiB. Waterfall history costs
392 bytes with no framebuffer. The opening game pack remains exactly 14,972
bytes; this change does not further reduce it or the boot artwork.

## Verification

The release used pinned upstream revision
`6dfee849f9b43fed4978e9ded2ab74854a9b57b1`, normal `tx` firmware with
`hacker,radio-game`, and a private operator profile. Bench commands are not
enabled in the resulting image. The normal build command is:

```sh
python3 tools/build.py --kind tx --game --profile private/operator.local.json
```

- 325 Rust test executions passed across 32 result summaries, plus 38 Python
  checks. These are the selected release suites, not every upstream test.
- Quality checks cover unavailable/inactive data, counter wrap/reset, screen
  bounds and local baseline reset. Integrated simulator navigation preserves
  settings and frequencies and emits no retune, watch-change or transmit
  commands. The Signals shortcut and return home also pass.
- Survey checks cover partial and unobserved cells, all 16 packed columns,
  32-pass wrap, stale/wrong-frequency readings, clock wrap/gaps, incremental
  rendering, channel selection, view switching, transmit refusal and restored
  reception. Synthetic renders of all three quality pages and the waterfall
  were visually inspected.
- Repeater checks cover exact byte/order round trips, malformed offsets and
  indices, raw fallback, nearest selection across the date line and stable
  equal-distance ordering. An independent Python decoder verifies all 704
  records from the packaged image against the original input.
- Boot pixel/theme, saved-profile, pager, decoder and game tests passed. Packaging
  verifies all 24,499 original boot-picture bytes, the exact opening game pack
  and the input-derived build identity. The selected profile differs from the
  preceding opening-only profile only in its output name.
- ARM fast-flash and nested-interrupt stack audits passed. The backup-aware
  flash dry run passed. Detailed logs and personal artifacts stay local.

The upstream size reporter also warns about growth against its older stock
baseline. The direct comparison above accounts for this change against the
previous project build; the hardware fit and stack checks pass unchanged.

## Remaining hardware checks

Physical display timing, isolated counter overhead, battery use and independently
matched pager decode performance remain unmeasured on this image. The subsequent
[handset checks](signals-handset-verification.md) establish bounded audio transport,
survey acquisition/restoration and passive counter behavior, with persistent
ADC rail events still requiring investigation.
Sync/header detections and queued candidates remain distinct from independently
verified messages. The existing reception limitations remain open.

See [reception-quality controls](reception-quality.md) and
[survey display and measurement limits](survey.md). Public source contains
original code and synthetic fixtures only; WADs, personal builds, operator
inputs and field recordings remain outside the source archive.
