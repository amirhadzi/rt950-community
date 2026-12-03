"""Render c4fm-vd2 JSONL voice units to a private 8 kHz WAV using the host codec."""
import argparse
import ctypes
import json
import math
from pathlib import Path
import struct
import sys
import wave

ROOT = Path(__file__).resolve().parents[2]


def validate(record):
    if not isinstance(record, dict) or record.get("protocol") != "c4fm-vd2" or record.get("crc_valid_fich") is not True:
        raise ValueError("Expected a C4FM V/D2 unit following CRC-valid FICH")
    bits = record.get("bits")
    if not isinstance(bits, str) or len(bits) != 49 or set(bits) - {"0", "1"}:
        raise ValueError("Voice unit must contain exactly 49 binary digits")
    for name, low, high in (("unit", 0, 4), ("frame_end_sample", 1, 2**53 - 1), ("corrected", 0, 27)):
        if type(record.get(name)) is not int or not low <= record[name] <= high:
            raise ValueError("Invalid " + name)
    if type(record.get("padding_ok")) is not bool:
        raise ValueError("Missing padding validity flag")
    return record


class Timeline:
    """Return gaps in 8 kHz PCM samples, allowing independent transmission starts."""
    def __init__(self):
        self.end = None
        self.unit = -1

    def missing_samples(self, end, unit):
        if self.end is None:
            self.end, self.unit = end, unit
            return unit * 160
        if end == self.end:
            if unit <= self.unit:
                raise ValueError("Duplicate or out-of-order voice unit")
            gap = (unit - self.unit - 1) * 480
        else:
            delta = end - self.end
            # Each end describes a complete 100 ms frame. Small differences
            # arise from the extractor's 2 ms block timestamps and phase
            # selection; larger overlaps or backwards times are not valid.
            if delta < 2400 - 96:
                raise ValueError("Non-monotonic or overlapping frame timestamp")
            frames = (delta + 1200) // 2400
            if abs(delta - frames * 2400) <= 96:
                delta = frames * 2400
            # A later PTT burst need not share the previous 100 ms grid.
            # Preserve its actual gap, including any fractional 20 ms unit.
            gap = delta + (unit - self.unit - 1) * 480
        gap = (gap + 1) // 3  # 24 kHz timestamps to nearest 8 kHz sample.
        if gap > 30 * 8000:
            raise ValueError("Gap exceeds 30 seconds; split the capture into sessions")
        self.end, self.unit = end, unit
        return gap

    def finish_samples(self):
        """Pad only the inferable remainder of the last five-unit frame."""
        if self.end is None:
            return 0
        gap = (4 - self.unit) * 160
        self.unit = 4
        return gap


class Codec:
    def __init__(self, library):
        self.lib = ctypes.CDLL(str(Path(library).resolve(strict=True)))
        self.lib.rt950_voice_abi.restype = ctypes.c_uint
        if self.lib.rt950_voice_abi() != 1:
            raise ValueError("Unsupported speech bridge ABI")
        self.lib.rt950_voice_state_bytes.restype = ctypes.c_size_t
        self.size = self.lib.rt950_voice_state_bytes()
        if not 1 <= self.size <= 65536:
            raise ValueError("Invalid codec state size")
        self.state = ctypes.create_string_buffer(self.size)
        self.lib.rt950_voice_reset.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
        self.lib.rt950_voice_reset.restype = ctypes.c_int
        self.lib.rt950_voice_decode.argtypes = [ctypes.c_void_p, ctypes.c_size_t,
            ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t,
            ctypes.POINTER(ctypes.c_float), ctypes.c_size_t]
        self.lib.rt950_voice_decode.restype = ctypes.c_int
        self.reset()

    def reset(self):
        if self.lib.rt950_voice_reset(self.state, self.size) != 0:
            raise RuntimeError("Codec state initialisation failed")

    def decode(self, bits):
        encoded = (ctypes.c_uint8 * 49)(*(int(b) for b in bits))
        output = (ctypes.c_float * 160)()
        result = self.lib.rt950_voice_decode(self.state, self.size, encoded, 49, output, 160)
        if result < 0:
            raise RuntimeError("Codec rejected a validated voice unit")
        return list(output), result


def render(records, codec, output, gain=2.0):
    if not math.isfinite(gain) or not 0 < gain <= 8:
        raise ValueError("Gain must be finite and greater than zero, up to eight")
    output = Path(output).resolve()
    try:
        relative = output.relative_to(ROOT)
    except ValueError:
        pass
    else:
        if not relative.parts or relative.parts[0] not in ("out", "private"):
            raise ValueError("Received audio inside the repository must be under out/ or private/")
    output.parent.mkdir(parents=True, exist_ok=True)
    stats = dict(complete=False, voice_units=0, concealed_units=0, corrected_triplets=0,
                 codec_flagged_units=0, nonfinite_units=0, limited_samples=0, samples=0,
                 gap_samples=0, partial_gap_samples=0)
    timeline = Timeline()
    # Exclusive creation prevents replacing a previous recording.
    with output.open("xb") as stream, wave.open(stream, "wb") as wav:
        wav.setparams((1, 2, 8000, 0, "NONE", "not compressed"))

        def silence_gap(samples):
            if samples:
                wav.writeframesraw(bytes(samples * 2))
                stats["samples"] += samples
                stats["gap_samples"] += samples
                # Keep the existing whole-unit counter integral. Exact gap
                # length and fractional-unit remainders are reported too.
                stats["concealed_units"] += samples // 160
                stats["partial_gap_samples"] += samples % 160
                codec.reset()

        for record in records:
            record = validate(record)
            silence_gap(timeline.missing_samples(record["frame_end_sample"], record["unit"]))
            if not record["padding_ok"]:
                pcm, result = [0.0] * 160, 0
                stats["concealed_units"] += 1
                codec.reset()
            else:
                pcm, result = codec.decode(record["bits"])
                if len(pcm) != 160:
                    raise RuntimeError("Codec returned the wrong sample count")
            if result:
                stats["codec_flagged_units"] += 1
            if result == 2 or not all(math.isfinite(x) for x in pcm):
                pcm = [0.0] * 160
                stats["nonfinite_units"] += 1
                codec.reset()
            values = []
            for value in pcm:
                scaled = round(value * gain)
                limited = min(30000, max(-30000, scaled))
                stats["limited_samples"] += limited != scaled
                values.append(limited)
            wav.writeframesraw(struct.pack("<160h", *values))
            stats["samples"] += 160
            stats["voice_units"] += 1
            stats["corrected_triplets"] += record["corrected"]
        silence_gap(timeline.finish_samples())
    stats["complete"] = True
    stats["seconds"] = stats["samples"] / 8000
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="Private JSONL from rt950-digital-replay c4fm-vd2")
    parser.add_argument("output", type=Path, help="New private output WAV")
    parser.add_argument("--library", type=Path, required=True, help="Host bridge built by build.py")
    parser.add_argument("--gain", type=float, default=2.0)
    args = parser.parse_args()
    with args.input.open(encoding="utf-8") as stream:
        stats = render((json.loads(line) for line in stream if line.strip()),
                       Codec(args.library), args.output, args.gain)
    print(json.dumps(stats, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError) as exc:
        print(str(exc), file=sys.stderr)
        sys.exit(2)
