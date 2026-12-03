"""Verify a packaged boot picture independently of its Rust encoder and renderer."""

import struct


def _unpack(image, start, expected_size):
    raw_size, packed_size, mode = struct.unpack_from("<IIB", image, start + 40)
    body = image[start + 49:start + 49 + packed_size]
    if raw_size != expected_size - 32 or len(body) != packed_size:
        raise ValueError("Invalid boot picture bounds")
    palette = image[start:start + 32]
    if mode == 0 and packed_size == raw_size:
        return palette + body
    if mode != 1 or packed_size < 288:
        raise ValueError("Invalid boot picture encoding")

    counts = struct.unpack_from("<16H", body)
    symbols = body[32:288]
    if sum(counts) != len(symbols) or len(set(symbols)) != len(symbols):
        raise ValueError("Invalid boot picture codebook")
    dictionary = {}
    first = offset = 0
    for width, count in enumerate(counts, 1):
        if first + count > 1 << width:
            raise ValueError("Oversubscribed boot picture codebook")
        for i in range(count):
            dictionary[(1 << width) | (first + i)] = symbols[offset + i]
        first = (first + count) << 1
        offset += count
    if first != 1 << 17:
        raise ValueError("Incomplete boot picture codebook")
    output = bytearray(palette)
    prefix = 1
    for offset, byte in enumerate(body[288:], 289):
        for shift in range(7, -1, -1):
            prefix = (prefix << 1) | ((byte >> shift) & 1)
            if prefix in dictionary:
                output.append(dictionary[prefix])
                prefix = 1
                if len(output) == expected_size:
                    if offset != packed_size or byte & ((1 << shift) - 1):
                        raise ValueError("Unexpected trailing boot picture data")
                    return bytes(output)
    raise ValueError("Truncated boot picture")


def verify_boot_asset(image, expected):
    """Find the profile asset in the MCU image and compare every original byte."""
    signature = expected[:32] + b"RT95IDX1"
    search_from = 0
    while (start := image.find(signature, search_from)) >= 0:
        try:
            if _unpack(image, start, len(expected)) == expected:
                return
        except (ValueError, struct.error):
            pass
        search_from = start + 1
    raise ValueError("Custom boot art missing or different in the verified image")
