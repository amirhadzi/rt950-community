#!/usr/bin/env python3
"""Observe an already selected receive-only APRS memory without enabling transmit.

Captures contain station settings and may contain received traffic. Keep output
private. Normal operation only reads. --open-squelch temporarily changes one
channel's squelch, then restores and verifies its exact original record.
"""
import argparse
from datetime import datetime, timezone
from decimal import Decimal
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import shlex
import struct
import sys
import time
import wave

SCHEMA = "rt950.aprs.diagnostics.v1"
# link.rs channel_save + persist.rs SlotCfg, protocol 1 / layout 3.
CHANNEL_SIZE, SQL_OFFSET = 41, 36
SETTINGS = {
    "mode": "0 5 3", "frequency": "0 5 4", "beacon": "0 5 6 1",
    "after_voice": "0 5 6 2", "digipeat": "0 5 7 1", "reply": "0 5 9 9",
    "vox": "0 8 2 1", "low_power": "0 7 7 2", "watch": "0 1 1",
}
COUNTERS = {
    "decode": ("frames", "missed", "noise", "fx25_failed", "dropped", "captures", "heard", "late"),
    "audio": ("made", "dropped", "waits", "clips"),
    "aprs_sq": ("opens", "short", "spikes", "settle"),
}


class PreflightError(ValueError):
    pass


def utc_now():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def load_link(source):
    path = Path(source).resolve() / "tools" / "ferrite_link.py"
    if not path.is_file():
        raise ValueError("--source must contain tools/ferrite_link.py")
    sys.path.insert(0, str(path.parent))
    spec = importlib.util.spec_from_file_location("ferrite_link", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module, hashlib.sha256(path.read_bytes()).hexdigest()


def parse_channel(raw, channel):
    if len(raw) != CHANNEL_SIZE:
        raise PreflightError("Unsupported channel record length")
    number, zone, freq10 = struct.unpack_from("<HHI", raw)
    if number != channel - 1:
        raise PreflightError("Returned channel number differs from requested channel")
    return {
        "number": channel, "zone": zone, "frequency_hz": freq10 * 10,
        "name": raw[8:24].split(b"\0", 1)[0].decode("utf-8", "replace"),
        "mode": raw[24], "narrow": raw[25],
        "rx_tone": struct.unpack_from("<H", raw, 26)[0],
        "squelch": raw[SQL_OFFSET], "reverse_split": raw[38], "flags": raw[39],
    }


def setting_value(raw):
    if len(raw.strip().splitlines()) != 1 or ":" not in raw:
        raise PreflightError("Missing or ambiguous setting readback")
    value = raw.split(":", 1)[1].strip()
    return re.sub(r"\s+\(not the default\)$", "", value)


def status_read(radio, fl):
    raw = radio.status_text()
    fields = dict(word.split("=", 1) for word in raw.split()[1:] if "=" in word)
    if not {"keyed", "remote", "scr", "mode", "act", "xb"}.issubset(fields):
        raise PreflightError("Incomplete radio status")
    if fields["keyed"] != "-" or fields["remote"] != "0":
        raise PreflightError("Transmit is active")
    if fields["mode"] != "off" or fields["xb"] != "0" or fields["scr"] != "Home":
        raise PreflightError("Return to Home and leave exclusive modes before capture")
    return {"raw": raw, "parsed": fl.parse_status(raw)}


def snapshot(radio, fl, channel, slot, frequency_hz):
    """Non-atomic reads, with configuration validation at both ends of a run."""
    started = utc_now()
    status = status_read(radio, fl)
    if status["parsed"]["active"] != slot:
        raise PreflightError("Requested slot is not active")
    raw = bytes(radio.link.read(fl.CHANNEL, channel - 1))
    record = parse_channel(raw, channel)
    if record["flags"] & 6 != 6:
        raise PreflightError("Channel must have both APRS and RX-only flags")
    if record["frequency_hz"] != frequency_hz:
        raise PreflightError("Channel frequency does not match --frequency")
    if record["mode"] not in (0, 1) or record["rx_tone"] != 0 or record["reverse_split"] & 1:
        raise PreflightError("Channel must use FM/NFM, no RX tone and no reverse")
    slot_raw = radio.cmd("slot " + slot)
    words = shlex.split(slot_raw)
    if len(words) < 5 or words[:3] != [slot + "*", "ch", str(channel)]:
        raise PreflightError("Requested memory is not selected on the active slot")
    if Decimal(words[4]) * 1000000 != frequency_hz or "scanning" in words:
        raise PreflightError("Active slot frequency changed or scan is running")
    settings = {name: radio.cmd("get " + path) for name, path in SETTINGS.items()}
    for name in ("mode", "beacon", "after_voice", "digipeat", "reply", "vox", "watch"):
        if setting_value(settings[name]).lower() != "off":
            raise PreflightError("%s must be Off before capture" % name)
    aprs_record = bytes(radio.link.read(fl.APRS, 0))
    ui_raw = radio.ui_text(0)
    ui = fl.parse_ui(ui_raw)
    # Auto is the normal setting. Its current state, rather than the policy
    # name, decides whether the active-memory APRS decoder is running.
    if (setting_value(settings["low_power"]).lower() not in ("off", "auto")
            or str(ui.get("bar", {}).get("lpm")) != "0"):
        raise PreflightError("Low Power Mode must be inactive in the current readback")
    final_status = status_read(radio, fl)
    if final_status["parsed"]["active"] != slot:
        raise PreflightError("Active slot changed during snapshot")
    return {"started_utc": started, "finished_utc": utc_now(), "non_atomic": True,
            "status": status, "status_end": final_status, "channel": record,
            "channel_hex": raw.hex(), "slot": slot_raw, "settings": settings,
            "aprs_record_hex": aprs_record.hex(), "ui_raw": ui_raw, "ui": ui}


def counter_delta(before, after):
    result = {}
    for group, names in COUNTERS.items():
        old, new = before.get(group, {}), after.get(group, {})
        values = {}
        for key in names:
            if key in old and key in new:
                a, b = int(old[key]), int(new[key])
                values[key] = {"before": a, "after": b,
                               "delta": b - a if b >= a else None,
                               "reset_or_wrap": b < a}
        if values:
            result[group] = values
    return result


class MeteredPort:
    """Count transport bytes without modifying the ferrite_link protocol."""
    def __init__(self, port):
        self.inner = port
        self.rx_bytes = self.tx_bytes = self.read_calls = self.write_calls = 0

    def __getattr__(self, name):
        return getattr(self.inner, name)

    @property
    def buf(self):
        return self.inner.buf

    @buf.setter
    def buf(self, value):
        self.inner.buf = value

    def read(self):
        data = self.inner.read()
        self.rx_bytes += len(data)
        self.read_calls += 1
        return data

    def write(self, data):
        self.tx_bytes += len(data)
        self.write_calls += 1
        return self.inner.write(data)

    def metrics(self):
        return {name: getattr(self, name) for name in ("rx_bytes", "tx_bytes", "read_calls", "write_calls")}


class AudioCapture:
    """Bounded normal USB receive audio; never requests raw audio or TX."""
    def __init__(self, radio, fl, path):
        self.r, self.fl, self.path = radio, fl, path
        self.started = self.speed_attempted = False
        self.wav = None
        self.last_seq = None
        self.metrics = {"blocks": 0, "keepalives": 0, "lost_blocks": 0,
                        "sequence_discontinuities": 0, "samples": 0, "slots": {}, "flags": {}}

    def start(self):
        link, fl = self.r.link, self.fl
        if getattr(link.p, "ser", None) is not None:
            self.speed_attempted = True
            link.ok(fl.BAUD, struct.pack("<I", 230400))
            time.sleep(0.05)
            link.p.baud(230400)
            link.hello()
        self.started = True  # Stop is attempted even if the start reply is lost.
        result = link.ok(fl.AUDIO, b"\x01")
        rate, block = struct.unpack("<HH", result[:4])
        if rate != 12000 or not 1 <= block <= 2048:
            raise ValueError("Unexpected receive-audio format")
        self.metrics.update(rate=rate, block_samples=block, gaps_padded=False)
        self.wav = wave.open(str(self.path), "wb")
        self.wav.setparams((1, 2, rate, 0, "NONE", "not compressed"))
        self.renew = time.monotonic()

    def poll(self):
        link = self.r.link
        link.answers()
        self.drain()
        if time.monotonic() - self.renew >= 3:
            link.send(self.fl.AUDIO, b"\x01")
            self.renew = time.monotonic()

    def drain(self):
        link = self.r.link
        while link.audio:
            data = link.audio.pop(0)
            if len(data) < 4:
                raise ValueError("Truncated audio block")
            seq, slot, flags = struct.unpack("<HBB", data[:4])
            if self.last_seq is not None:
                step = (seq - self.last_seq) & 0xffff
                if step == 0 or step > 32768:
                    self.metrics["sequence_discontinuities"] += 1
                elif step > 1:
                    self.metrics["lost_blocks"] += step - 1
            self.last_seq = seq
            for name, value in (("slots", slot), ("flags", flags)):
                key = str(value)
                self.metrics[name][key] = self.metrics[name].get(key, 0) + 1
            if len(data) == 4:
                self.metrics["keepalives"] += 1
            else:
                pcm = self.fl.ulaw_decode(data[4:])
                self.wav.writeframesraw(struct.pack("<%dh" % len(pcm), *pcm))
                self.metrics["blocks"] += 1
                self.metrics["samples"] += len(pcm)
    def stop(self):
        errors = []
        if self.started:
            try:
                self.r.link.ok(self.fl.AUDIO, b"\x00")
            except BaseException as exc:
                errors.append(("stop audio", exc))
        if self.wav:
            try:
                self.drain()
            except BaseException as exc:
                errors.append(("drain audio", exc))
            try:
                self.wav.close()
            except BaseException as exc:
                errors.append(("close WAV", exc))
        if self.speed_attempted:
            try:
                self.r.link.ok(self.fl.BAUD, struct.pack("<I", 115200))
                time.sleep(0.05)
                self.r.link.p.baud(115200)
                self.r.link.hello()
            except BaseException as exc:
                errors.append(("restore baud", exc))
        if errors:
            # ferrite_link reports protocol refusals with SystemExit. Convert the
            # collected failures only after every cleanup step, so the caller's
            # ordinary error handling can still restore the original channel.
            message = "; ".join("%s: %s: %s" % (step, type(exc).__name__, exc) for step, exc in errors)
            raise RuntimeError(message) from errors[0][1]


def run_session(radio, fl, directory, channel, slot, frequency_hz, seconds=60,
                audio=False, open_squelch=False, interval=5, clock=time.monotonic, sleep=time.sleep):
    """Output must be a new private directory. No settings or channel selection are changed."""
    if not 1 <= channel <= 4000 or slot not in ("A", "B", "C"):
        raise ValueError("Invalid channel or slot")
    if not 1 <= seconds <= 600 or not 1 <= interval <= 60:
        raise ValueError("Capture duration or interval is outside its allowed range")
    if type(frequency_hz) is not int or not 18000000 <= frequency_hz <= 1000000000 or frequency_hz % 10:
        raise ValueError("Invalid expected receive frequency")
    directory = Path(directory)
    repo = Path(__file__).resolve().parent.parent
    try:
        relative = directory.resolve().relative_to(repo)
    except ValueError:
        pass
    else:
        if not relative.parts or relative.parts[0] not in ("out", "private"):
            raise ValueError("Captures inside the repository must be under ignored out/ or private/")
    directory.mkdir(parents=True, exist_ok=False)
    report = {"schema": SCHEMA, "started_utc": utc_now(), "complete": False,
              "expected": {"channel": channel, "slot": slot, "frequency_hz": frequency_hz},
              "requested_seconds": seconds, "audio_requested": audio,
              "open_squelch_requested": open_squelch, "snapshots": [], "cleanup_errors": []}
    path = directory / "report.json"
    original = modified = None
    change_attempted = False
    capture = None
    meter = MeteredPort(radio.link.p)
    radio.link.p = meter
    start = clock()

    def save():
        path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    try:
        before = snapshot(radio, fl, channel, slot, frequency_hz)
        report["before"] = before
        report["firmware"] = radio.ui_text(4)
        original = bytes.fromhex(before["channel_hex"])
        modified = original[:SQL_OFFSET] + b"\0" + original[SQL_OFFSET + 1:]
        save()  # Original record is durable before a possible mutation.
        if open_squelch and modified != original:
            change_attempted = True
            radio.cmd("ch %d squelch 0" % channel)
            if bytes(radio.link.read(fl.CHANNEL, channel - 1)) != modified:
                raise RuntimeError("Temporary squelch change did not read back exactly")
        report["capture_start"] = snapshot(radio, fl, channel, slot, frequency_hz)
        if audio:
            capture = AudioCapture(radio, fl, directory / "receive.wav")
            capture.start()
        end, next_snapshot, next_guard = clock() + seconds, clock() + interval, clock()
        while clock() < end:
            if capture:
                capture.poll()
            if clock() >= next_guard:
                status = status_read(radio, fl)
                if status["parsed"]["active"] != slot:
                    raise PreflightError("Active slot changed during capture")
                next_guard = clock() + 1
            if clock() >= next_snapshot:
                report["snapshots"].append(snapshot(radio, fl, channel, slot, frequency_hz))
                save()
                next_snapshot = clock() + interval
            sleep(min(0.02 if audio else 0.2, max(0, end - clock())))
        report["capture_end"] = snapshot(radio, fl, channel, slot, frequency_hz)
        report["counter_deltas"] = counter_delta(report["capture_start"]["ui"], report["capture_end"]["ui"])
        report["complete"] = True
    except BaseException as exc:
        report["error"] = "%s: %s" % (type(exc).__name__, exc)
        raise
    finally:
        if capture:
            try:
                capture.stop()
            except Exception as exc:
                report["cleanup_errors"].append(str(exc))
            report["audio"] = capture.metrics
        if change_attempted:
            try:
                current = bytes(radio.link.read(fl.CHANNEL, channel - 1))
                if current not in (original, modified):
                    raise RuntimeError("Channel changed elsewhere; original record saved, automatic restore refused")
                if current != original:
                    radio.link.write(fl.CHANNEL, channel - 1, original)
                if bytes(radio.link.read(fl.CHANNEL, channel - 1)) != original:
                    raise RuntimeError("Channel restore verification failed")
                report["channel_restored"] = True
            except Exception as exc:
                report["channel_restored"] = False
                report["cleanup_errors"].append(str(exc))
        report["finished_utc"] = utc_now()
        report["elapsed_seconds"] = clock() - start
        report["transport"] = meter.metrics()
        radio.link.p = meter.inner
        if report["cleanup_errors"]:
            report["complete"] = False
        save()
    if report["cleanup_errors"]:
        raise RuntimeError("Cleanup incomplete; inspect " + str(path))
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="Prepared firmware source tree")
    parser.add_argument("--port", required=True, help="Explicit cable port or tcp:HOST:PORT")
    parser.add_argument("--output", type=Path, required=True, help="New private capture directory")
    parser.add_argument("--channel", type=int, required=True, help="Already selected APRS RX-only memory, 1-4000")
    parser.add_argument("--slot", choices=["A", "B", "C"], required=True)
    parser.add_argument("--frequency", default="144.800", help="Expected receive frequency in MHz")
    parser.add_argument("--seconds", type=float, default=60, help="1-600 seconds")
    parser.add_argument("--interval", type=float, default=5, help="Full snapshot interval, 1-60 seconds")
    parser.add_argument("--audio", action="store_true", help="Also record bounded normal receive audio")
    parser.add_argument("--open-squelch", action="store_true", help="Temporary SQL0 with exact channel restoration")
    args = parser.parse_args()
    if not 1 <= args.channel <= 4000 or not 1 <= args.seconds <= 600 or not 1 <= args.interval <= 60:
        parser.error("channel, duration or interval is outside its allowed range")
    try:
        freq = Decimal(args.frequency) * 1000000
        if not freq.is_finite() or freq < 18000000 or freq > 1000000000 or freq % 10:
            raise ValueError()
    except Exception:
        parser.error("frequency must be 18-1000 MHz on the 10 Hz grid")
    if not (re.fullmatch(r"COM[1-9][0-9]*", args.port, re.IGNORECASE)
            or args.port.startswith("/dev/") or re.fullmatch(r"tcp:[^:]+:[0-9]+", args.port)):
        parser.error("Use an explicit COM or /dev/ cable port, or tcp:HOST:PORT")
    fl, source_hash = load_link(args.source)
    print("Private capture: settings and received traffic must not be committed or published.", file=sys.stderr)
    with fl.Radio(args.port) as radio:
        report = run_session(radio, fl, args.output, args.channel, args.slot, int(freq), args.seconds,
                             args.audio, args.open_squelch, args.interval)
    report["link_source_sha256"] = source_hash
    (args.output / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("Capture complete:", args.output / "report.json")
    print(json.dumps(report.get("counter_deltas", {}), indent=2))


if __name__ == "__main__":
    main()
