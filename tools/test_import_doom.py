"""Synthetic-only checks of the public WAD importer and original demo pack."""
import hashlib
import struct
import unittest
from pathlib import Path

from game_fixture import fixture
from import_doom import Wad, patch, thumbnail, convert


def wad(entries):
    body = bytearray(b"IWAD" + b"\0" * 8)
    directory = []
    for label, data in entries:
        directory.append((len(body), len(data), label.encode().ljust(8, b"\0")))
        body.extend(data)
    at = len(body)
    body.extend(b"".join(struct.pack("<II8s", *entry) for entry in directory))
    struct.pack_into("<II", body, 4, len(entries), at)
    return bytes(body)


class ImportTests(unittest.TestCase):
    def test_complete_synthetic_map_at_both_asset_sizes(self):
        vertices = [(0, 0), (0, 128), (128, 128), (128, 0)]
        sides = b''.join(struct.pack('<hh8s8s8sH', 0, 0, b'-', b'-', b'-', 0) for _ in range(4))
        lines = b''.join(struct.pack('<7H', i, (i + 1) % 4, 0, 11 if i == 2 else 0, 0, i, 65535) for i in range(4))
        sprite = struct.pack('<HHhhI', 1, 32, 0, 0, 12) + bytes([0, 32, 0]) + bytes(range(32)) + bytes([0, 255])
        data = wad([('PNAMES', struct.pack('<I', 0)), ('TEXTURE1', struct.pack('<I', 0)),
            ('PLAYPAL', bytes(range(256)) * 3), ('FLOOR', bytes([30]) * 4096), ('CEIL', bytes([90]) * 4096),
            ('PISGA0', sprite),
            ('E1M1', b''), ('THINGS', struct.pack('<hhHHH', 64, 64, 0, 1, 7)), ('LINEDEFS', lines),
            ('SIDEDEFS', sides), ('VERTEXES', b''.join(struct.pack('<hh', *v) for v in vertices)),
            ('SEGS', b''), ('SSECTORS', b''), ('NODES', b''),
            ('SECTORS', struct.pack('<hh8s8sHHH', 0, 128, b'FLOOR', b'CEIL', 192, 0, 0)),
            ('REJECT', b''), ('BLOCKMAP', b'')])
        large, report = convert(data)
        small, _ = convert(data, texture_size=16)
        balanced, balanced_report = convert(data, texture_size=16, sprite_size=32)
        self.assertEqual((report['vertices'], report['walls'], report['sectors']), (4, 4, 1))
        self.assertEqual(struct.unpack_from('<H', large, 56)[0], 32)
        self.assertEqual(struct.unpack_from('<H', small, 56)[0], 16)
        a, b = struct.unpack_from('<I', large, 44)[0], struct.unpack_from('<I', small, 44)[0]
        self.assertEqual(large[64:a], small[64:b], 'only image sampling changes, never geometry')
        self.assertLess(len(small), len(large))
        self.assertEqual(struct.unpack_from('<HH', balanced, 56), (16, 32))
        self.assertEqual(struct.unpack_from('<H', large, 58)[0], 0, 'legacy size marker remains zero')
        self.assertEqual(struct.unpack_from('<H', small, 58)[0], 0)
        self.assertEqual(large, convert(data, texture_size=32, sprite_size=32)[0])
        self.assertEqual(small, convert(data, texture_size=16, sprite_size=16)[0])
        lo = struct.unpack_from('<3I', large, 44)
        so = struct.unpack_from('<3I', small, 44)
        bo = struct.unpack_from('<3I', balanced, 44)
        self.assertEqual(small[so[0]:so[1]], balanced[bo[0]:bo[1]], 'world textures keep their smaller sampling')
        self.assertEqual(large[lo[1]:lo[2]], balanced[bo[1]:bo[2]], 'all sprite art retains full detail')
        self.assertEqual(len(balanced) - len(small), report['sprites'] * (32 * 32 - 16 * 16))
        self.assertEqual(balanced_report['sprite_size'], 32)
        with self.assertRaises(ValueError):
            convert(data, texture_size=8)
        with self.assertRaises(ValueError):
            convert(data, sprite_size=8)

    def test_lump_boundaries_and_duplicate_override(self):
        data = wad([("TEST", b"first"), ("TEST", b"second")])
        self.assertEqual(Wad(data).get("TEST"), b"second")
        for n in range(len(data)):
            with self.assertRaises((ValueError, struct.error)):
                Wad(data[:n])
        broken = bytearray(data)
        struct.pack_into("<I", broken, struct.unpack_from("<I", broken, 8)[0], 0xfffffff0)
        with self.assertRaises(ValueError):
            Wad(broken)

    def test_patch_posts_and_transparency(self):
        # Original tiny 2x3 graphic, deliberately not game artwork.
        data = struct.pack("<HHhhII", 2, 3, 0, 0, 16, 22) + bytes([0, 2, 0, 10, 20, 0, 255])
        data = data[:12] + struct.pack("<I", 23) + data[16:] + bytes([1, 1, 0, 30, 0, 255])
        width, height, pixels = patch(data)
        self.assertEqual((width, height), (2, 3))
        self.assertEqual(list(pixels), [10, 255, 20, 30, 255, 255])
        self.assertEqual(len(thumbnail(width, height, pixels)), 1024)
        with self.assertRaises(ValueError):
            patch(data[:-1])

    def test_only_valid_level_inputs(self):
        with self.assertRaisesRegex(ValueError, "Missing level"):
            convert(wad([]))
        with self.assertRaises(ValueError):
            Wad(b"not a wad")

    def test_original_demo_reproducible_and_marked_synthetic(self):
        expected = Path(__file__).resolve().parents[1] / "overlay/crates/ferrite-app/src/doom/demo.r95"
        pack = fixture()
        self.assertEqual(expected.read_bytes(), pack)
        self.assertEqual(struct.unpack_from("<H", pack, 26)[0], 0)
        self.assertLess(len(pack), 10_000)
        self.assertEqual(hashlib.sha256(pack).digest(), hashlib.sha256(fixture()).digest())


if __name__ == "__main__":
    unittest.main()
