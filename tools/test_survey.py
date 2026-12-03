import argparse
import csv
import io
import json
import os
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

import survey


def reply(run=1, elapsed=2000, observed=800, busy=200, running=1):
    header, rows, _ = survey.parse_reply(list(survey.demo_replies())[-1])
    header.update(run=run, elapsed_ms=elapsed, running=running)
    for row in rows:
        row.update(observed_ms=observed, busy_ms=busy if row["channel"] == 0 else 0,
                   samples=observed // 50 + 1 if observed else 0, last_ms=elapsed,
                   peak_dbm=(-80 if row["channel"] == 0 else -115) if observed else None)
    return "\n".join(json.dumps(value) for value in (header, *rows))


class SurveyTest(unittest.TestCase):
    def capture(self):
        output = io.StringIO()
        return survey.Capture(output, "test", "synthetic-test-session"), output

    def records(self, output):
        return [json.loads(line) for line in output.getvalue().splitlines()]

    def csv_rows(self, capture):
        output = io.StringIO()
        capture.write_csv(output)
        return list(csv.DictReader(io.StringIO(output.getvalue())))

    def test_complete_snapshot_and_non_atomic_header(self):
        # Rows can be produced after the header: do not reject exposure > header's elapsed field.
        header, rows, issues = survey.parse_reply(reply(elapsed=1))
        self.assertEqual(issues, [])
        self.assertEqual(header["timebase"], "uptime_ms")
        self.assertEqual(rows[0]["observed_ms"], 800)

    def test_truncated_or_missing_rows_stay_missing(self):
        capture, output = self.capture()
        text = reply().splitlines()
        capture.accept("\n".join(text[:2] + [text[2][:20]]))
        records = self.records(output)
        self.assertEqual(records[1]["reason"], "incomplete_reply")
        self.assertFalse(records[2]["complete"])
        self.assertEqual([row["channel"] for row in records[2]["rows"]], [0])
        self.assertEqual(len(self.csv_rows(capture)), 1)
        self.assertEqual(survey.parse_reply("\n".join(text[:2]))[2], ["missing channels: 1"])

    def test_malformed_headers_and_duplicate_rows(self):
        text = reply().splitlines()
        header = json.loads(text[0])
        for field, bad in (("running", True), ("mode", 3), ("timebase", "utc"), ("run", -1)):
            changed = dict(header, **{field: bad})
            self.assertIsNone(survey.parse_reply(json.dumps(changed) + "\n" + "\n".join(text[1:]))[0])
        self.assertIsNone(survey.parse_reply(text[0][:-1])[0])
        self.assertTrue(any("duplicate" in value for value in survey.parse_reply("\n".join(text + [text[1]]))[2]))
        self.assertIsNone(survey.parse_reply("\n".join(text + [text[0]]))[0])

    def test_impossible_row_counters_are_rejected(self):
        header, rows, _ = survey.parse_reply(reply())
        for changed in (dict(rows[0], busy_ms=801), dict(rows[0], samples=0),
                        dict(rows[0], freq_hz=145_500_001), dict(rows[0], observed_ms=True),
                        dict(rows[0], peak_dbm=float("nan"))):
            with self.assertRaises(ValueError):
                survey.validate_row(changed, header["channels"])

    def test_unknown_occupancy_is_blank_and_repeated_totals_are_not_added(self):
        capture, _ = self.capture()
        capture.accept(reply(observed=0, busy=0))
        self.assertEqual(self.csv_rows(capture)[0]["occupancy_percent"], "")
        capture.accept(reply())
        capture.accept(reply(elapsed=3000))
        rows = self.csv_rows(capture)
        self.assertEqual((rows[0]["observed_ms"], rows[0]["busy_ms"], rows[0]["occupancy_percent"]), ("800", "200", "25.000"))
        self.assertEqual(rows[1]["occupancy_percent"], "0.000")

    def test_new_run_and_same_id_counter_reset_create_separate_epochs(self):
        capture, output = self.capture()
        capture.accept(reply())
        capture.accept(reply(run=2, elapsed=1000, observed=400, busy=100))
        capture.accept(reply(run=2, elapsed=1500, observed=100, busy=50))
        rows = self.csv_rows(capture)
        self.assertEqual(len(rows), 6)
        self.assertEqual([row["epoch"] for row in rows], ["0", "0", "1", "1", "2", "2"])
        self.assertEqual([r["reason"] for r in self.records(output) if r["kind"] == "gap"],
                         ["run_changed", "channel_counter_reset"])

    def test_uptime_wrap_is_not_a_counter_reset(self):
        capture, output = self.capture()
        lines = reply().splitlines()
        old = [json.loads(value) for value in lines]
        new = [json.loads(value) for value in lines]
        for row in old[1:]:
            row["last_ms"] = survey.U32_MAX - 10
        for row in new[1:]:
            row["last_ms"] = 20
        capture.accept("\n".join(map(json.dumps, old)))
        capture.accept("\n".join(map(json.dumps, new)))
        self.assertEqual(capture.epoch, 0)
        self.assertFalse(any(r["kind"] == "gap" for r in self.records(output)))

    def test_clock_gaps_are_explicit_and_do_not_zero_channels(self):
        capture, output = self.capture()
        capture.accept(reply())
        parts = [json.loads(line) for line in reply().splitlines()]
        parts[0]["clock_gaps"] = 1
        capture.accept("\n".join(map(json.dumps, parts)))
        self.assertEqual(capture.epoch, 0)
        self.assertEqual([r["reason"] for r in self.records(output) if r["kind"] == "gap"], ["radio_clock_discontinuity"])
        self.assertEqual(self.csv_rows(capture)[0]["observed_ms"], "800")
        capture.accept(reply())
        self.assertEqual(capture.epoch, 1)
        self.assertEqual([r["reason"] for r in self.records(output) if r["kind"] == "gap"][-1], "clock_counter_reset")

    def test_demo_and_replay_need_no_transport_and_preserve_receipt_utc(self):
        with tempfile.TemporaryDirectory() as temp:
            first, second = Path(temp) / "demo.jsonl", Path(temp) / "replay.jsonl"
            with patch.object(survey, "load_link", side_effect=AssertionError("transport must not be imported")):
                self.assertEqual(survey.main(["--demo", "--output", str(first)]), 0)
                self.assertEqual(survey.main(["--replay", str(first), "--output", str(second)]), 0)
            original = [json.loads(line) for line in first.read_text().splitlines() if json.loads(line)["kind"] == "snapshot"]
            copied = [json.loads(line) for line in second.read_text().splitlines() if json.loads(line)["kind"] == "snapshot"]
            self.assertEqual([r["received_utc"] for r in original], [r["received_utc"] for r in copied])
            self.assertEqual([r["header"] for r in original], [r["header"] for r in copied])
            self.assertNotEqual(original[0]["session_uuid"], copied[0]["session_uuid"])

    def test_replay_rejects_truncation_and_unsafe_receipt_text(self):
        capture, output = self.capture()
        capture.accept(reply(), "2026-12-02T16:00:00.000Z")
        records = self.records(output)
        records[-1]["received_utc"] = "=1+1"
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "broken.jsonl"
            path.write_text("\n".join(map(json.dumps, records)) + '\n{"schema":', encoding="utf-8")
            imported, result = self.capture()
            with self.assertRaises(ValueError):
                survey.replay(path, imported)
            self.assertEqual(self.csv_rows(imported), [])
            self.assertTrue(all(r["reason"] == "malformed_capture_record" for r in self.records(result) if r["kind"] == "gap"))

    def test_frequency_input_and_existing_file_protection(self):
        self.assertEqual(survey.frequency("145.50000"), "145.5")
        for value in ("NaN", "Infinity", "-1", "145.500001", "1300.00001"):
            with self.assertRaises(argparse.ArgumentTypeError):
                survey.frequency(value)
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "keep.jsonl"
            path.write_text("keep", encoding="utf-8")
            with self.assertRaises(SystemExit):
                survey.main(["--demo", "--output", str(path)])
            self.assertEqual(path.read_text(), "keep")


class FakeRadio:
    def __init__(self, replies):
        self.replies = iter(replies)
        self.commands = []
        self.closed = False

    def cmd(self, command):
        self.commands.append(command)
        result = next(self.replies)
        if isinstance(result, Exception):
            raise result
        return result

    def close(self):
        self.closed = True


class LifecycleTest(unittest.TestCase):
    capture = SurveyTest.capture
    records = SurveyTest.records

    def run_capture(self, radio, frequencies=None):
        capture, output = self.capture()
        args = types.SimpleNamespace(frequencies=frequencies, dwell_ms=1000, threshold_dbm=-100, duration=1, poll=1)
        now = [0]
        def sleep(seconds):
            now[0] += seconds
        result = survey.collect(args, capture, lambda: radio, lambda: now[0], sleep)
        return result, self.records(output)

    def test_owned_run_stopped_in_finally_and_transport_closed(self):
        radio = FakeRadio([reply(), reply(), reply(), reply(running=0)])
        result, records = self.run_capture(radio, ["145.5", "145.525"])
        self.assertEqual(result, 0)
        self.assertEqual(radio.commands, ["survey start 1000 -100 145.5 145.525", "survey", "survey", "survey stop"])
        self.assertTrue(radio.closed)
        self.assertTrue(any(r.get("action") == "stop_confirmed" for r in records))

    def test_observer_does_not_stop_preexisting_run(self):
        radio = FakeRadio([reply()])
        result, _ = self.run_capture(radio)
        self.assertEqual(result, 0)
        self.assertEqual(radio.commands, ["survey"])
        self.assertTrue(radio.closed)

    def test_disconnect_records_gap_and_stop_uncertainty(self):
        radio = FakeRadio([reply(), OSError("disconnected"), OSError("disconnected")])
        result, records = self.run_capture(radio, ["145.5"])
        self.assertEqual(result, 2)
        self.assertTrue(radio.closed)
        self.assertEqual([r["reason"] for r in records if r["kind"] == "gap"],
                         ["transport_or_command_failure", "stop_unconfirmed"])

    def test_replaced_run_is_not_stopped(self):
        radio = FakeRadio([reply(), reply(run=2), reply(run=2)])
        result, records = self.run_capture(radio, ["145.5"])
        self.assertEqual(result, 0)
        self.assertNotIn("survey stop", radio.commands)
        self.assertTrue(any(r.get("reason") == "owned_run_replaced" for r in records))

    def test_lost_start_acknowledgement_does_not_claim_an_unknown_run(self):
        radio = FakeRadio([TimeoutError("lost"), reply()])
        result, records = self.run_capture(radio, ["145.5"])
        self.assertEqual(result, 2)
        self.assertNotIn("survey stop", radio.commands)
        self.assertTrue(any(r.get("reason") == "stop_unconfirmed" for r in records))


class LinkTest(unittest.TestCase):
    def test_pagination_and_auth_use_existing_protocol_without_speed_changes(self):
        calls = []
        chunks = iter([(0, b"\1\xf0\0"), (5, b""), (0, b""), (0, b"\1first\n"), (0, b"\0second\n")])
        port = types.SimpleNamespace(close=lambda: calls.append("close"))
        class Link:
            def __init__(self, given):
                self.want_lz = True
                self.given = given
            def ask(self, kind, payload, **options):
                calls.append((kind, payload))
                return next(chunks)
        module = types.SimpleNamespace(Port=lambda spec: port, Link=Link, PROTOCOL=1, HELLO=1, INFO=2, AUTH=4, CMD=49, MORE=50)
        client = survey.SurveyLink(module, "fake", "1234")
        self.assertFalse(client.link.want_lz)
        self.assertEqual(client.cmd("survey"), "first\nsecond\n")
        client.close()
        self.assertEqual(calls[1:3], [(2, b""), (4, b"1234")])
        self.assertEqual(calls[3:5], [(49, b"survey"), (50, b"")])
        self.assertEqual(calls[-1], "close")

    def test_failed_probe_closes_without_auth_or_command(self):
        calls = []
        port = types.SimpleNamespace(close=lambda: calls.append("close"))
        class Link:
            def __init__(self, given):
                pass
            def ask(self, kind, payload, **options):
                calls.append(kind)
                if kind == 1:
                    return 0, b"\1\xf0\0"
                raise TimeoutError("probe unavailable")
        module = types.SimpleNamespace(Port=lambda spec: port, Link=Link, PROTOCOL=1, HELLO=1, INFO=2, AUTH=4)
        with self.assertRaises(TimeoutError):
            survey.SurveyLink(module, "fake", "1234")
        self.assertEqual(calls, [1, 2, "close"])

    @unittest.skipUnless(os.environ.get("RT950_SURVEY_LINK_TEST_SOURCE"), "set RT950_SURVEY_LINK_TEST_SOURCE to a prepared checkout")
    def test_reference_transport_handoff_barrier_and_no_command_replay(self):
        # Use the pinned reference client's real COBS, CRC, sequence handling and safe-read retry logic.
        # Only the wire is synthetic: after compression is disabled, the firmware's next UI poll can
        # discard a partial first request while releasing its old Zip buffer (Ports::poll).
        module = survey.load_link(os.environ["RT950_SURVEY_LINK_TEST_SOURCE"])
        class Clock:
            value = 100.0
            def now(self):
                return self.value
            def sleep(self, delay):
                self.value += delay
        class Wire:
            def __init__(self, clock, lose_command_reply):
                self.clock, self.lose_command_reply = clock, lose_command_reply
                self.buf, self.input, self.output = bytearray(), bytearray(), bytearray()
                self.requests, self.executed = [], []
                self.handoff, self.closed = False, False
            def write(self, data):
                self.input.extend(data)
                while b"\0" in self.input:
                    raw, _, rest = self.input.partition(b"\0")
                    self.input = bytearray(rest)
                    if not raw:
                        continue
                    try:
                        frame = module.cobs_decode(raw)
                    except ValueError:
                        continue  # the reference client's initial Ctrl-C, before its sync
                    if len(frame) < 4 or module.crc16(frame[:-2]) != int.from_bytes(frame[-2:], "little"):
                        continue
                    kind, seq, payload = frame[0], frame[1], frame[2:-2]
                    self.requests.append((kind, payload))
                    if kind == module.HELLO:
                        self.handoff = True
                        body = bytes([module.PROTOCOL, 240, 1, 1]) + b"v" + bytes([1, 0])
                    elif self.handoff:
                        self.handoff = False
                        continue  # first frame was lost, never executed
                    elif kind == module.INFO:
                        body = b"synthetic identity: discard this probe payload"
                    elif kind == module.CMD:
                        self.executed.append(payload)
                        if self.lose_command_reply:
                            continue  # executed, but the reply was lost: retrying would act twice
                        body = b"\0ready\n"
                    else:
                        raise AssertionError(f"unexpected wire request {kind}")
                    answer = bytes([kind | 0x80, seq, 0]) + body
                    self.output.extend(module.cobs_encode(answer + module.crc16(answer).to_bytes(2, "little")) + b"\0")
            def read(self):
                self.clock.sleep(0.1)
                data = bytes(self.output)
                self.output.clear()
                return data
            def close(self):
                self.closed = True
        command = "survey start 1000 -100 145.5 145.525"
        for lose_reply in (False, True):
            with self.subTest(lose_command_reply=lose_reply):
                clock = Clock()
                wire = Wire(clock, lose_reply)
                with patch.object(module, "Port", return_value=wire), \
                     patch.object(module.time, "time", clock.now), \
                     patch.object(module.time, "monotonic", clock.now), \
                     patch.object(module.time, "sleep", clock.sleep):
                    client = survey.SurveyLink(module, "synthetic")
                    self.assertIsNone(client.link.lz)
                    if lose_reply:
                        with self.assertRaises(TimeoutError):
                            client.cmd(command)
                    else:
                        self.assertEqual(client.cmd(command), "ready\n")
                    client.close()
                self.assertEqual([kind for kind, _ in wire.requests],
                                 [module.HELLO, module.INFO, module.INFO, module.CMD])
                self.assertEqual(wire.executed, [command.encode("ascii")])
                self.assertTrue(wire.closed)


if __name__ == "__main__":
    unittest.main()
