#!/usr/bin/env python3
"""Capture RT950 survey measurements, or validate/export a synthetic or saved capture.

The JSONL archive keeps radio acquisition uptime separate from host receipt UTC. CSV rows are the latest
cumulative radio counters per run/epoch/channel, never a sum of repeatedly polled cumulative snapshots.
No decoded message bodies or audio are requested; radio identity is not recorded.
"""

import argparse
import csv
from datetime import datetime, timezone
from decimal import Decimal, InvalidOperation
import importlib.util
import json
import math
import os
from pathlib import Path
import sys
import time
import uuid


RADIO_SCHEMA = "rt950.survey.v1"
CAPTURE_SCHEMA = "rt950.survey.capture.v1"
U32_MAX = (1 << 32) - 1
HEADER_FIELDS = {"schema", "run", "running", "elapsed_ms", "timebase", "channels", "dwell_ms", "settle_ms",
                 "threshold_dbm", "mode", "clock_gaps"}
ROW_FIELDS = {"channel", "freq_hz", "observed_ms", "busy_ms", "samples", "peak_dbm", "last_ms", "gaps", "gap_ms", "visits"}
COUNTERS = ("observed_ms", "busy_ms", "samples", "gaps", "gap_ms", "visits")
CSV_FIELDS = ("session_uuid", "epoch", "radio_run", "channel", "freq_hz", "observed_ms", "busy_ms", "occupancy_percent",
              "samples", "peak_dbm", "last_ms", "gaps", "gap_ms", "visits", "received_utc", "header_elapsed_ms",
              "timebase", "snapshot_complete")


def utc_now():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def receipt_time(value):
    if not isinstance(value, str):
        raise ValueError("invalid receive UTC")
    parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    if parsed.tzinfo is None or parsed.utcoffset().total_seconds() != 0:
        raise ValueError("receive timestamp must be UTC")
    return parsed.isoformat(timespec="milliseconds").replace("+00:00", "Z")


def integer(value, name, low=0, high=U32_MAX):
    # bool is an int subclass, but the radio schema uses numeric 0/1 explicitly.
    if type(value) is not int or not low <= value <= high:
        raise ValueError(f"invalid {name}")
    return value


def validate_header(value):
    if not isinstance(value, dict) or set(value) != HEADER_FIELDS:
        raise ValueError("invalid header fields")
    if value["schema"] != RADIO_SCHEMA or value["timebase"] != "uptime_ms":
        raise ValueError("unsupported schema or timebase")
    for key in ("run", "elapsed_ms", "dwell_ms", "settle_ms", "clock_gaps"):
        integer(value[key], key)
    integer(value["running"], "running", high=1)
    integer(value["channels"], "channels", high=16)
    integer(value["threshold_dbm"], "threshold_dbm", -160, 20)
    if type(value["mode"]) is not int or value["mode"] not in (0, 1, 2, 7):
        raise ValueError("unsupported receiver mode")
    return dict(value)


def validate_row(value, count):
    if not isinstance(value, dict) or set(value) != ROW_FIELDS:
        raise ValueError("invalid channel fields")
    integer(value["channel"], "channel", high=count - 1)
    integer(value["freq_hz"], "freq_hz", 10)
    if value["freq_hz"] % 10:
        raise ValueError("frequency is not on the 10 Hz grid")
    for key in (*COUNTERS, "last_ms"):
        integer(value[key], key)
    if value["busy_ms"] > value["observed_ms"]:
        raise ValueError("busy_ms exceeds observed_ms")
    if value["samples"] == 0:
        if value["peak_dbm"] is not None or value["observed_ms"] != 0:
            raise ValueError("unsampled channel has measurements")
    else:
        integer(value["peak_dbm"], "peak_dbm", -160, 20)
    return dict(value)


def parse_reply(reply):
    """Return (header or None, valid rows, issues). Missing/malformed rows stay explicit, not zero-filled.

    A terminal response can span many firmware ticks. Its header and rows are not an atomic snapshot;
    in particular a row's counters can exceed header elapsed_ms. Only each row's own denominator is used.
    """
    lines = [line for line in reply.splitlines() if line.strip()]
    if not lines:
        return None, [], ["empty reply"]
    try:
        header = validate_header(json.loads(lines[0]))
    except (ValueError, TypeError):
        return None, [], ["malformed or unsupported header"]
    rows, issues = {}, []
    for number, line in enumerate(lines[1:], 2):
        try:
            value = json.loads(line)
            if isinstance(value, dict) and "schema" in value:
                # A second header makes all rows' run attribution ambiguous.
                return None, [], ["multiple headers in one reply"]
            row = validate_row(value, header["channels"])
            index = row["channel"]
            if index in rows:
                raise ValueError("duplicate channel")
            rows[index] = row
        except (ValueError, TypeError) as exc:
            issues.append(f"line {number}: {exc}")
    missing = sorted(set(range(header["channels"])) - rows.keys())
    if missing:
        issues.append("missing channels: " + ",".join(map(str, missing)))
    return header, [rows[index] for index in sorted(rows)], issues


class Capture:
    def __init__(self, output, source, session_uuid=None):
        self.output = output
        self.source = source
        self.session_uuid = session_uuid or str(uuid.uuid4())
        self.epoch = 0
        self.last_header = None
        self.current_rows = {}
        self.latest = {}
        self.gap_count = 0
        self.emit("session", source=source, non_atomic_snapshots=True, radio_schema=RADIO_SCHEMA)

    def emit(self, kind, received_utc=None, **fields):
        record = {"schema": CAPTURE_SCHEMA, "kind": kind, "session_uuid": self.session_uuid,
                  "received_utc": received_utc or utc_now(), **fields}
        self.output.write(json.dumps(record, separators=(",", ":"), allow_nan=False) + "\n")
        self.output.flush()
        return record

    def gap(self, reason, received_utc=None, **fields):
        self.gap_count += 1
        return self.emit("gap", received_utc, reason=reason, epoch=self.epoch, **fields)

    def accept(self, reply, received_utc=None):
        received_utc = received_utc or utc_now()
        header, rows, issues = parse_reply(reply)
        if header is None:
            self.gap("invalid_reply", received_utc, issues=issues)
            return None
        reset = None
        if self.last_header is not None:
            old = self.last_header
            if header["run"] != old["run"]:
                reset = "run_changed"
            elif header["elapsed_ms"] < old["elapsed_ms"]:
                reset = "elapsed_counter_reset"
            elif header["clock_gaps"] < old["clock_gaps"]:
                reset = "clock_counter_reset"
            elif any(header[key] != old[key] for key in ("channels", "dwell_ms", "settle_ms", "threshold_dbm", "mode")):
                reset = "configuration_changed"
            else:
                for row in rows:
                    previous = self.current_rows.get(row["channel"])
                    if previous and (row["freq_hz"] != previous["freq_hz"]
                                     or any(row[key] < previous[key] for key in COUNTERS)):
                        reset = "channel_counter_reset"
                        break
            if reset:
                self.gap(reset, received_utc, previous_run=old["run"], radio_run=header["run"])
                self.epoch += 1
                self.current_rows = {}
            elif header["clock_gaps"] != old["clock_gaps"]:
                self.gap("radio_clock_discontinuity", received_utc, count=header["clock_gaps"])
        if issues:
            self.gap("incomplete_reply", received_utc, issues=issues)
        self.last_header = header
        self.emit("snapshot", received_utc, epoch=self.epoch, complete=not issues, header=header, rows=rows)
        for row in rows:
            self.current_rows[row["channel"]] = row
            # Retain each channel's own receipt/header context: another channel may arrive later or be missing.
            self.latest[(self.epoch, row["channel"])] = (header, row, received_utc, not issues)
        return header

    def write_csv(self, output):
        writer = csv.DictWriter(output, fieldnames=CSV_FIELDS)
        writer.writeheader()
        for (epoch, _), (header, row, received, complete) in sorted(self.latest.items()):
            occupancy = "" if row["observed_ms"] == 0 else f"{100 * row['busy_ms'] / row['observed_ms']:.3f}"
            writer.writerow({"session_uuid": self.session_uuid, "epoch": epoch, "radio_run": header["run"], **row,
                             "occupancy_percent": occupancy, "received_utc": received,
                             "header_elapsed_ms": header["elapsed_ms"], "timebase": header["timebase"],
                             "snapshot_complete": int(complete)})


def load_link(source=None):
    root = Path(source) if source else Path(__file__).resolve().parents[1] / "overlay"
    directory = root / "tools"
    client = directory / "ferrite_link.py"
    if not client.is_file() or not (directory / "linkz.py").is_file():
        raise ValueError("live capture needs --source PREPARED_CHECKOUT with tools/ferrite_link.py and tools/linkz.py; "
                         "create it with python tools/prepare.py (demo/replay need no checkout)")
    sys.path.insert(0, str(directory.resolve()))
    spec = importlib.util.spec_from_file_location("_rt950_survey_link", client)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class SurveyLink:
    """Existing link transport/authentication, with bounded terminal pagination. No automatic BLE speed change."""
    def __init__(self, module, port, pin=None):
        self.module = module
        self.port = module.Port(port)
        try:
            self.link = module.Link(self.port)
            # No compression: a lost CMD must not be retried during a compressed-session resync.
            self.link.want_lz = False
            hello = self.request(module.HELLO, bytes([module.PROTOCOL, 0]) + bytes(7) + b"rt950-survey", time.monotonic() + 20)
            if len(hello) < 3:
                raise ValueError("short HELLO")
            # A previous compressed session releases its firmware Zip buffer on the next UI poll after HELLO.
            # That poll can discard a partially received first request. Complete a read-only barrier before
            # AUTH or any CMD: the reference Link safely resynchronizes/retries INFO, never our mutations.
            # A PIN-locked link's refusal is also a completed barrier; authenticate only after it arrives.
            # INFO's identity fields are intentionally discarded, not included in the capture.
            self.request(module.INFO, b"", time.monotonic() + 20, accepted=(0, 5) if not hello[2] else (0,))
            if not hello[2]:
                if not pin:
                    raise ValueError("radio authentication requires a PIN in the --pin-env environment variable")
                self.request(module.AUTH, pin.encode("ascii"), time.monotonic() + 20)
        except BaseException:
            self.port.close()
            raise

    def request(self, kind, payload, deadline, accepted=(0,)):
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("survey command deadline exceeded")
            status, data = self.link.ask(kind, payload, timeout=min(6, remaining), retry_pending=0)
            if status in accepted:
                return data
            if status != 7:
                raise self.module.RadioError(status, data)
            time.sleep(0.05)

    def cmd(self, line):
        if len(line.encode("ascii")) > 240:
            raise ValueError("survey command exceeds the link payload limit")
        deadline, output = time.monotonic() + 60, bytearray()
        kind, payload = self.module.CMD, line.encode("ascii")
        for _ in range(256):
            part = self.request(kind, payload, deadline)
            if not part or part[0] not in (0, 1):
                raise ValueError("invalid terminal continuation")
            output.extend(part[1:])
            if len(output) > 32_768:
                raise ValueError("survey reply exceeds size limit")
            if part[0] == 0:
                return output.decode("utf-8", "strict")
            if len(part) == 1:
                time.sleep(0.05)
            kind, payload = self.module.MORE, b""
        raise ValueError("too many survey reply chunks")

    def close(self):
        self.port.close()


def frequency(text):
    try:
        value = Decimal(text)
        hz = value * 1_000_000
        if not value.is_finite() or not 0 < hz <= 1_300_000_000 or hz % 10:
            raise ValueError
        return format(value.normalize(), "f")
    except (InvalidOperation, ValueError):
        raise argparse.ArgumentTypeError("frequency must be MHz on the 10 Hz grid, up to 1300 MHz") from None


def start_command(args):
    if not args.frequencies:
        return None
    if len(args.frequencies) > 16 or len(set(args.frequencies)) != len(args.frequencies):
        raise ValueError("provide 1-16 distinct frequencies")
    command = f"survey start {args.dwell_ms} {args.threshold_dbm} " + " ".join(args.frequencies)
    if len(command.encode("ascii")) > 240:
        raise ValueError("frequency plan is too long for one link command")
    return command


def collect(args, capture, connect, monotonic=time.monotonic, sleep=time.sleep):
    """One connection, no hidden reconnects. Stop a run started here if its identity is still confirmed."""
    radio, owned_run, start_attempted = None, None, False
    result = 0
    try:
        radio = connect()
        capture.emit("connection", state="connected")
        command = start_command(args)
        if command:
            start_attempted = True
            header = capture.accept(radio.cmd(command))
            if header is None or not header["running"]:
                raise ValueError("start did not confirm a running survey")
            owned_run = header["run"]
        end = monotonic() + args.duration
        while monotonic() < end:
            capture.accept(radio.cmd("survey"))
            remaining = end - monotonic()
            if remaining > 0:
                sleep(min(args.poll, remaining))
    except KeyboardInterrupt:
        capture.gap("operator_interrupted")
        result = 130
    except Exception as exc:
        capture.gap("transport_or_command_failure", error_type=type(exc).__name__, detail=str(exc))
        print(f"survey capture: {exc}", file=sys.stderr)
        result = 2
    finally:
        if radio is not None:
            if start_attempted:
                try:
                    # A changed run belongs to the handset/another session. Do not stop it.
                    header = capture.accept(radio.cmd("survey"))
                    if owned_run is None:
                        capture.gap("stop_unconfirmed", detail="start acknowledgement was lost; run ownership unknown")
                        result = result or 2
                    elif header is None:
                        raise ValueError("cannot identify current run")
                    elif header["run"] != owned_run:
                        capture.gap("owned_run_replaced", radio_run=header["run"], owned_run=owned_run)
                    elif header["running"]:
                        stopped = capture.accept(radio.cmd("survey stop"))
                        if stopped is None or stopped["running"] or stopped["run"] != owned_run:
                            raise ValueError("stop not confirmed")
                        capture.emit("control", action="stop_confirmed", radio_run=owned_run)
                    else:
                        capture.emit("control", action="already_stopped", radio_run=owned_run)
                except Exception as exc:
                    capture.gap("stop_unconfirmed", error_type=type(exc).__name__)
                    print("survey stop was not confirmed; check the handset", file=sys.stderr)
                    result = result or 2
            try:
                radio.close()
            except Exception as exc:
                capture.gap("close_failed", error_type=type(exc).__name__)
                result = result or 2
            capture.emit("connection", state="closed")
    return result


def demo_replies():
    """Deterministic invented measurements: no device, recorded traffic, or wall-clock waits."""
    for elapsed, observed, busy in ((0, 0, 0), (1_000, 400, 100), (2_000, 800, 200)):
        header = {"schema": RADIO_SCHEMA, "run": 1, "running": 1, "elapsed_ms": elapsed, "timebase": "uptime_ms",
                  "channels": 2, "dwell_ms": 1000, "settle_ms": 150, "threshold_dbm": -100, "mode": 0, "clock_gaps": 0}
        rows = [{"channel": i, "freq_hz": 145_500_000 + i * 25_000, "observed_ms": observed, "busy_ms": busy if i == 0 else 0,
                 "samples": observed // 50 + 1 if observed else 0, "peak_dbm": (-80 if i == 0 else -115) if observed else None,
                 "last_ms": elapsed, "gaps": 0, "gap_ms": 0, "visits": elapsed // 1000} for i in range(2)]
        yield "\n".join(json.dumps(value) for value in (header, *rows))


def replay(path, capture):
    snapshots = 0
    invalid = False
    with Path(path).open(encoding="utf-8") as source:
        for number, line in enumerate(source, 1):
            try:
                record = json.loads(line)
                if not isinstance(record, dict) or record.get("schema") != CAPTURE_SCHEMA:
                    raise ValueError("unsupported capture record")
                if record.get("kind") == "snapshot":
                    reply = "\n".join(json.dumps(value) for value in (record["header"], *record["rows"]))
                    invalid |= bool(parse_reply(reply)[2])
                    capture.accept(reply, receipt_time(record["received_utc"]))
                    snapshots += 1
                elif record.get("kind") == "gap":
                    capture.gap("replayed_gap", receipt_time(record["received_utc"]), original_reason=record.get("reason", "unknown"))
            except (ValueError, TypeError, KeyError):
                invalid = True
                capture.gap("malformed_capture_record", line=number)
    if not snapshots:
        raise ValueError("capture contains no snapshot records")
    if invalid:
        raise ValueError("capture contains malformed or incomplete snapshots; valid rows were retained")


def private_file(path, newline=None):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    return os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8", newline=newline)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--port", help="cable device, ble:NAME, tcp:HOST:PORT, or configured radio name")
    source.add_argument("--demo", action="store_true", help="export a deterministic synthetic trace without hardware")
    source.add_argument("--replay", type=Path, help="validate/export an existing capture JSONL without hardware")
    parser.add_argument("--source", type=Path, help="prepared firmware checkout providing the existing link client")
    parser.add_argument("--pin-env", default="RT950_PIN", help="environment variable containing the radio PIN")
    parser.add_argument("--duration", type=float, default=60, help="live capture seconds; in-flight replies may finish later")
    parser.add_argument("--poll", type=float, default=2, help="seconds between completed live replies")
    parser.add_argument("--frequencies", nargs="+", type=frequency, help="start a new run on these MHz values; otherwise observe")
    parser.add_argument("--dwell-ms", type=int, default=1000)
    parser.add_argument("--threshold-dbm", type=int, default=-100)
    parser.add_argument("--output", type=Path, required=True, help="new local JSONL capture path; never overwritten")
    parser.add_argument("--csv", type=Path, help="new CSV path; defaults to OUTPUT with .csv suffix")
    args = parser.parse_args(argv)
    if args.port is not None and not args.port.strip():
        parser.error("port must not be empty")
    if not math.isfinite(args.duration) or args.duration <= 0 or not math.isfinite(args.poll) or args.poll <= 0:
        parser.error("duration and poll must be positive finite numbers")
    if not 250 <= args.dwell_ms <= 60_000 or not -160 <= args.threshold_dbm <= 20:
        parser.error("dwell must be 250..60000 ms and threshold -160..20 dBm")
    if args.frequencies and not args.port:
        parser.error("--frequencies starts a radio run and requires --port")
    csv_path = args.csv or args.output.with_suffix(".csv")
    if args.output.resolve() == csv_path.resolve() or args.output.exists() or csv_path.exists():
        parser.error("capture and CSV must be distinct new files")
    try:
        start_command(args)
        # Validate dependencies before opening output files or connecting to a device.
        module = load_link(args.source) if args.port else None
        with private_file(args.output) as output, private_file(csv_path, newline="") as csv_output:
            capture = Capture(output, "live" if args.port else "demo" if args.demo else "replay")
            result = 0
            try:
                if args.demo:
                    for reply in demo_replies():
                        capture.accept(reply)
                elif args.replay:
                    replay(args.replay, capture)
                else:
                    result = collect(args, capture, lambda: SurveyLink(module, args.port, os.environ.get(args.pin_env)))
            except Exception as exc:
                capture.gap("offline_failure", error_type=type(exc).__name__, detail=str(exc))
                print(f"survey export: {exc}", file=sys.stderr)
                result = 2
            finally:
                capture.write_csv(csv_output)
                capture.emit("end", exit_code=result, gap_records=capture.gap_count)
        print(f"Saved {args.output} and {csv_path}")
        return result
    except (OSError, ValueError, ImportError) as exc:
        parser.exit(2, f"survey: {exc}\n")


if __name__ == "__main__":
    raise SystemExit(main())
