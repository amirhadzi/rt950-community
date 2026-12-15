"""Compare direct and soft ACARS reception using a prepared community checkout.

Run python3 tools/acars_replay.py --source PATH_FROM_PREPARE with the pinned
rustup toolchain installed. Sources are copied to a temporary host build.
The comparison switches off only soft recovery, keeping the same timing,
filters, encoder, ADC samples and log. No radio or recorded traffic required.
"""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path, help="Output directory of tools/prepare.py")
    parser.add_argument("--first", type=int, default=8501)
    parser.add_argument("--count", type=int, default=128, help="Seeds per profile")
    args = parser.parse_args()
    if args.first <= 0 or args.count <= 0 or args.first + args.count >= 2**32:
        parser.error("Choose positive 32-bit seeds")
    core = args.source / "crates/ferrite-core/src"
    rx = (core / "acars_recovery.rs").read_text(encoding="utf-8")
    gate = 'const SOFT_RX: bool = !cfg!(all(target_os = "none", feature = "bench"));'
    if rx.count(gate) != 1:
        raise RuntimeError("Unexpected ACARS recovery gate")
    if "pub const RATE_HZ: u32 = 24_000;" not in (core / "decoders.rs").read_text(encoding="utf-8"):
        raise RuntimeError("Unexpected decoder sample rate")
    # Compile just the ADC path so the host test needs no transmitter dependencies.
    audio = (core / "audio.rs").read_text(encoding="utf-8")
    adc = audio[audio.index("pub const ADC_HZ:"):audio.index("/// A signed sample as a 12-bit DAC code")]
    with tempfile.TemporaryDirectory(prefix="acars-replay-") as folder:
        tmp = Path(folder)
        shutil.copyfile(Path(__file__).with_name("acars_streams.rs"), tmp / "main.rs")
        shutil.copyfile(args.source / "digimodes/udsp/src/trig.rs", tmp / "trig.rs")
        shutil.copyfile(core / "acars.rs", tmp / "acars.rs")
        (tmp / "frontend.rs").write_text("use crate::HZ as RATE_HZ;\n" + adc, encoding="utf-8")
        (tmp / "soft.rs").write_text(rx, encoding="utf-8")
        (tmp / "direct.rs").write_text(rx.replace(gate, "const SOFT_RX: bool = false;"), encoding="utf-8")
        exe = tmp / ("streams.exe" if os.name == "nt" else "streams")
        print("Receiver SHA-256", hashlib.sha256(rx.encode()).hexdigest(), flush=True)
        subprocess.run(["rustc", "+nightly-2026-10-01", "--edition=2024", "-O", "main.rs", "-o", exe],
                       check=True, cwd=tmp)
        subprocess.run([exe, str(args.first), str(args.count)], check=True, cwd=tmp)


if __name__ == "__main__":
    main()
