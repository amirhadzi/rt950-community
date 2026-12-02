"""Verify and package a community or operator-profile RT-950 Pro image in Ubuntu."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from prepare import ROOT, UPSTREAM, prepare
from boot_asset import verify_boot_asset


def read_profile(path):
    if path is None:
        return "community", {}
    path = path.resolve()
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    if not isinstance(data, dict) or set(data) - {"name", "callsign", "boot_image", "palette", "repeaters", "backup"}:
        raise ValueError("Profile has unknown fields or is not an object")
    name = data.get("name")
    if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,39}", name) or name == "community":
        raise ValueError("Choose a profile name of 1–40 lowercase letters, numbers, underscores or hyphens; community is reserved")
    settings = {}
    for key, envkey in (("boot_image", "RT950_BOOT_IMAGE"), ("repeaters", "FERRITE_REPEATERS"), ("backup", "RT950_BACKUP")):
        if key in data:
            p = (path.parent / data[key]).resolve(strict=True)
            if not p.is_file():
                raise ValueError(f"Expected a file for {key}")
            settings[envkey] = str(p)
    if "callsign" in data:
        call = data["callsign"]
        if not isinstance(call, str) or not re.fullmatch(r"[A-Za-z0-9/-]{1,10}", call):
            raise ValueError("Invalid callsign")
        settings["RT950_CALLSIGN"] = call.upper()
    if "palette" in data:
        if data["palette"] not in ("default", "hacker"):
            raise ValueError("Unknown palette")
        if data["palette"] == "hacker":
            settings["RT950_PALETTE"] = "hacker"
    return name, settings


def verify_build(args):
    import fcntl
    name, settings = read_profile(args.profile)
    source = prepare(args.upstream)
    env = os.environ.copy()
    for key in ("RT950_CALLSIGN", "RT950_BOOT_IMAGE", "RT950_PALETTE", "RT950_BACKUP", "FERRITE_REPEATERS", "CARGO_TARGET_DIR"):
        env.pop(key, None)
    env.update(settings)
    env["FERRITE_FEATURES"] = "hacker"
    out = ROOT / "out" / name / args.kind
    out.mkdir(parents=True, exist_ok=True)
    with (source / ".git" / "rt950-build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with (out / "verification.log").open("w", encoding="utf-8") as log:
            def run(*command):
                print("$", " ".join(map(str, command)), file=log, flush=True)
                results = []
                with subprocess.Popen(command, cwd=source, env=env, stdout=subprocess.PIPE,
                                      stderr=subprocess.STDOUT, text=True, errors="replace") as proc:
                    for line in proc.stdout:
                        print(line, end="", flush=True)
                        log.write(line)
                        match = re.search(r"^test result: ok\. (\d+) passed", line)
                        if match:
                            results.append(int(match.group(1)))
                    if proc.wait():
                        raise subprocess.CalledProcessError(proc.returncode, command)
                if command[:2] == ("cargo", "test") and (not results or not all(results)):
                    raise RuntimeError(f"No passing tests in one or more selected suites: {command}")
            run("cargo", "test", "--locked", "-p", "upocsag", "-p", "uflex", "--test", "codec")
            for selector in ("pagerrx::", "decoders::tests::flex_", "psk31::", "rtty::"):
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "hf-digital,bench", "--lib", selector)
            for selector in ("screens::cov::hf::", "pager"):
                run("cargo", "test", "--locked", "-p", "ferrite-app", "--features", "hacker,bench", "--lib", selector)
            run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "hf-digital", "--test", "decoder_blocks", "vhf_")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", "hacker,bench", "--test", "journeys_ui", "vhf_uhf_digital")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", "hacker,bench", "--test", "journeys", "pager")
            run("cargo", "test", "--locked", "-p", "ferrite-store", "--test", "operator_profile")
            run("cargo", "test", "--locked", "-p", "ferrite-ui", "--features", "std", "--lib", "boot::tests")
            run("cargo", "test", "--locked", "-p", "ferrite-ui", "--features", "std", "--lib", "logo::tests")
            upstream_names = {"rx": "ferrite", "tx": "ferrite-tx", "tx-bench": "ferrite-txbench"}
            run("bash", "tools/mkbtf.sh", *([] if args.kind == "rx" else [args.kind]))
            built = source / "target" / (upstream_names[args.kind] + ".ffw")
            backup = ["--backup", settings["RT950_BACKUP"]] if "RT950_BACKUP" in settings else []
            run(sys.executable, "tools/flash.py", "--dry-run", "-", str(built), "--dev-unsigned", *backup)
            sys.path.insert(0, str(source / "tools"))
            import btf
            import ffw
            _, entries, _ = ffw.check(str(built), dev_unsigned=True)
            image, _ = btf.unpack(entries["firmware.btf"])
            if "FERRITE_REPEATERS" in settings:
                record = Path(settings["FERRITE_REPEATERS"]).read_bytes()
                rows = record[4:]
                if record[:4] != b"RPT1" or len(rows) % 26 or (rows and image.count(rows) != 1):
                    raise ValueError("Repeater data failed the packaged image check")
                print(f"Verified {len(rows) // 26} repeater records", file=log)
            if "RT950_BOOT_IMAGE" in settings:
                original = Path(settings["RT950_BOOT_IMAGE"]).read_bytes()
                verify_boot_asset(image, original)
                print(f"Verified all {len(original)} original boot picture bytes", file=log)
            final = out / f"rt950-{name}-{args.kind}-unsigned.ffw"
            with tempfile.NamedTemporaryFile(dir=out, delete=False) as stage:
                with built.open("rb") as src:
                    shutil.copyfileobj(src, stage)
            Path(stage.name).replace(final)
            checksum = hashlib.sha256(final.read_bytes()).hexdigest()
            print(f"{checksum}  {final.name}", file=log)
            print(f"{checksum}  {final}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kind", choices=("rx", "tx", "tx-bench"), default="tx-bench")
    parser.add_argument("--profile", type=Path)
    parser.add_argument("--upstream", default=os.environ.get("RT950_UPSTREAM", UPSTREAM))
    if sys.platform != "linux":
        parser.exit(2, "Run this build tool in Ubuntu or Ubuntu under WSL.\n")
    verify_build(parser.parse_args())
