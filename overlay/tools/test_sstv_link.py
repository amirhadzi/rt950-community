"""SSTV downloads through the Link client with 20-byte notifications and synthetic flash."""

import contextlib
import io
from pathlib import Path
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ferrite_link as wire  # noqa: E402


class RadioPort:
    slot = wire.SSTV_BASE + wire.SSTV_SLOT_LEN
    pixels = struct.pack("<3H", 0xF800, 0x07E0, 0x001F) + bytes(634)

    def __init__(self, lines=1):
        self.buf = bytearray()
        self.out = bytearray()
        self.authed = False
        self.reads = []
        self.header_reads = 0
        self.busy = False
        self.changed = False
        self.header = struct.pack("<4s4BHHII16sI", b"SSTV", 1, 1, 8, 0xFE, 320, lines, 50, 14_230_000,
                                  b"Test picture", 7).ljust(wire.SSTV_HEADER_LEN, b"\xff")

    def write(self, frame):
        if frame in (b"\3", b"\0"):
            return
        body = wire.cobs_decode(frame.removeprefix(b"\0")[:-1])
        ty, seq = body[:2]
        payload = body[2:-2]
        status = 0
        if ty == wire.HELLO:
            response = bytes([wire.PROTOCOL, 240, 0, 4]) + b"Test"
        elif ty == wire.AUTH:
            assert payload == b"1234"
            self.authed = True
            response = b""
        else:
            assert self.authed and ty == wire.DATA_READ
            op, addr, n = struct.unpack("<BIB", payload)
            assert op == 0 and 0 < n <= 232
            self.reads.append((addr, n))
            response = bytes([0xFF]) * n
            if self.busy:
                self.busy = False
                status, response = 7, b""
            elif addr == self.slot:
                self.header_reads += 1
                response = self.header
                if self.changed and self.header_reads > 1:
                    response = bytes([0xFF]) * n
            elif self.slot + wire.SSTV_PIXELS <= addr < self.slot + wire.SSTV_PIXELS + len(self.pixels):
                offset = addr - self.slot - wire.SSTV_PIXELS
                response = self.pixels[offset:offset + n]
        reply = bytes([ty | 0x80, seq, status]) + response
        self.out += wire.cobs_encode(reply + struct.pack("<H", wire.crc16(reply))) + b"\0"

    def read(self):
        chunk = bytes(self.out[:20])
        del self.out[:20]
        return chunk


class SstvLinkTests(unittest.TestCase):
    def run_cli(self, port, *args):
        with patch.object(wire.time, "sleep"):
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(wire.run(wire.Link(port), SimpleNamespace(cmd="sstv", args=args, pin="1234")), 0)
        return output.getvalue()

    def test_list_authenticates_and_retries_busy_read(self):
        port = RadioPort()
        port.busy = True
        output = self.run_cli(port)
        self.assertTrue(port.authed)
        self.assertEqual(len(port.reads), 5)
        self.assertEqual(port.reads[0], port.reads[1])
        self.assertIn("0 None", output)
        self.assertIn("'mode': 'Robot 36'", output)
        self.assertIn("'freq': 142.3", output)
        self.assertIn("3 None", output)

    def test_download_reads_only_picture_and_decodes_rgb565(self):
        from PIL import Image

        port = RadioPort()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.png"
            self.run_cli(port, "1", str(path))
            with Image.open(path) as image:
                self.assertEqual(image.size, (320, 1))
                self.assertEqual(list(image.getdata())[:3], [(255, 0, 0), (0, 255, 0), (0, 0, 255)])
        pixels = port.slot + wire.SSTV_PIXELS
        self.assertEqual(port.reads, [(port.slot, 64), (pixels, 232), (pixels + 232, 232), (pixels + 464, 176), (port.slot, 64)])

    def test_changed_or_unfinished_picture_is_never_saved(self):
        changed = RadioPort()
        changed.changed = True
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.png"
            with self.assertRaisesRegex(SystemExit, "changed during download"):
                self.run_cli(changed, "1", str(path))
            with self.assertRaisesRegex(SystemExit, "no stored rows"):
                self.run_cli(RadioPort(lines=0xFFFF), "1", str(path))
            self.assertFalse(path.exists())
