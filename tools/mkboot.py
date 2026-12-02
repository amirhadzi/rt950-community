"""Convert an operator-owned 240x320 PNG into the radio's packed RGB565 boot picture."""

import argparse
from pathlib import Path
from struct import pack


def encode(image):
    if image.size != (240, 320):
        raise ValueError("the PNG must be exactly 240 by 320 pixels")
    from PIL import Image
    rgb = image.convert("RGBA")
    canvas = Image.new("RGB", rgb.size, (0, 0, 0))
    canvas.paste(rgb, mask=rgb.getchannel("A"))
    # The bottom 26 rows are reserved for the firmware version and self-test/status.
    canvas.paste((0, 0, 0), (0, 294, 240, 320))
    indexed = canvas.quantize(colors=16, dither=Image.Dither.NONE)
    pixels = bytearray(indexed.tobytes())
    colors = indexed.getpalette()[:48]
    palette = [(r >> 3) << 11 | (g >> 2) << 5 | b >> 3 for r, g, b in zip(colors[::3], colors[1::3], colors[2::3])]
    palette.extend([0] * (16 - len(palette)))
    ground = pixels[-1]
    palette[0], palette[ground] = palette[ground], palette[0]
    if ground:
        pixels = pixels.translate(bytes(ground if i == 0 else 0 if i == ground else i for i in range(256)))
    out = bytearray(pack("<16H", *palette))
    start = 0
    while start < len(pixels):
        stop = start + 1
        color = pixels[start]
        while stop < len(pixels) and pixels[stop] == color and stop - start < 271:
            stop += 1
        length = stop - start
        if length < 16:
            out.append(length << 4 | color)
        else:
            out.extend((color, length - 16))
        start = stop
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="operator-owned PNG")
    parser.add_argument("output", type=Path, help="private .idx output")
    args = parser.parse_args()
    from PIL import Image
    with Image.open(args.source) as image:
        if image.format != "PNG":
            parser.error("source must be a PNG")
        try:
            data = encode(image)
        except ValueError as exc:
            parser.error(str(exc))
    with args.output.open("xb") as dest:
        dest.write(data)


if __name__ == "__main__":
    main()
