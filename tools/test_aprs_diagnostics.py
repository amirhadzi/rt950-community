"""Host-only checks. No serial dependency or radio is opened."""
import json
from pathlib import Path
import struct
import tempfile
import unittest
import wave
from unittest.mock import patch

import aprs_diagnostics as d


def channel():
    # Independent wire fixture: number/zone/frequency/name, SlotCfg, flags, tones.
    return (struct.pack("<HHI", 0, 65535, 14480000) + b"APRS TEST".ljust(16, b"\0")
            + struct.pack("<BBHHiBBBBBBB", 1, 1, 0, 0, 0, 0, 3, 1, 0, 0, 6, 0))


class Fl:
    CHANNEL, APRS, AUDIO, BAUD = 2, 5, 0x56, 0x20

    @staticmethod
    def parse_status(raw):
        parts = dict(x.split("=", 1) for x in raw.split()[1:])
        return {"active": parts["act"], "keyed": None if parts["keyed"] == "-" else parts["keyed"]}

    @staticmethod
    def parse_ui(raw):
        return {line.split()[0]: dict(x.split("=", 1) for x in line.split()[1:]) for line in raw.splitlines()}

    @staticmethod
    def ulaw_decode(raw):
        return [0 for _ in raw]


class Port:
    ser = None
    buf = bytearray()

    def read(self):
        return b"reply"

    def write(self, data):
        return len(data)


class Link:
    def __init__(self):
        self.record = channel()
        self.p = Port()
        self.audio = []
        self.ops = []
        self.started = False
        self.fail_start = False
        self.sent_audio = False

    def read(self, kind, index):
        self.ops.append(("read", kind, index))
        if (kind, index) == (2, 0):
            return self.record
        if (kind, index) == (5, 0):
            return bytes(25)
        raise AssertionError("Unexpected read")

    def write(self, kind, index, raw):
        assert (kind, index) == (2, 0), "Only the original channel may be restored"
        self.ops.append(("write", kind, index, raw))
        self.record = raw

    def ok(self, kind, payload):
        assert kind == 0x56, "Only receive-audio start/stop is allowed on this fake transport"
        assert payload in (b"\0", b"\1")
        self.ops.append(("ok", kind, payload))
        self.started = payload == b"\1"
        if self.started and self.fail_start:
            raise TimeoutError("Lost start reply")
        return struct.pack("<HH", 12000, 2)

    def send(self, kind, payload):
        assert (kind, payload) == (0x56, b"\1")
        self.ops.append(("send", kind, payload))

    def answers(self):
        if self.started and not self.sent_audio:
            self.audio.extend(struct.pack("<HBB", seq, 1, 0) + b"\xff\xff" for seq in (1, 3, 3))
            self.sent_audio = True
        return []


class Radio:
    def __init__(self):
        self.link = Link()
        self.values = {path: "Off" for path in d.SETTINGS.values()}
        self.values["0 5 4"] = "144.800"
        self.status_raw = "st scr=Home act=B keyed=- remote=0 mode=off A=-/0 B=-/0 C=-/0 xb=0"
        self.slot_raw = 'B* ch 1 "APRS TEST" 144.80000 mode=NFM power=low tone=off'
        self.commands = []
        self.ui_reads = 0
        self.fail_after_change = False
        self.external_change = False
        self.lose_change_reply = False
        self.lpm = 0

    def status_text(self):
        return self.status_raw

    def cmd(self, command):
        self.commands.append(command)
        if command == "slot B":
            return self.slot_raw
        if command.startswith("get ") and command[4:] in self.values:
            return command[4:] + " Setting: " + self.values[command[4:]]
        if command == "ch 1 squelch 0":
            data = bytearray(self.link.record)
            data[36] = 0
            self.link.record = bytes(data)
            if self.lose_change_reply:
                raise TimeoutError("Lost squelch command response")
            return "Channel 1 saved"
        raise AssertionError("Unexpected command, including any transmit command: " + command)

    def ui_text(self, what):
        if what == 4:
            return 'radio build="synthetic fixture"'
        assert what == 0
        self.ui_reads += 1
        if self.ui_reads > 1 and self.fail_after_change:
            if self.external_change:
                data = bytearray(self.link.record)
                data[8] = ord("X")
                self.link.record = bytes(data)
            raise TimeoutError("Readback failed")
        return "decode frames=%d missed=0 noise=2\nadcraw samples=192 capture=1 fresh=1\nbar lpm=%d" % (self.ui_reads, self.lpm)


class SerialLink(Link):
    """The receive capture's baud handshake and protocol refusal, without serial I/O."""
    def __init__(self):
        super().__init__()
        self.p.ser = object()
        self.p.baud = lambda rate: self.ops.append(("local_baud", rate))
        self.stop_error = None

    def hello(self):
        self.ops.append(("hello",))

    def ok(self, kind, payload):
        if kind == Fl.BAUD:
            self.ops.append(("remote_baud", struct.unpack("<I", payload)[0]))
            return b""
        if (kind, payload) == (Fl.AUDIO, b"\0") and self.stop_error is not None:
            self.ops.append(("ok", kind, payload))
            raise self.stop_error
        return super().ok(kind, payload)


class Clock:
    now = 0.0

    def clock(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class DiagnosticsTests(unittest.TestCase):
    def test_real_setting_annotations_and_inactive_auto_power(self):
        r = Radio()
        r.values["0 1 1"] = "Off (not the default)"
        r.values["0 7 7 2"] = "Auto"
        with tempfile.TemporaryDirectory() as tmp:
            self.assertTrue(self.session(r, Path(tmp) / "capture")["complete"])
        for value, active in (("Auto", 1), ("Auto: on", 1), ("On", 0)):
            r.values["0 7 7 2"], r.lpm = value, active
            with tempfile.TemporaryDirectory() as tmp, self.assertRaises(d.PreflightError):
                self.session(r, Path(tmp) / "capture", open_squelch=True)
        self.assertNotIn("ch 1 squelch 0", r.commands)

    def session(self, radio, output, **kwargs):
        clock = Clock()
        return d.run_session(radio, Fl, output, 1, "B", 144800000, seconds=1,
                             clock=clock.clock, sleep=clock.sleep, **kwargs)

    def test_read_only_default_and_complete_snapshots(self):
        r = Radio()
        original = r.link.record
        with tempfile.TemporaryDirectory() as tmp:
            report = self.session(r, Path(tmp) / "capture")
        self.assertTrue(report["complete"])
        self.assertIn("before", report)
        self.assertIn("capture_end", report)
        self.assertEqual(original, r.link.record)
        self.assertFalse(any(x[0] != "read" for x in r.link.ops))
        self.assertTrue(all(x.startswith("get ") or x == "slot B" for x in r.commands))
        self.assertEqual(report["counter_deltas"]["decode"]["frames"]["delta"], 1)

    def test_unsafe_preflight_never_mutates(self):
        def no_rx(r):
            raw = bytearray(r.link.record)
            raw[39] &= ~4
            r.link.record = bytes(raw)
        cases = [lambda r: r.values.update({"0 5 3": "On"}),
                 lambda r: r.values.update({"0 5 6 1": "Every 10 min"}),
                 lambda r: r.values.update({"0 8 2 1": "On"}), no_rx,
                 lambda r: setattr(r, "slot_raw", "B* vfo 144.80000 mode=NFM"),
                 lambda r: setattr(r, "slot_raw", 'B* ch 2 "OTHER" 144.80000 mode=NFM'),
                 lambda r: setattr(r, "status_raw", r.status_raw.replace("keyed=-", "keyed=B")),
                 lambda r: setattr(r, "status_raw", r.status_raw.replace("mode=off", "mode=acars"))]
        for change in cases:
            with self.subTest(change=change), tempfile.TemporaryDirectory() as tmp:
                r = Radio()
                change(r)
                with self.assertRaises(d.PreflightError):
                    self.session(r, Path(tmp) / "capture", open_squelch=True, audio=True)
                self.assertFalse(any(x[0] != "read" for x in r.link.ops))
                self.assertNotIn("ch 1 squelch 0", r.commands)

    def test_sql_zero_restores_exact_record_success_or_failure(self):
        for failure in (None, "readback", "lost_change_reply"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as tmp:
                r = Radio()
                original = r.link.record
                r.fail_after_change = failure == "readback"
                r.lose_change_reply = failure == "lost_change_reply"
                output = Path(tmp) / "capture"
                if failure:
                    with self.assertRaises(TimeoutError):
                        self.session(r, output, open_squelch=True)
                else:
                    self.session(r, output, open_squelch=True)
                self.assertEqual(r.link.record, original)
                report = json.loads((output / "report.json").read_text())
                self.assertTrue(report["channel_restored"])
                self.assertEqual(bytes.fromhex(report["before"]["channel_hex"]), original)

    def test_concurrent_edit_is_not_overwritten(self):
        r = Radio()
        r.fail_after_change = r.external_change = True
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "capture"
            with self.assertRaises(TimeoutError):
                self.session(r, output, open_squelch=True)
            report = json.loads((output / "report.json").read_text())
        self.assertFalse(report["channel_restored"])
        self.assertFalse(report["complete"])
        self.assertEqual(r.link.record[8], ord("X"))
        self.assertFalse(any(x[0] == "write" for x in r.link.ops))

    def test_audio_loss_metrics_stop_and_wave(self):
        r = Radio()
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "capture"
            report = self.session(r, output, audio=True)
            with wave.open(str(output / "receive.wav"), "rb") as wav:
                self.assertEqual((wav.getframerate(), wav.getnframes()), (12000, 6))
        self.assertEqual(report["audio"]["lost_blocks"], 1)
        self.assertEqual(report["audio"]["sequence_discontinuities"], 1)
        self.assertEqual(r.link.ops[-1], ("ok", 0x56, b"\0"))

    def test_audio_stop_attempted_when_start_response_is_lost(self):
        r = Radio()
        r.link.fail_start = True
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(TimeoutError):
                self.session(r, Path(tmp) / "capture", audio=True)
        self.assertEqual(r.link.ops[-1], ("ok", 0x56, b"\0"))

    def test_protocol_stop_refusal_still_closes_wave_and_restores_baud(self):
        r = Radio()
        r.link = SerialLink()
        r.link.stop_error = SystemExit("0x56: busy")
        with tempfile.TemporaryDirectory() as tmp, patch.object(d.time, "sleep"):
            capture = d.AudioCapture(r, Fl, Path(tmp) / "receive.wav")
            capture.start()
            r.link.answers()  # Queued samples must be saved even if AUDIO stop is refused.
            with self.assertRaisesRegex(RuntimeError, "stop audio: SystemExit: 0x56: busy") as caught:
                capture.stop()
            self.assertIs(caught.exception.__cause__, r.link.stop_error)
            self.assertIsNone(capture.wav._file, "WAV handle is closed")
            with wave.open(str(capture.path), "rb") as wav:
                self.assertEqual((wav.getframerate(), wav.getnframes()), (12000, 6))
        self.assertEqual(r.link.ops[-4:], [("ok", Fl.AUDIO, b"\0"),
                                         ("remote_baud", 115200), ("local_baud", 115200), ("hello",)])

    def test_wave_close_failure_does_not_skip_baud_restore(self):
        r = Radio()
        r.link = SerialLink()
        r.link.stop_error = SystemExit("0x56: refused")
        with tempfile.TemporaryDirectory() as tmp, patch.object(d.time, "sleep"):
            capture = d.AudioCapture(r, Fl, Path(tmp) / "receive.wav")
            capture.start()
            original_close = capture.wav.close
            closed = []
            def failed_close():
                original_close()
                closed.append(True)
                raise OSError("WAV flush failed")
            with patch.object(capture.wav, "close", side_effect=failed_close):
                with self.assertRaisesRegex(RuntimeError, "stop audio: SystemExit:.*close WAV: OSError: WAV flush failed"):
                    capture.stop()
            self.assertEqual(closed, [True])
            self.assertIsNone(capture.wav._file)
        self.assertEqual(r.link.ops[-3:], [("remote_baud", 115200), ("local_baud", 115200), ("hello",)])

    def test_protocol_stop_refusal_does_not_skip_channel_restore_or_report(self):
        r = Radio()
        r.link = SerialLink()
        r.link.stop_error = SystemExit("0x56: busy")
        original = r.link.record
        with tempfile.TemporaryDirectory() as tmp, patch.object(d.time, "sleep"):
            output = Path(tmp) / "capture"
            with self.assertRaisesRegex(RuntimeError, "Cleanup incomplete"):
                self.session(r, output, audio=True, open_squelch=True)
            report = json.loads((output / "report.json").read_text())
            with wave.open(str(output / "receive.wav"), "rb") as wav:
                self.assertEqual(wav.getnframes(), 6)
        self.assertEqual(r.link.record, original)
        self.assertTrue(report["channel_restored"])
        self.assertFalse(report["complete"])
        self.assertIn("SystemExit: 0x56: busy", report["cleanup_errors"][0])
        self.assertIn(("local_baud", 115200), r.link.ops)

    def test_unknown_counter_reset_is_not_a_large_positive_delta(self):
        result = d.counter_delta({"decode": {"frames": "20"}}, {"decode": {"frames": "1"}})
        self.assertIsNone(result["decode"]["frames"]["delta"])
        self.assertTrue(result["decode"]["frames"]["reset_or_wrap"])

    def test_restore_failure_is_recorded_and_not_reported_complete(self):
        r = Radio()
        def fail_write(kind, index, raw):
            raise OSError("Cable disconnected during restore")
        r.link.write = fail_write
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "capture"
            with self.assertRaisesRegex(RuntimeError, "Cleanup incomplete"):
                self.session(r, output, open_squelch=True)
            report = json.loads((output / "report.json").read_text())
        self.assertFalse(report["complete"])
        self.assertFalse(report["channel_restored"])
        self.assertIn("Cable disconnected", report["cleanup_errors"][0])

    def test_port_metrics(self):
        p = d.MeteredPort(Port())
        p.write(b"req")
        self.assertEqual(p.read(), b"reply")
        self.assertEqual(p.metrics(), dict(rx_bytes=5, tx_bytes=3, read_calls=1, write_calls=1))
        p.buf = bytearray(b"unconsumed")
        self.assertEqual(p.inner.buf, b"unconsumed")

    def test_channel_guards(self):
        edits = [(24, 2), (26, 1), (38, 1), (39, 4), (4, 0)]
        for offset, value in edits:
            with self.subTest(offset=offset), tempfile.TemporaryDirectory() as tmp:
                r = Radio()
                raw = bytearray(r.link.record)
                raw[offset] = value
                r.link.record = bytes(raw)
                with self.assertRaises(d.PreflightError):
                    self.session(r, Path(tmp) / "capture", open_squelch=True)
                self.assertTrue(all(op[0] == "read" for op in r.link.ops))

    def test_refuses_tracked_output_location_before_radio_access(self):
        r = Radio()
        with self.assertRaises(ValueError):
            self.session(r, Path(d.__file__).resolve().parent.parent / "captures-do-not-create")
        self.assertEqual(r.link.ops, [])


if __name__ == "__main__":
    unittest.main()
