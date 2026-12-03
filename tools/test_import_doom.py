"""Synthetic-only checks of the public WAD importer and original demo pack."""
import hashlib
import struct
import unittest
from pathlib import Path

from game_fixture import fixture
from import_doom import Wad, patch, thumbnail, convert, opening_map, sector_at, NONE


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


def opening_fixture(reverse=False):
    """Original synthetic rooms: start, closed door, later room, window, sky."""
    cells = [(0, 0, 128, 128), (128, 0, 144, 128), (144, 0, 272, 128),
             (0, 128, 128, 144), (0, 144, 128, 272), (400, 0, 528, 128)]
    sectors = [(0, 128, b'FLOOR', b'CEIL', 192, 0, 0) for _ in cells]
    sectors[1] = (0, 0, b'FLOOR', b'CEIL', 192, 0, 0)
    sectors[3] = (8, 120, b'FLOOR', b'CEIL', 192, 0, 0)
    sectors[4] = (0, 128, b'OUTFLOOR', b'F_SKY1', 255, 0, 0)
    sectors[5] = (0, 128, b'UNUSED', b'CEIL', 192, 0, 0)
    vertices, lines, sides, edges = [], [], [], {}
    for si in ([1, 0, 2, 3, 4, 5] if reverse else range(len(cells))):
        x, y, xx, yy = cells[si]
        polygon = [(x, y), (x, yy), (xx, yy), (xx, y)]
        for a, b in zip(polygon, polygon[1:] + polygon[:1]):
            for point in (a, b):
                if point not in vertices:
                    vertices.append(point)
            side = len(sides)
            texture = f'WALL{si}'.encode()
            sides.append((7, 3, b'DOOR' if si == 0 else texture, texture, texture, si))
            if (b, a) in edges:
                li = edges[(b, a)]
                old = lines[li]
                pair = {sides[old[5]][5], si}
                lines[li] = (*old[:2], 5 if pair == {0, 3} else 4,
                             1 if pair == {0, 1} else 0, 0, old[5], side)
                if pair == {0, 1}:
                    # A real closed door has its artwork in the upper slot.
                    for sid in (old[5], side):
                        xoff, yoff, upper, lower, _, ss = sides[sid]
                        sides[sid] = (xoff, yoff, upper, lower, b'-', ss)
            else:
                edges[(a, b)] = len(lines)
                lines.append((vertices.index(a), vertices.index(b), 1, 0, 0, side, NONE))
    things = [(64, 64, 0, 1, 7), (32, 32, 0, 2007, 7), (192, 64, 180, 3004, 7),
              (64, 200, 0, 2011, 7), (464, 64, 0, 3001, 7)]
    return vertices, lines, sides, sectors, things


def map_wad(parts):
    vertices, lines, sides, sectors, things = parts
    formats = [('THINGS', '<hhHHH', things), ('LINEDEFS', '<7H', lines),
               ('SIDEDEFS', '<hh8s8s8sH', sides), ('VERTEXES', '<hh', vertices),
               ('SEGS', '<H', []), ('SSECTORS', '<H', []), ('NODES', '<H', []),
               ('SECTORS', '<hh8s8sHHH', sectors), ('REJECT', '<H', []), ('BLOCKMAP', '<H', [])]
    return wad([('PNAMES', struct.pack('<I', 0)), ('TEXTURE1', struct.pack('<I', 0)),
                ('PLAYPAL', bytes(range(256)) * 3), ('FLOOR', bytes([30]) * 4096),
                ('CEIL', bytes([90]) * 4096), ('OUTFLOOR', bytes([70]) * 4096),
                ('UNUSED', bytes([50]) * 4096), ('E1M1', b'')]
               + [(label, b''.join(struct.pack(fmt, *r) for r in rows)) for label, fmt, rows in formats])


class ImportTests(unittest.TestCase):
    def test_opening_keeps_room_and_window_but_seals_door_and_outdoors(self):
        for reverse in (False, True):
            original = opening_fixture(reverse)
            vertices, lines, sides, sectors, things, report = opening_map(*original)
            self.assertEqual(report['retained_source_sectors'], [0, 3])
            self.assertEqual(report['window_sectors'], 1)
            self.assertEqual(report['sealed_boundaries'], 2)
            self.assertEqual(sectors, [original[3][0], original[3][3]])
            self.assertEqual(things, original[4][:2], 'no enemies or pickups from removed rooms')
            self.assertEqual(set(vertices), {(0, 0), (0, 128), (128, 128), (128, 0), (0, 144), (128, 144)})
            finishes = [line for line in lines if line[3] == 11]
            self.assertEqual(len(finishes), 1)
            door = finishes[0]
            self.assertEqual((vertices[door[0]], vertices[door[1]]), ((128, 128), (128, 0)))
            self.assertEqual((door[2] & 5, door[4], door[6]), (1, 0, NONE))
            self.assertEqual(sides[door[5]], (7, 3, b'-', b'-', b'DOOR', 0))
            caps = [line for line in lines if sides[line[5]][4] == b'SKY1']
            self.assertEqual(len(caps), 1)
            self.assertEqual((caps[0][2] & 5, caps[0][3], caps[0][6]), (1, 0, NONE))
            self.assertEqual(sector_at(vertices, lines, sides, len(sectors), 64, 64), 0)
            self.assertEqual(sector_at(vertices, lines, sides, len(sectors), 64, 136), 1)
            for point in ((136, 64), (192, 64), (64, 200), (-1, 64), (464, 64)):
                self.assertIsNone(sector_at(vertices, lines, sides, len(sectors), *point))
            self.assertEqual({v for line in lines for v in line[:2]}, set(range(len(vertices))))

    def test_opening_prunes_unreferenced_pictures_and_preserves_full_import(self):
        data = map_wad(opening_fixture())
        full, full_report = convert(data, texture_size=16)
        opening, report = convert(data, texture_size=16, opening_only=True)
        self.assertEqual(full, convert(data, texture_size=16, opening_only=False)[0])
        self.assertEqual((report['sectors'], report['objects'], report['sprites']), (2, 1, 5))
        self.assertLess(report['textures'], full_report['textures'])
        self.assertLess(report['sprites'], full_report['sprites'])
        self.assertLess(len(opening), len(full))
        # The four fixed HUD/weapon slots retain their ABI and exact contents.
        a, b = struct.unpack_from('<I', full, 48)[0], struct.unpack_from('<I', opening, 48)[0]
        self.assertEqual(full[a:a + 4 * 260], opening[b:b + 4 * 260])
        self.assertEqual(struct.unpack_from('<hhH', opening, 18), (64, 64, 0))
        self.assertEqual(report['scope'], 'opening-only')

    def test_opening_refuses_missing_or_ambiguous_first_door(self):
        parts = opening_fixture()
        vertices, lines, sides, sectors, things = parts
        no_door = [(*line[:3], 0, *line[4:]) for line in lines]
        with self.assertRaisesRegex(ValueError, 'exactly one closed first door'):
            opening_map(vertices, no_door, sides, sectors, things)
        ambiguous = [(*line[:3], 1, *line[4:]) if line[2] == 5 else line for line in lines]
        closed_window = list(sectors)
        closed_window[3] = (8, 8, *sectors[3][2:])
        with self.assertRaisesRegex(ValueError, 'exactly one closed first door'):
            opening_map(vertices, ambiguous, sides, closed_window, things)
        with self.assertRaisesRegex(ValueError, 'no player-one start'):
            opening_map(vertices, lines, sides, sectors, things[1:])
        with self.assertRaisesRegex(ValueError, 'outside the level'):
            opening_map(vertices, lines, sides, sectors, [(-64, -64, 0, 1, 7)])
        invalid = list(lines)
        invalid[0] = (65535, *invalid[0][1:])
        with self.assertRaisesRegex(ValueError, 'Invalid line references'):
            convert(map_wad((vertices, invalid, sides, sectors, things)), opening_only=True)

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
