# Reception quality

Local work item owner: Codex reception-quality agent. Related: reception integrity
and observation records in [work items](work-items.md). This record is prepared
for GitHub; no issue or comment has been posted.

The RX quality screen is available in ordinary receive and transmit builds.
It does not enable bench commands, retune, request capture, change gain, reset
decoders or clear hardware counters. Pages change with 1/3, up/down or the knob;
MENU resets only the screen's local ADC display interval. Normal PTT handling
remains available. Direct navigation and the Signals shortcut are integration
points owned by the main application workstream.

Three views distinguish the measurements:

- **Global ADC:** rail samples, lost capture halves and cable-stream queue drops
  since boot. Last peak is the maximum over the last completed second of captured
  samples, not a continuously fresh signal measurement. It is hidden when capture
  is inactive; stream gain is hidden when conditioned listening is not requested (raw streams
  bypass that gain). These readings
  cover all ADC users, not the selected UI channel. Rail counts are not a clipping
  percentage because the eligible-sample denominator is not provided.
- **Pager FIFO:** hardware syncs, 16-bit words, queued candidates, queue drops and
  interrupted frames. Totals saturate and span all prior slot-C tunings. Armed
  means the hardware owns a ready receiver on the matching RF path; a sync is not
  a decoded message and queue counts are not validated inbox counts.
- **Pager ADC:** live-RF headers, queued candidates, queue drops, accepted/skipped
  capture halves and restarts. Wrapping totals span prior pager audio routes.
  A present route is not evidence of a valid message. Bench synthetic replay
  bypasses these live counters.

The screen identifies boot uptime and the counter scope. No source reports
unavailable as zero. Snapshot fields are read separately and are not one atomic
measurement. The local ADC interval handles ordinary u32 uptime/counter wrap;
a backward/reset-like jump or a half-range ambiguity displays unknown until
the operator starts another interval. Neither view estimates BER or establishes
independent reception accuracy.

Acceptance checks: ordinary-build compilation; synthetic counter increments,
wrap and reset; unavailable/inactive values; UI bounds and no radio commands from
page changes or local interval reset. The release build must also pass the
existing flash and nested-stack audits without raising their budgets.

Run from the prepared source:

```sh
cargo test --locked -p ferrite-app --features hacker --lib screens::rxquality::
```

Set `RT950_RXQUALITY_PREVIEW=/absolute/private/quality` to write three synthetic
PPM screen previews (`quality-0.ppm` through `quality-2.ppm`). Tests and previews
do not demonstrate physical reception performance.
