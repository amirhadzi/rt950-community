import struct
import unittest

from boot_asset import verify_boot_asset


class BootAssetTest(unittest.TestCase):
    palette = bytes(range(32))

    def asset(self, runs, mode, body):
        return self.palette + b"RT95IDX1" + struct.pack("<IIB", len(runs), len(body), mode) + body

    def test_raw(self):
        runs = bytes(range(256))
        asset = self.asset(runs, 0, runs)
        verify_boot_asset(b"prefix" + asset + b"suffix", self.palette + runs)
        with self.assertRaises(ValueError):
            verify_boot_asset(asset[:-1], self.palette + runs)

    def test_canonical_codes_and_integrity(self):
        # Symbol 0 uses one bit. Symbol 1 uses eight; the remaining 254 use nine.
        counts = [1] + [0] * 6 + [1, 254] + [0] * 7
        bits = "0" + "10000000" + "111111111"  # symbols 0, 1, 255
        stream = int(bits.ljust(24, "0"), 2).to_bytes(3, "big")
        runs = bytes([0, 1, 255])
        body = struct.pack("<16H", *counts) + bytes(range(256)) + stream
        asset = self.asset(runs, 1, body)
        verify_boot_asset(asset, self.palette + runs)
        for broken in (asset[:-1], asset[:-1] + bytes([asset[-1] ^ 1]),
                       self.asset(runs, 1, body + b"\0"), self.asset(runs, 1, bytes(32) + body[32:])):
            with self.assertRaises(ValueError):
                verify_boot_asset(broken, self.palette + runs)
        with self.assertRaises(ValueError):
            verify_boot_asset(asset, self.palette + runs[:-1] + b"\xfe")


if __name__ == "__main__":
    unittest.main()
