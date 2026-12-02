import struct
import unittest

from repeater_asset import HEADER, WIDTHS, unpack, verify_repeater_asset


class RepeaterAssetTests(unittest.TestCase):
    def dictionary(self):
        # Two entirely synthetic entries, with every field and all eight call bytes exercised.
        fields = [struct.pack('<ii', 510_000_000, -120_000_000),
                  struct.pack('<ii', -1_799_000_000, 1_799_000_000),
                  struct.pack('<II', 14_500_000, 43_500_000),
                  struct.pack('<II', 14_560_000, 43_500_000),
                  struct.pack('<HH', 885, 0x8042), b'TESTN0CA', b'\0ABC LL1']
        offsets, at = [], HEADER
        for field in fields:
            offsets.append(at)
            at += len(field)
        offsets.append(at)
        asset = b'RPD1' + struct.pack('<HBB8H', 3, 1, 0, *offsets) + b''.join(fields)
        codes = bytes([0] * 7 + [1] * 7 + [0, 1, 0, 1, 0, 1, 0])
        rows = b''.join(field[codes[row * 7 + col] * width:][:width]
                        for row in range(3) for col, (field, width) in enumerate(zip(fields, WIDTHS)))
        return asset + codes, rows

    def test_dictionary_fields_and_exact_row_order(self):
        asset, rows = self.dictionary()
        self.assertEqual(unpack(asset), (rows, len(asset)))
        verify_repeater_asset(b'prefix' + asset + b'suffix', rows)
        for wrong in (rows[26:] + rows[:26], rows[:-1] + bytes([rows[-1] ^ 1])):
            with self.assertRaises(ValueError):
                verify_repeater_asset(asset, wrong)
        with self.assertRaises(ValueError):
            verify_repeater_asset(asset + asset, rows)

    def test_raw_and_empty_fallback(self):
        for rows in (b'', bytes(range(26)), bytes(range(26)) * 1024):
            asset = b'RPD1' + struct.pack('<HBB8H', len(rows) // 26, 0, 0, *([0] * 8)) + rows
            verify_repeater_asset(asset, rows)
            self.assertEqual(unpack(asset), (rows, len(asset)))
            corrupt = bytearray(asset)
            corrupt[8] = 1
            with self.assertRaises(ValueError):
                verify_repeater_asset(corrupt, rows)

    def test_invalid_boundaries_and_indices(self):
        asset, rows = self.dictionary()
        for end in range(len(asset)):
            with self.assertRaises(ValueError):
                verify_repeater_asset(asset[:end], rows)
        for at, value in ((6, 2), (7, 1), (8, 0), (10, 0), (22, 0), (len(asset) - 1, 2)):
            broken = bytearray(asset)
            broken[at] = value
            with self.assertRaises(ValueError):
                verify_repeater_asset(broken, rows)
        with self.assertRaises(ValueError):
            verify_repeater_asset(asset, b'bad length')


if __name__ == '__main__':
    unittest.main()
