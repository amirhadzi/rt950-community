"""Convert an operator-owned Doom WAD's E1M1 to a small, private radio asset pack.

This is an original format converter, not Doom engine source. No game data is
distributed by this project. Keep its output in private/, outside version control.
"""
import argparse
import hashlib
import math
from pathlib import Path
import struct

MAGIC = b"R95A"
MAX_BYTES = 180_000
MAX_THINGS = 192
NONE = 65535


def name(raw):
    return raw.split(b"\0", 1)[0].decode("ascii").upper()


class Wad:
    def __init__(self, data):
        self.data = data
        if len(data) < 12:
            raise ValueError("Truncated WAD header")
        magic, n, off = struct.unpack_from("<4sII", data)
        if magic not in (b"IWAD", b"PWAD") or n > 100_000 or off + n * 16 > len(data):
            raise ValueError("Invalid WAD directory")
        self.entries = []
        self.by_name = {}
        for i in range(n):
            at, size, raw = struct.unpack_from("<II8s", data, off + i * 16)
            if at + size > len(data):
                raise ValueError("WAD lump extends past file")
            label = name(raw)
            self.entries.append((label, data[at:at + size]))
            self.by_name[label] = data[at:at + size]

    def get(self, label):
        try:
            return self.by_name[label]
        except KeyError as exc:
            raise ValueError(f"Missing WAD lump: {label}") from exc

    def map(self, label):
        for i, (key, _) in enumerate(self.entries):
            if key == label:
                return dict(self.entries[i + 1:i + 11])
        raise ValueError(f"Missing level {label}")


def records(data, fmt):
    size = struct.calcsize(fmt)
    if len(data) % size:
        raise ValueError("Truncated map record")
    return list(struct.iter_unpack(fmt, data))


def patch(data):
    if len(data) < 8:
        raise ValueError("Truncated patch")
    w, h, _, _ = struct.unpack_from("<HHhh", data)
    if not 0 < w <= 2048 or not 0 < h <= 2048 or 8 + 4 * w > len(data):
        raise ValueError("Invalid patch dimensions")
    pixels = bytearray([255]) * (w * h)
    for x in range(w):
        pos = struct.unpack_from("<I", data, 8 + 4 * x)[0]
        for _ in range(h + 1):
            if pos >= len(data):
                raise ValueError("Invalid patch column")
            top = data[pos]
            if top == 255:
                break
            if pos + 4 > len(data):
                raise ValueError("Truncated patch post")
            count = data[pos + 1]
            if pos + 4 + count > len(data) or top + count > h:
                raise ValueError("Patch post outside image")
            for y in range(count):
                # 255 is reserved for transparent pixels in the compact pack.
                p = data[pos + 3 + y]
                pixels[(top + y) * w + x] = 254 if p == 255 else p
            pos += count + 4
        else:
            raise ValueError("Unterminated patch column")
    return w, h, pixels


def thumbnail(w, h, pixels, size=32):
    return bytes(pixels[min(h - 1, y * h // size) * w + min(w - 1, x * w // size)]
                 for y in range(size) for x in range(size))


def textures(wad, size=32):
    pn = wad.get("PNAMES")
    count = struct.unpack_from("<I", pn)[0]
    if count > 4096 or 4 + count * 8 > len(pn):
        raise ValueError("Invalid patch-name table")
    names = [name(pn[4 + i * 8:12 + i * 8]) for i in range(count)]
    table = {}
    for lump in ("TEXTURE1", "TEXTURE2"):
        if lump not in wad.by_name:
            continue
        raw = wad.get(lump)
        n = struct.unpack_from("<I", raw)[0]
        if n > 4096 or 4 + n * 4 > len(raw):
            raise ValueError("Invalid texture table")
        for i in range(n):
            at = struct.unpack_from("<I", raw, 4 + 4 * i)[0]
            if at + 22 > len(raw):
                raise ValueError("Truncated texture definition")
            label, _, w, h, _, np = struct.unpack_from("<8sIHHIH", raw, at)
            if not 0 < w <= 2048 or not 0 < h <= 2048 or np > 512 or at + 22 + np * 10 > len(raw):
                raise ValueError("Invalid texture dimensions")
            pieces = [struct.unpack_from("<hhHHH", raw, at + 22 + k * 10) for k in range(np)]
            table[name(label)] = (w, h, pieces)

    def load(label):
        if label.startswith("FLAT:"):
            pixels = wad.get(label[5:])
            if len(pixels) != 4096:
                raise ValueError("Invalid flat texture")
            return 64, 64, thumbnail(64, 64, pixels, size)
        if label not in table:
            return 64, 64, bytes([96]) * (size * size)
        w, h, pieces = table[label]
        pixels = bytearray([96]) * (w * h)
        for ox, oy, idx, _, _ in pieces:
            if idx >= len(names):
                raise ValueError("Texture patch index outside PNAMES")
            pw, ph, px = patch(wad.get(names[idx]))
            for y in range(max(0, oy), min(h, oy + ph)):
                for x in range(max(0, ox), min(w, ox + pw)):
                    c = px[(y - oy) * pw + x - ox]
                    if c != 255:
                        pixels[y * w + x] = c
        return w, h, thumbnail(w, h, pixels, size)
    return load


# Only original sprite *names* and format identifiers are present in public code.
SPRITES = {3004: "POSSA1", 9: "SPOSA1", 3001: "TROOA1", 3002: "SARGA1",
           58: "SARGA1", 2001: "SHOTA0", 2007: "CLIPA0", 2048: "AMMOA0",
           2008: "SHELA0", 2049: "SBOXA0", 2011: "STIMA0", 2012: "MEDIA0",
           2014: "BON1A0", 2015: "BON2A0", 2018: "ARM1A0", 2019: "ARM2A0",
           5: "BKEYA0", 6: "YKEYA0", 13: "RKEYA0", 2028: "COLUA0", 2035: "BAR1A0"}
ENEMIES = {3004: 20, 9: 30, 3001: 60, 3002: 100, 58: 100}


def sector_at(vertices, lines, sides, count, x, y):
    """Even/odd crossings of each sector's boundary, including disconnected parts."""
    inside = [False] * count
    for a, b, _, _, _, front, back in lines:
        ax, ay = vertices[a]
        bx, by = vertices[b]
        if (ay > y) != (by > y) and x < ax + (y - ay) * (bx - ax) / (by - ay):
            inside[sides[front][5]] ^= True
            if back != NONE:
                inside[sides[back][5]] ^= True
    return next((i for i, yes in enumerate(inside) if yes), None)


def opening_map(vertices, lines, sides, sectors, things, keep_windows=True):
    """Cut the starting area at its sole closed manual door, keeping it sealed.

    This deliberately refuses ambiguous maps. Nearby raised decorations stay in
    the room, but the graph never crosses blocking lines or closed passages.
    Window recesses may remain; their outer edges become solid sky backdrops,
    rather than retaining or opening the much larger outdoor area.
    """
    start = next((t for t in things if t[3] == 1), None)
    if start is None:
        raise ValueError("Level has no player-one start")
    origin = sector_at(vertices, lines, sides, len(sectors), *start[:2])
    if origin is None:
        raise ValueError("Player start is outside the level")
    neighbours = [[] for _ in sectors]
    for i, line in enumerate(lines):
        if line[6] != NONE:
            a, b = sides[line[5]][5], sides[line[6]][5]
            if a != b:
                neighbours[a].append((b, i))
                neighbours[b].append((a, i))
    core, queue = {origin}, [origin]
    for a in queue:
        for b, i in neighbours[a]:
            clearance = min(sectors[a][1], sectors[b][1]) - max(sectors[a][0], sectors[b][0])
            if b not in core and not lines[i][2] & 1 and clearance >= 56:
                core.add(b)
                queue.append(b)
    manual_doors = {1, 26, 27, 28, 31, 32, 33, 34, 117, 118}
    doors = {i for a in core for b, i in neighbours[a]
             if b not in core and lines[i][3] in manual_doors
             and sectors[b][1] - sectors[b][0] < 56}
    if len(doors) != 1:
        raise ValueError("Opening-only import requires exactly one closed first door")
    finish = next(iter(doors))
    sky = {i for i, s in enumerate(sectors) if name(s[3]) == "F_SKY1"}
    windows = {b for a in core for b, i in neighbours[a]
               if b not in core and b not in sky and lines[i][2] & 1
               and any(c in sky for c, _ in neighbours[b])} if keep_windows else set()
    keep = core | windows
    kept_sectors = sorted(keep)
    sector_ids = {old: new for new, old in enumerate(kept_sectors)}
    new_lines, new_sides, sealed = [], [], 0
    for i, line in enumerate(lines):
        a, b, flags, special, tag, front, back = line
        fs = sides[front]
        bs = sides[back] if back != NONE else None
        front_kept, back_kept = fs[5] in keep, bs is not None and bs[5] in keep
        if not front_kept and not back_kept:
            continue
        # Put the retained side in front, preserving its texture direction.
        if not front_kept:
            a, b, fs, bs = b, a, bs, fs
        if bs is not None and bs[5] not in keep:
            # The first door stays visually shut and becomes the finish switch.
            # Other cuts are physical walls; a removed exterior is a sky backdrop.
            texture = (b"SKY1" if bs[5] in sky else
                       next((t for t in (fs[4], fs[2], fs[3]) if name(t) != "-"), b"SKY1"))
            fs = (fs[0], fs[1], b"-", b"-", texture, fs[5])
            bs = None
            flags = (flags | 1) & ~4
            special, tag = (11 if i == finish else 0), 0
            sealed += 1
        elif bs is None:
            flags |= 1
        front = len(new_sides)
        new_sides.append((*fs[:5], sector_ids[fs[5]]))
        back = NONE
        if bs is not None:
            back = len(new_sides)
            new_sides.append((*bs[:5], sector_ids[bs[5]]))
        new_lines.append((a, b, flags, special, tag, front, back))
    used_vertices = sorted({v for line in new_lines for v in line[:2]})
    vertex_ids = {old: new for new, old in enumerate(used_vertices)}
    new_lines = [(vertex_ids[a], vertex_ids[b], *rest) for a, b, *rest in new_lines]
    new_things = [t for t in things
                  if sector_at(vertices, lines, sides, len(sectors), *t[:2]) in keep]
    report = {"scope": "opening-only", "finish_source_line": finish,
              "retained_source_sectors": kept_sectors, "window_sectors": len(windows),
              "sealed_boundaries": sealed}
    return ([vertices[i] for i in used_vertices], new_lines, new_sides,
            [sectors[i] for i in kept_sectors], new_things, report)


def convert(data, label="E1M1", texture_size=32, sprite_size=None, opening_only=False):
    if texture_size not in (16, 32):
        raise ValueError("Texture size must be 16 or 32")
    sprite_size = texture_size if sprite_size is None else sprite_size
    if sprite_size not in (16, 32):
        raise ValueError("Sprite size must be 16 or 32")
    wad = Wad(data)
    m = wad.map(label)
    vertices = records(m["VERTEXES"], "<hh")
    lines = records(m["LINEDEFS"], "<7H")
    sides = records(m["SIDEDEFS"], "<hh8s8s8sH")
    sectors = records(m["SECTORS"], "<hh8s8sHHH")
    things = records(m["THINGS"], "<hhHHH")
    if not (1 <= len(vertices) <= 2048 and 1 <= len(lines) <= 2048 and 1 <= len(sectors) <= 256):
        raise ValueError("Level exceeds compact renderer limits")
    for a, b, _, _, _, front, back in lines:
        if max(a, b) >= len(vertices) or front >= len(sides) or (back != NONE and back >= len(sides)):
            raise ValueError("Invalid line references")
        if sides[front][5] >= len(sectors) or (back != NONE and sides[back][5] >= len(sectors)):
            raise ValueError("Invalid sector reference")
    scope = {}
    if opening_only:
        vertices, lines, sides, sectors, things, scope = opening_map(vertices, lines, sides, sectors, things)
    tex_names = ["-"]
    def tex(raw):
        label = name(raw)
        if label not in tex_names:
            tex_names.append(label)
        if len(tex_names) > 64:
            raise ValueError("More than 64 wall textures")
        return tex_names.index(label)
    walls = bytearray()
    for a, b, flags, special, tag, front, back in lines:
        fs = sides[front]
        bs = sides[back] if back != NONE else (0, 0, b"-", b"-", b"-", NONE)
        ax, ay = vertices[a]
        bx, by = vertices[b]
        length = min(65535, round(math.hypot(bx - ax, by - ay)))
        walls.extend(struct.pack("<4H6B3H4h2H", a, b, fs[5], bs[5],
                                 tex(fs[4]), tex(fs[3]), tex(fs[2]), tex(bs[4]), tex(bs[3]), tex(bs[2]),
                                 flags, special, tag, fs[0], fs[1], bs[0], bs[1], length, 0))
    start = next((t for t in things if t[3] == 1), None)
    if start is None:
        raise ValueError("Level has no player-one start")

    def membership(x, y):
        found = sector_at(vertices, lines, sides, len(sectors), x, y)
        return 0 if found is None else found

    sprite_names = ["PISGA0", "PISGB0", "STFST00", "SHTGA0"]
    objects = bytearray()
    for x, y, angle, kind, flags in things:
        if kind not in SPRITES or not (flags & 2) or flags & 16:
            continue  # normal difficulty, single-player
        sprite = SPRITES[kind]
        if sprite not in sprite_names:
            sprite_names.append(sprite)
        # thing record: x y type sector sprite initial hp
        objects.extend(struct.pack("<hhHHBB", x, y, kind, membership(x, y), sprite_names.index(sprite), ENEMIES.get(kind, 0)))
    if len(objects) // 10 > MAX_THINGS:
        raise ValueError("Too many active objects")

    palette = wad.get("PLAYPAL")
    if len(palette) < 768:
        raise ValueError("Truncated PLAYPAL")
    pal = bytearray()
    for r, g, b in zip(palette[0:768:3], palette[1:768:3], palette[2:768:3]):
        pal.extend(struct.pack("<H", ((r & 248) << 8) | ((g & 252) << 3) | (b >> 3)))
    vertex_data = b"".join(struct.pack("<hh", *v) for v in vertices)
    sector_data = b"".join(struct.pack("<hhBBHBBH", s[0], s[1], min(255, s[4]),
        (s[5] & 127) | (128 if name(s[3]) == "F_SKY1" else 0), s[6],
        tex(b"FLAT:" + s[2].split(b"\0", 1)[0]),
        tex(b"SKY1" if name(s[3]) == "F_SKY1" else b"FLAT:" + s[3].split(b"\0", 1)[0]), 0) for s in sectors)
    load_texture = textures(wad, texture_size)
    texture_data = bytearray()
    for t in tex_names:
        w, h, px = load_texture(t)
        texture_data.extend(struct.pack("<HH", w, h) + px)
    sprite_data = bytearray()
    for s in sprite_names:
        if s in wad.by_name:
            w, h, px = patch(wad.get(s))
            sprite_data.extend(struct.pack("<HH", w, h) + thumbnail(w, h, px, sprite_size))
        else:
            sprite_data.extend(struct.pack("<HH", 32, 48) + bytes([255]) * (sprite_size * sprite_size))
    sections = [vertex_data, walls, sector_data, objects, texture_data, sprite_data, pal]
    offsets, at = [], 64
    for section in sections:
        offsets.append(at)
        at += len(section)
    # Zero retains the original format's sprite size following the textures.
    sprite_field = 0 if sprite_size == texture_size else sprite_size
    head = struct.pack("<4s7HhhHHH7IHH4x", MAGIC, 1, len(vertices), len(lines), len(sectors),
                       len(objects) // 10, len(tex_names), len(sprite_names),
                       start[0], start[1], start[2], membership(start[0], start[1]), 1, *offsets, texture_size, sprite_field)
    assert len(head) == 64 and len(walls) == len(lines) * 32
    result = head + b"".join(sections)
    if len(result) > MAX_BYTES:
        raise ValueError(f"Pack {len(result)} bytes exceeds {MAX_BYTES}-byte limit")
    return result, {"level": label, **scope, "vertices": len(vertices), "walls": len(lines), "sectors": len(sectors),
                    "objects": len(objects) // 10, "textures": len(tex_names), "sprites": len(sprite_names),
                    "bytes": len(result), "texture_size": texture_size, "sprite_size": sprite_size,
                    "source_sha256": hashlib.sha256(data).hexdigest(),
                    "pack_sha256": hashlib.sha256(result).hexdigest()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wad", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--texture-size", type=int, choices=(16, 32), default=32)
    parser.add_argument("--sprite-size", type=int, choices=(16, 32), help="Sprite detail; defaults to texture size")
    parser.add_argument("--opening-only", action="store_true", help="Keep the starting area; the first closed door becomes the finish")
    args = parser.parse_args()
    pack, report = convert(args.wad.read_bytes(), texture_size=args.texture_size, sprite_size=args.sprite_size, opening_only=args.opening_only)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(pack)
    print("Private asset pack; do not commit or redistribute converted game assets.")
    print(report)
