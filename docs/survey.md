# Receive surveys and observation records

Survey mode measures sampled channel occupancy using the existing receiver. It does not acquire wideband I/Q or listen to all channels simultaneously.

## On the handset

Turn off Low Power Mode before starting a survey. Enabling it during a session stops the survey.

Select an FM, NFM, AM or narrow-AM slot in one VHF/UHF receiver band. Stop other scans and APRS/pager reception, and clear reverse/clarifier. Open **MENU 0 3 9** (Signals), press **6** for Survey, then **MENU** to start. The handset samples eight frequencies from the current frequency upwards at the selected tuning step. It settles for 150 ms, then dwells for one second per frequency. Readings at or above -100 dBm count as busy.

Use the knob or Up/Down to inspect each channel. MENU stops; BACK stops and returns to Levels; holding BACK returns home. Leaving the tool restores the configured slot frequency. Survey tuning never rewrites saved VFO or channel records. PTT is refused during a running survey; stop the survey first. A running session prevents receiver sleep through activity renewals, so battery use is higher than idle watch.

The default view is a 32-pass channel waterfall, newest pass at the top. Each
column is one planned frequency. A dash means no accepted reading on that visit;
blue means valid readings below the busy threshold; green through red shows a
quantised busy peak. Rows are sequential receiver passes, not equally spaced
time slices or simultaneous measurements. The current row can be incomplete.
The selected channel's last-sample age and oldest retained pass age provide
timing context.

Press **#** to switch between the waterfall and the original occupancy/gap
statistics without stopping the survey. Stopping preserves the history;
starting a new run clears it. A scheduler clock discontinuity clears history so
the display cannot imply continuous observation across a long pause. A single
accepted reading can paint a cell before two adjacent readings establish any
observation duration; cell colour is not an occupancy percentage.

The threshold is a receiver reading, not a calibrated measurement of power at the antenna. Antenna, gain, interference, scan interval and receiver settling affect results. Brief bursts between visits can be missed. A zero observation duration means **not observed**, not quiet.

## Companion/terminal

Authenticated line-command builds accept:

```text
survey start 1000 -100 146.52000 146.53250 146.54500
survey
survey stop
```

The start arguments are dwell milliseconds, absolute busy threshold in dBm and 1–16 distinct frequencies in MHz. The command validates the entire plan before changing the receiver. All frequencies must use the same receiver band as the active slot; plans cannot traverse the mechanical HF relay. There is no background automatic decoder switching in this first survey implementation.

`survey` is read-only and returns JSON lines. `survey start` and `survey stop` require the link's normal write authentication. See [companion capture](survey-companion.md) for storage and CSV export.

## Observation schema v1

The first line has `schema: "rt950.survey.v1"`, a boot-local `run` counter, numeric `running` (0/1), `elapsed_ms`, `timebase: "uptime_ms"`, channel count, dwell/settle durations, threshold, mode and `clock_gaps`. Mode IDs are 0 FM, 1 NFM, 2 AM and 7 narrow AM. There is no implied UTC or GPS position. A host must give captures a session identifier and keep receipt time separate from RF acquisition time.

Each following line is a channel record with:

| Field | Meaning |
| --- | --- |
| `channel`, `freq_hz` | Zero-based plan index and tuned RF frequency in Hz. |
| `observed_ms` | Sum of intervals between adjacent valid samples, no more than 250 ms apart, within a settled dwell. |
| `busy_ms` | Observed intervals whose preceding sample was above the threshold. This is a sampled estimate. |
| `samples`, `peak_dbm`, `last_ms` | Accepted readings, peak RSSI (null when none), and last RF sample's wrapping uptime milliseconds. |
| `gaps`, `gap_ms` | Interrupted sampling and discarded intervals closed by a later valid sample. Deliberate off-channel/settling time is excluded. |
| `visits` | Acknowledged visits to this frequency. |

Occupancy is `busy_ms / observed_ms`; it is undefined when `observed_ms` is zero. Do not divide by the session's wall-clock duration or add repeated cumulative snapshots. Rows are read while reception continues and are not an atomic multi-channel snapshot. Retain each row's acquisition time. Missing rows and transport failures are capture gaps.

RF readings carry their acquisition timestamp and tuned frequency through the firmware. Repeated UI snapshots cannot manufacture exposure. Receiver sleep, stale samples, mismatched frequency, retuning and discontinuities break adjacency. Time wraps modulo 2^32 milliseconds; counters saturate rather than wrap. Start a new session before counters approach 49.7 days.

## Resource and validation boundary

The scheduler holds 16 fixed records plus 392 bytes of waterfall history. It
has no heap and performs one bounded scheduling step per UI tick. Rendering
uses bounded LCD rectangles without a new framebuffer. The radio task only
stamps its ordinary RSSI readings. Survey accounting runs in slower flash,
outside interrupt processing. Data stays in volatile RAM until captured by a
companion; the survey makes no flash-log writes. The existing JSONL schema
continues to export cumulative channel measurements, not the waterfall cells.

Synthetic tests cover tuning acknowledgement, settling, skipped/stale/wrong-frequency readings, clock wrap/discontinuities, occupancy, transmit refusal and restoration. Firmware builds must pass the existing fast-flash and stack audits. Real RF timing, RSSI accuracy, burst detection probability and battery use require separate bench measurements; host tests do not establish them.
