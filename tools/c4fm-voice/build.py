"""Build the optional host speech bridge. Requires a C compiler; no downloads."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def build(output, compiler="cc"):
    if sys.platform not in ("linux", "darwin"):
        raise ValueError("Build this host bridge in Linux/WSL or macOS")
    output = Path(output).resolve()
    output.mkdir(parents=True, exist_ok=True)
    third = HERE / "third_party" / "mbelib"
    sources = [HERE / "voice_bridge.c"] + [third / name for name in
               ("mbelib.c", "ambe3600x2450.c", "ecc.c")]
    library = output / ("librt950-voice.dylib" if sys.platform == "darwin" else "librt950-voice.so")
    command = [compiler, "-std=gnu11", "-O2", "-fPIC", "-fvisibility=hidden",
               "-ffunction-sections", "-fdata-sections", "-I" + str(third)]
    command += (["-dynamiclib", "-Wl,-dead_strip"] if sys.platform == "darwin"
                else ["-shared", "-Wl,--gc-sections"])
    command += [str(p) for p in sources] + ["-lm", "-o", str(library)]
    subprocess.run(command, check=True)
    inputs = sources + sorted(third.glob("*.h")) + [third / "COPYRIGHT"]
    manifest = dict(codec="original mbelib AMBE2450", abi=1,
                    upstream_commit="9a04ed5c78176a9965f3d43f7aa1b1f5330e771f",
                    command=command, sources={str(p.relative_to(HERE)): hashlib.sha256(p.read_bytes()).hexdigest()
                                               for p in inputs},
                    library_sha256=hashlib.sha256(library.read_bytes()).hexdigest())
    (output / "build.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return library


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "out" / "c4fm-voice")
    parser.add_argument("--cc", default="cc")
    args = parser.parse_args()
    print(build(args.output, args.cc))
