"""Generate this project's original, non-Doom two-room game test fixture."""
from pathlib import Path
import struct


def fixture():
    vertices = [(0, 0), (0, 128), (128, 128), (128, 0), (144, 128), (144, 0), (320, 128), (320, 0)]
    # Clockwise walls have their front sector on the right.
    lines = [(0, 1, 0, 65535, 0), (1, 2, 0, 65535, 0), (2, 3, 0, 1, 1),
             (3, 0, 0, 65535, 0), (2, 4, 1, 65535, 0), (4, 5, 1, 2, 1),
             (5, 3, 1, 65535, 0), (4, 6, 2, 65535, 0), (6, 7, 2, 65535, 11), (7, 5, 2, 65535, 0)]
    walls = bytearray()
    for a, b, front, back, special in lines:
        ax, ay = vertices[a]; bx, by = vertices[b]
        length = int(((bx - ax) ** 2 + (by - ay) ** 2) ** 0.5)
        walls.extend(struct.pack('<4H6B3H4h2H', a, b, front, back,
            1 if back == 65535 else 0, 1, 1, 0, 1, 1, 0, special, 0, 0, 0, 0, 0, length, 0))
    sectors = b''.join(struct.pack('<hhBBHBBH', 0, ceiling, 224, 0, 0, 0, 0, 0) for ceiling in (128, 0, 128))
    things = b''.join(struct.pack('<hhHHBB', *t) for t in [(208, 64, 3004, 2, 4, 20), (160, 64, 2001, 2, 5, 0), (184, 64, 2011, 2, 5, 0)])
    textures = bytearray()
    for t in range(2):
        pixels = bytes(70 if x % 8 == 0 or y % 8 == 0 else 110 + t * 35 for y in range(32) for x in range(32))
        textures.extend(struct.pack('<HH', 64, 64) + pixels)
    sprites = bytearray()
    for t in range(6):
        pixels = bytes(255 if (x - 16) ** 2 + (y - 16) ** 2 > 220 else 60 + t * 30 for y in range(32) for x in range(32))
        sprites.extend(struct.pack('<HH', 32, 48) + pixels)
    palette = b''.join(struct.pack('<H', ((i >> 3) << 11) | ((i >> 2) << 5) | (i >> 3)) for i in range(256))
    sections = [b''.join(struct.pack('<hh', *v) for v in vertices), walls, sectors, things, textures, sprites, palette]
    offsets, at = [], 64
    for section in sections:
        offsets.append(at); at += len(section)
    header = struct.pack('<4s7HhhHHH7IH6x', b'R95A', 1, len(vertices), len(lines), 3, 3, 2, 6, 64, 64, 0, 0, 0, *offsets, 32)
    return header + b''.join(sections)


if __name__ == '__main__':
    destination = Path(__file__).resolve().parents[1] / 'overlay/crates/ferrite-app/src/doom/demo.r95'
    destination.write_bytes(fixture())
    print(f'Original test level: {destination.stat().st_size} bytes')
