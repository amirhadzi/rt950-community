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

from prepare import REVISION, ROOT, UPSTREAM, prepare
from boot_asset import verify_boot_asset
from repeater_asset import verify_repeater_asset


def read_profile(path):
    if path is None:
        return "community", {}
    path = path.resolve()
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    if not isinstance(data, dict) or set(data) - {"name", "callsign", "boot_image", "palette", "repeaters", "backup", "game_level"}:
        raise ValueError("Profile has unknown fields or is not an object")
    name = data.get("name")
    if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,39}", name) or name == "community":
        raise ValueError("Choose a profile name of 1–40 lowercase letters, numbers, underscores or hyphens; community is reserved")
    settings = {}
    for key, envkey in (("boot_image", "RT950_BOOT_IMAGE"), ("repeaters", "FERRITE_REPEATERS"), ("backup", "RT950_BACKUP"), ("game_level", "RT950_DOOM_LEVEL")):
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


def clock_suffix(clock_mhz):
    if clock_mhz not in (120, 144):
        raise ValueError("Supported build clocks are 120 and experimental 144 MHz")
    return "" if clock_mhz == 120 else "-144"


def firmware_target(kind, clock_mhz=120):
    suffix = clock_suffix(clock_mhz)
    names = {"rx": "ferrite", "tx": "ferrite-tx", "tx-bench": "ferrite-txbench"}
    arguments = [] if kind == "rx" else [kind]
    if suffix:
        # The clock is mkbtf's second argument, including for its empty RX kind.
        arguments = ["" if kind == "rx" else kind, "clock-144"]
    return arguments, names[kind] + suffix


def build_id(tree, kind, settings, features="hacker", clock_mhz=120):
    suffix = clock_suffix(clock_mhz)
    inputs = {"format": "rt950-community-build-v1", "upstream": REVISION,
              "tree": tree, "kind": kind, "features": features,
              "callsign": settings.get("RT950_CALLSIGN", ""),
              "palette": settings.get("RT950_PALETTE", "default")}
    # Preserve every existing 120 MHz identity, including explicit --clock-mhz 120.
    if suffix:
        inputs["clock_mhz"] = clock_mhz
    for field, variable in (("art", "RT950_BOOT_IMAGE"), ("repeaters", "FERRITE_REPEATERS"), ("game", "RT950_DOOM_LEVEL")):
        if variable in settings:
            inputs[field] = hashlib.sha256(Path(settings[variable]).read_bytes()).hexdigest()
    encoded = json.dumps(inputs, sort_keys=True, separators=(",", ":")).encode("ascii")
    return hashlib.sha256(encoded).hexdigest()[:16]


def build_environment(tree, kind, settings, features="hacker", clock_mhz=120):
    env = os.environ.copy()
    for key in ("RT950_CALLSIGN", "RT950_BOOT_IMAGE", "RT950_PALETTE", "RT950_BACKUP",
                "FERRITE_REPEATERS", "RT950_DOOM_LEVEL", "CARGO_TARGET_DIR", "FERRITE_OFFICIAL"):
        env.pop(key, None)
    env.update(settings)
    env["FERRITE_FEATURES"] = features
    env["FERRITE_COMMIT"] = build_id(tree, kind, settings, features, clock_mhz)
    return env


def verify_build(args):
    import fcntl
    name, settings = read_profile(args.profile)
    probe = getattr(args, "rx_audio_probe", False)
    speech = getattr(args, "c4fm_speech", False)
    data = getattr(args, "c4fm_data", False)
    dstar = getattr(args, "dstar_data", False)
    clock_mhz = getattr(args, "clock_mhz", 120)
    firmware_arguments, firmware_name = firmware_target(args.kind, clock_mhz)
    if probe and not args.dv_metadata:
        raise ValueError("--rx-audio-probe requires --dv-metadata")
    if speech and not args.dv_metadata:
        raise ValueError("--c4fm-speech requires --dv-metadata")
    if data and (speech or probe or not args.dv_metadata):
        raise ValueError("--c4fm-data requires --dv-metadata and excludes --c4fm-speech and --rx-audio-probe")
    if dstar and (speech or probe or not args.dv_metadata):
        raise ValueError("--dstar-data requires --dv-metadata and excludes --c4fm-speech and --rx-audio-probe")
    if "RT950_DOOM_LEVEL" in settings and not args.game:
        raise ValueError("A game_level profile requires --game")
    source = prepare(args.upstream)
    tree = (source / ".git" / "rt950-tree").read_text(encoding="ascii").strip()
    features = "hacker,radio-game" if args.game else "hacker"
    if args.dv_metadata:
        features += ",dv-metadata"
    if probe:
        features += ",rx-audio-probe"
    if speech:
        features += ",c4fm-speech"
    if data:
        features += ",c4fm-data"
    if dstar:
        features += ",dstar-data"
    env = build_environment(tree, args.kind, settings, features, clock_mhz)
    env["RT950_SURVEY_LINK_TEST_SOURCE"] = str(source)
    # UI golden fixtures describe the community defaults, not arbitrary operator artwork
    # or theme names. Verify those defaults consistently, then check the selected profile
    # separately and build/package with its exact inputs below.
    test_env = build_environment(tree, args.kind, {}, features, clock_mhz)
    # An operator may supply an extracted ARM compiler for the firmware. Host
    # tests still compile the codec with the host C compiler and host libm.
    for key in ("UMVOICE_CC", "UMVOICE_AR", "UMVOICE_C_INCLUDE_DIR", "UMVOICE_MATH_DIR"):
        test_env.pop(key, None)
    test_env["RT950_SURVEY_LINK_TEST_SOURCE"] = str(source)
    test_features = "hacker,bench,radio-game" if args.game else "hacker,bench"
    if args.dv_metadata:
        test_features += ",dv-metadata"
    if probe:
        test_features += ",rx-audio-probe"
    if speech:
        test_features += ",c4fm-speech"
    if data:
        test_features += ",c4fm-data"
    if dstar:
        test_features += ",dstar-data"
    app_features = features + (",bench" if args.kind == "tx-bench" else "")
    variant = args.kind + ("-game" if args.game else "")
    if args.dv_metadata:
        variant += "-digital"
    if probe:
        variant += "-rxprobe"
    if speech:
        variant += "-speech"
    if data:
        variant += "-data"
    if dstar:
        variant += "-dstar"
    variant += clock_suffix(clock_mhz)
    out = ROOT / "out" / name / variant
    out.mkdir(parents=True, exist_ok=True)
    with (source / ".git" / "rt950-build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with (out / "verification.log").open("w", encoding="utf-8") as log:
            def run(*command, image_inputs=False):
                print("$", " ".join(map(str, command)), file=log, flush=True)
                results = []
                with subprocess.Popen(command, cwd=source, env=env if image_inputs else test_env, stdout=subprocess.PIPE,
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
            if clock_mhz != 120:
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--lib", "clocktree::")
            run("cargo", "test", "--locked", "-p", "upocsag", "-p", "uflex", "--test", "codec")
            run("cargo", "test", "--locked", "--release", "-p", "uflex", "--test", "stream")
            run("cargo", "test", "--locked", "--release", "-p", "usstv", "--lib", "initialization_tests")
            run("cargo", "test", "--locked", "--release", "-p", "usstv", "--test", "roundtrip")
            run("cargo", "test", "--locked", "--release", "-p", "uafsk", "--lib", "--test", "modem")
            run("cargo", "test", "--locked", "--release", "-p", "udsc", "--test", "units")
            run(sys.executable, "-m", "unittest", "discover", "-s", str(ROOT / "tools"), "-p", "test_survey.py")
            run(sys.executable, "-m", "unittest", "discover", "-s", str(ROOT / "tools"), "-p", "test_aprs_diagnostics.py")
            run(sys.executable, str(ROOT / "tools" / "test_build_identity.py"))
            run(sys.executable, str(ROOT / "tools" / "test_repeater_asset.py"))
            run(sys.executable, "tools/test_stackcheck.py")
            if args.game:
                run(sys.executable, "-m", "unittest", "discover", "-s", str(ROOT / "tools"), "-p", "test_import_doom.py")
            for selector in ("acars", "pagerrx::", "decoders::tests::", "morse::", "psk31::", "rtty::", "survey::", "msg::tests::", "rxaudio", "rawaudio", "rxlevel", "adcquality::", "audio::"):
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "hf-digital,bench", "--lib", selector)
            run("cargo", "test", "--locked", "-p", "ferrite-app", "--features", app_features, "--lib")
            if args.kind == "tx-bench":
                # The menu snapshot intentionally excludes bench-only commands.
                run("cargo", "test", "--locked", "-p", "ferrite-app", "--features", features, "--lib", "settings_golden")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", test_features, "--test", "survey")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", test_features, "--test", "signals_views")
            run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "hf-digital", "--test", "decoder_blocks", "vhf_")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", test_features, "--test", "journeys_ui", "vhf_uhf_digital")
            run("cargo", "test", "--locked", "-p", "ferrite-sim", "--features", test_features, "--test", "journeys", "pager")
            run("cargo", "test", "--locked", "-p", "ferrite-store", "--test", "operator_profile", image_inputs=True)
            run("cargo", "test", "--locked", "-p", "ferrite-store", "--features", "ferrite-app/line-cmds", "--test", "deferred_driver")
            run("cargo", "test", "--locked", "-p", "ferrite-ui", "--features", "std,clipcheck", "--lib")
            if args.dv_metadata:
                run("cargo", "test", "--locked", "-p", "udstar", "-p", "uc4fm", "--test", "receive")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "dv-metadata", "--lib", "digital")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "dv-metadata", "--lib", "decoders::afsk_slot_tests::")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "dv-metadata", "--lib", "decoders::sstv_slot_tests::")
                run("cargo", "test", "--locked", "-p", "ferrite-radio", "--features", "dv-metadata", "--lib", "digital_gain_tests::")
            if probe:
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "rx-audio-probe", "--lib", "rxprobe")
            if speech:
                run(sys.executable, str(ROOT / "tools" / "check_rx_audio.py"),
                    "--source", str(source / "firmware/src/hal/audio.rs"),
                    "--regs", str(source / "firmware/src/hal/regs.rs"),
                    "--probe", str(source / "crates/ferrite-core/src/c4voice/probe.rs"))
                if probe:
                    run(sys.executable, str(ROOT / "tools" / "check_c4fm_af.py"), "--source", str(source))
                    run(sys.executable, str(ROOT / "tools" / "check_speech_scheduler.py"),
                        "--source", str(source / "firmware/src/tasks/speech.rs"))
                run("cargo", "test", "--locked", "-p", "uc4fm", "--features", "payload", "--test", "receive", "--test", "payload")
                run("cargo", "test", "--locked", "-p", "uc4fm", "--features", "adaptive", "--lib", "--test", "receive", "--test", "payload", "--test", "mlse", "--test", "adaptive")
                run("cargo", "test", "--locked", "-p", "umvoice", "--features", "codec", "--test", "receive")
                voice_features = "c4fm-speech" + (",rx-audio-probe" if probe else "")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", voice_features, "--lib", "c4voice")
            if data:
                run("cargo", "test", "--locked", "-p", "uc4fm", "--features", "adaptive,data", "--lib", "--test", "receive", "--test", "payload", "--test", "mlse", "--test", "adaptive")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "c4fm-data", "--lib", "digital")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", "c4fm-data", "--lib", "decoders::")
                run("cargo", "test", "--locked", "-p", "ferrite-radio", "--features", "c4fm-data", "--lib", "digital_gain_tests::")
            if dstar:
                run("cargo", "test", "--locked", "-p", "udstar", "--features", "data", "--lib", "--tests")
                station_features = "dstar-data" + (",c4fm-data" if data else "")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", station_features, "--lib", "digital")
                run("cargo", "test", "--locked", "-p", "ferrite-core", "--features", station_features, "--lib", "decoders::")
                run("cargo", "test", "--locked", "-p", "ferrite-radio", "--features", station_features, "--lib", "digital_gain_tests::")
            run("bash", "tools/mkbtf.sh", *firmware_arguments, image_inputs=True)
            built = source / "target" / (firmware_name + ".ffw")
            backup = ["--backup", settings["RT950_BACKUP"]] if "RT950_BACKUP" in settings else []
            run(sys.executable, "tools/flash.py", "--dry-run", "-", str(built), "--dev-unsigned", *backup, image_inputs=True)
            sys.path.insert(0, str(source / "tools"))
            import btf
            import ffw
            manifest, entries, _ = ffw.check(str(built), dev_unsigned=True)
            image, _ = btf.unpack(entries["firmware.btf"])
            expected_id = build_id(tree, args.kind, settings, features, clock_mhz)
            if expected_id != manifest["build"] or expected_id.encode("ascii") not in image:
                raise ValueError("Packaged build ID differs from the selected firmware inputs")
            print(f"Verified unofficial build ID {expected_id}", file=log)
            if "RT950_DOOM_LEVEL" in settings:
                level = Path(settings["RT950_DOOM_LEVEL"]).read_bytes()
                if not level or image.count(level) != 1:
                    raise ValueError("Game level does not occur exactly once in the packaged image")
                print(f"Verified private game asset: {len(level)} bytes, SHA-256 {hashlib.sha256(level).hexdigest()}", file=log)
            if "FERRITE_REPEATERS" in settings:
                record = Path(settings["FERRITE_REPEATERS"]).read_bytes()
                rows = record[4:]
                if record[:4] != b"RPT1":
                    raise ValueError("Repeater data failed the packaged image check")
                verify_repeater_asset(image, rows)
                print(f"Verified {len(rows) // 26} repeater records", file=log)
            if "RT950_BOOT_IMAGE" in settings:
                original = Path(settings["RT950_BOOT_IMAGE"]).read_bytes()
                verify_boot_asset(image, original)
                print(f"Verified all {len(original)} original boot picture bytes", file=log)
            final = out / f"rt950-{name}-{variant}-unsigned.ffw"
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
    parser.add_argument("--clock-mhz", type=int, choices=(120, 144), default=120,
                        help="Normal clock; 144 MHz is an optional hardware experiment, default 120")
    parser.add_argument("--profile", type=Path)
    parser.add_argument("--game", action="store_true", help="Include the optional game; game_level assets remain private profile inputs")
    parser.add_argument("--dv-metadata", action="store_true", help="Experimental D-STAR headers and C4FM FICH reception; no voice codec")
    parser.add_argument("--rx-audio-probe", action="store_true", help="Optional bounded receive/speaker isolation diagnostic; requires --dv-metadata")
    parser.add_argument("--c4fm-speech", action="store_true", help="Experimental native Fusion DN/V/D2 speech; requires --dv-metadata and an ARM C toolchain")
    parser.add_argument("--c4fm-data", action="store_true", help="C4FM callsigns and position in place of the FICH readout; no voice; requires --dv-metadata")
    parser.add_argument("--dstar-data", action="store_true", help="D-STAR callsigns, text and GPS; receive only; requires --dv-metadata")
    parser.add_argument("--upstream", default=os.environ.get("RT950_UPSTREAM", UPSTREAM))
    if sys.platform != "linux":
        parser.exit(2, "Run this build tool in Ubuntu or Ubuntu under WSL.\n")
    verify_build(parser.parse_args())
