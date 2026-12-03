# Reception quality

Open **MENU 0 4 2 7** (Pager > RX quality). From the Signals levels view,
**7** opens the same screen. The direct menu path leaves ordinary reception
running. The view is available in normal user builds without enabling bench
commands. It does not retune, change gain, select a decoder or reset hardware
counters.

While Pager owns slot C, ordinary navigation key tones stay quiet, including
when the pager speaker is muted or a signal has not yet been acquired. The saved
key-beep preference is unchanged and takes effect again when Pager is off.
This avoids the tone path's temporary ADC mute and delay in servicing the pager
FIFO. Requested alerts, refusal/timeout tones, message chimes and transmit
functions retain their existing behavior; those sounds can still interrupt
reception.

Turn the knob, use Up/Down, or press **1/3** to change pages. **MENU/OK** starts
a new Global ADC display interval. The separate Raw ADC windows run continuously.
**BACK** returns to the previous screen;
holding BACK returns home.

Ordinary PTT behavior remains available on this passive view. The running survey
has its own transmit refusal; opening diagnostics does not silently disable PTT.

| Page | Meaning |
| --- | --- |
| Global ADC | Capture state, raw ADC rail count, lost ADC halves, last complete capture-window peak, conditioned-stream gain and stream queue drops. Window rows show elapsed seconds and rail/loss changes since opening or resetting the local window. |
| Pager FIFO | Hardware FIFO ownership, current slot-C frequency, sync detections, 16-bit words, queued candidates, queue drops and interrupted receives. Totals cover all slot-C tunings since boot. |
| Pager ADC | Current audio pager route, header detections, queued candidates, queue drops, fed/skipped halves and decoder restarts. Totals cover all pager routes since boot. |
| Raw ADC | One coherent 48,000-sample raw window: separate low/high rail counts, minimum/maximum/mean, age/span and guarded pager-frequency attribution. Inactive or stale windows remain labelled. See [raw diagnostic definitions](adc-diagnostics.md). |

ADC clipping and loss counts cover **all ADC users**, not just the selected
channel or pager. A rail count is not a clipping percentage or bit error rate.
The last peak is meaningful only during capture; an inactive route or an
unimplemented diagnostic is displayed explicitly. Stream gain applies to the
conditioned audio stream, not raw samples or RF gain.

A sync or header does not mean a complete message was decoded. A queued
candidate is not an inbox count: later validation and duplicate handling can
reject it. Totals are not assigned retrospectively to the frequency currently
on screen. Reading multiple fields is not an atomic receiver measurement.

The ADC interval handles ordinary counter/uptime wrap. A reset or ambiguous
backward jump produces an unknown interval; MENU/OK starts a fresh baseline.
FIFO totals saturate; audio totals wrap. These screens help diagnose the receive
chain but do not replace same-transmission comparison with a reference receiver.

Ordinary UI readback also exposes [FLEX stage totals](flex-stage-diagnostics.md).
They distinguish accepted primary frame-information words from calibrated
complete frames, phase outcomes and rejected page attempts. Both decoders can
inspect the same transmission; these totals are not unique-message counts.

From the prepared source, run `cargo test --locked -p ferrite-app --features
hacker --lib screens::rxquality::` for the focused counter, interval and display
checks. Set `RT950_RXQUALITY_PREVIEW=/absolute/path/quality` to write four
synthetic PPM previews (`quality-0.ppm` through `quality-3.ppm`). The integrated
build also checks navigation, preserved settings and receiver commands. These
checks do not establish physical reception performance.
