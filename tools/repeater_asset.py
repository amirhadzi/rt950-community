"""Independently reconstruct packed repeater rows from the packaged MCU image."""
import struct

WIDTHS = (4, 4, 4, 4, 2, 4, 4)
HEADER = 24
ROW_SIZE = sum(WIDTHS)


def unpack(image, start=0):
    if image[start:start + 4] != b"RPD1":
        raise ValueError("Invalid repeater marker")
    count, mode, reserved, *offsets = struct.unpack_from("<HBB8H", image, start + 4)
    if count > 1024 or reserved:
        raise ValueError("Invalid repeater header")
    if mode == 0:
        end = start + HEADER + count * ROW_SIZE
        if any(offsets) or end > len(image):
            raise ValueError("Invalid raw repeater table")
        return image[start + HEADER:end], end
    if mode != 1 or not count or offsets[0] != HEADER:
        raise ValueError("Invalid repeater encoding")
    end = start + offsets[-1] + count * len(WIDTHS)
    if end > len(image):
        raise ValueError("Truncated repeater indices")
    counts = []
    for a, b, width in zip(offsets, offsets[1:], WIDTHS):
        if b <= a or b > offsets[-1] or (b - a) % width or (b - a) // width > 256:
            raise ValueError("Invalid repeater dictionary")
        counts.append((b - a) // width)
    rows = bytearray()
    for row in range(count):
        for column, width in enumerate(WIDTHS):
            index = image[start + offsets[-1] + row * len(WIDTHS) + column]
            if index >= counts[column]:
                raise ValueError("Repeater index outside dictionary")
            a = start + offsets[column] + width * index
            rows.extend(image[a:a + width])
    return bytes(rows), end


def verify_repeater_asset(image, expected):
    """Require one exact reconstruction, preserving all row bytes and their order."""
    if len(expected) % ROW_SIZE or len(expected) > 1024 * ROW_SIZE:
        raise ValueError("Invalid original repeater rows")
    search_from = matches = 0
    while (start := image.find(b"RPD1", search_from)) >= 0:
        try:
            rows, _ = unpack(image, start)
            matches += rows == expected
        except (ValueError, struct.error):
            pass
        search_from = start + 1
    if matches != 1:
        raise ValueError("Repeater data missing, duplicated or different in packaged image")
