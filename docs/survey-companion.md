# Survey capture and export

`tools/survey.py` collects the handset's receive survey measurements over its existing authenticated link.
It writes local JSONL and a CSV summary. It requests no decoded messages or audio. Demo and replay use only
Python's standard library and never open a serial, Bluetooth, or TCP connection.

## Try it without a radio

```sh
python3 tools/survey.py --demo --output private/survey-demo.jsonl
python3 tools/survey.py --replay private/survey-demo.jsonl --output private/survey-replay.jsonl
python3 -m unittest discover -s tools -p test_survey.py
```

The invented demo has two channels. The final first-channel occupancy is 25%; the second is 0%. The initial
snapshot has no measured exposure, so its occupancy is unknown. Demo exports are explicitly marked `demo`.
Replay preserves original receipt UTC values and creates a new host session UUID. Malformed or incomplete
saved snapshots produce gap records and a nonzero exit status; valid rows remain available.

## Collect from a handset

Prepare the pinned firmware tree, which supplies `ferrite_link.py` and its sibling `linkz.py`. A local upstream
checkout can be provided to avoid fetching it. Use the path printed by `prepare.py` as `--source`:

```sh
python3 tools/prepare.py --upstream /path/to/ferrite
python3 -m pip install pyserial
python3 tools/survey.py --source .work/PRINTED_DIRECTORY --port /dev/ttyUSB0 \
  --duration 300 --frequencies 145.500 145.525 --dwell-ms 1000 --threshold-dbm -100 \
  --output private/survey-session.jsonl
```

On Windows, use the relevant `COM` port. The tool accepts the existing client's configured radio names,
`ble:NAME_OR_ADDRESS`, and simulator `tcp:HOST:PORT` destinations too. Bluetooth needs `bleak`. If the radio
requires a PIN, put it in the `RT950_PIN` environment variable, or select another variable with `--pin-env`.
The companion authenticates through the existing link and keeps the Bluetooth module's current speed.
Before authentication or survey commands, it completes a read-only INFO exchange so a previous session's
compression state has been released. The reference client may safely repeat this probe if its first reply is
lost. INFO identity fields are discarded and never written to the capture; survey commands are not replayed.
Only one application should hold the chosen connection. Live transport and physical RF behavior still need
their own handset validation; passing synthetic tests does not establish that evidence.

Providing `--frequencies` starts a new run and requests its stop on completion or interruption, after checking
that the current run is still the one it started. If another run replaces it, that run is left running. A lost
connection or lost start acknowledgement can prevent confirmation: `stop_unconfirmed` is written and the
operator must check the handset. The connection is closed in all cases where it was successfully opened.
There is no automatic reconnect or assumption that missing replies mean radio silence.

Without `--frequencies`, the companion observes an already configured survey and leaves its lifecycle to the
handset. `--poll` is the delay between completed replies, default two seconds; requests never overlap. Duration
is a host capture limit, not a radio acquisition timestamp, and an in-flight paginated reply can finish later.
The handset validates the plan's supported frequency range and common RF path; this tool does not broaden it.

The CLI allows 1–16 distinct frequencies, dwell 250–60,000 ms, and threshold −160 to +20 dBm. Typical defaults are
1000 ms dwell and −100 dBm. These are survey settings, not claims of calibrated receiver sensitivity.

## Read the outputs

Both output paths must be new files. CSV defaults to the JSONL path with a `.csv` suffix; `--csv` selects another
path. Keep actual captures under `private/` or outside the repository. POSIX files are created with mode `0600`;
on Windows, folder access controls apply. Public reproductions should use the built-in synthetic data.

JSONL uses `rt950.survey.capture.v1` envelopes containing a host session UUID and `received_utc`. Snapshot
envelopes contain the unmodified `rt950.survey.v1` radio header and validated channel rows. Radio `last_ms` is
wrapping acquisition uptime, while header `elapsed_ms` is survey elapsed time. Neither is UTC. The `run` counter
belongs to the radio and is not a globally unique session identity.

Each header and its rows can be generated on different firmware ticks. The capture marks this explicitly;
it never assumes their elapsed times match. CSV occupancy is `100 * busy_ms / observed_ms` for that row.
Zero observed time produces a blank occupancy cell, not 0%. Scan gaps, settling and unseen channels are absent
from that denominator. `gap_ms` describes closed missing-sample intervals, not all off-channel elapsed time.
Short signals between samples or visits can still be missed.

The CSV retains the latest cumulative row per host epoch and channel. It does not sum repeated polling replies
or join counters across run changes, counter resets, or changed configurations. A new epoch separates those
discontinuities. A radio clock-gap increase is logged without resetting cumulative measurements. Reading an
existing run includes measurements from before the host connected. Missing
rows remain missing; an older row kept in the summary retains its own receipt time. `snapshot_complete` says
whether the reply that supplied that row contained every expected channel.

Gap records distinguish malformed/truncated replies, missing rows, transport failures, run changes and radio
clock discontinuities. They carry no reconstructed signal observations. Each run's last valid summary is still
written when a connection fails.
