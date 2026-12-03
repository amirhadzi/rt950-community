import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from build import build_environment, build_id, read_profile


TREE = "a" * 40


class BuildIdentityTests(unittest.TestCase):
    def test_game_asset_is_private_and_changes_identity(self):
        with tempfile.TemporaryDirectory() as tmp:
            level = Path(tmp) / "level.r95"
            level.write_bytes(b"synthetic level")
            profile = Path(tmp) / "profile.json"
            profile.write_text(json.dumps({"name": "game-test", "game_level": "level.r95"}), encoding="utf-8")
            _, settings = read_profile(profile)
            before = build_id(TREE, "rx", settings, "hacker,radio-game")
            level.write_bytes(b"changed synthetic level")
            self.assertNotEqual(before, build_id(TREE, "rx", settings, "hacker,radio-game"))
            self.assertNotEqual(build_id(TREE, "rx", {}), build_id(TREE, "rx", {}, "hacker,radio-game"))
            with patch.dict(os.environ, {"RT950_DOOM_LEVEL": str(level)}):
                self.assertNotIn("RT950_DOOM_LEVEL", build_environment(TREE, "rx", {}))
                self.assertEqual(build_environment(TREE, "rx", settings)["RT950_DOOM_LEVEL"], str(level))

    def test_relocated_profiles_and_backups(self):
        with tempfile.TemporaryDirectory() as tmp:
            ids = []
            for name, callsign in (("first", "n0abc"), ("second", "N0ABC")):
                directory = Path(tmp) / name
                directory.mkdir()
                (directory / "art.idx").write_bytes(b"same art")
                (directory / "table.bin").write_bytes(b"same table")
                (directory / "backup.bin").write_bytes(name.encode())
                profile = directory / "profile.json"
                profile.write_text(json.dumps({
                    "name": name, "callsign": callsign, "boot_image": "art.idx",
                    "repeaters": "table.bin", "backup": "backup.bin", "palette": "default",
                }), encoding="utf-8")
                _, settings = read_profile(profile)
                ids.append(build_id(TREE, "rx", settings))
                (directory / "backup.bin").unlink()
                self.assertEqual(ids[-1], build_id(TREE, "rx", settings))
            self.assertRegex(ids[0], r"^[0-9a-f]{16}$")
            self.assertEqual(ids[0], ids[1])

    def test_effective_firmware_changes_identity(self):
        with tempfile.TemporaryDirectory() as tmp:
            art, table = Path(tmp) / "art", Path(tmp) / "table"
            art.write_bytes(b"art")
            table.write_bytes(b"table")
            settings = {"RT950_BOOT_IMAGE": str(art), "FERRITE_REPEATERS": str(table)}
            baseline = build_id(TREE, "rx", settings)
            variants = {
                "source tree": build_id("b" * 40, "rx", settings),
                "tx": build_id(TREE, "tx", settings),
                "tx-bench": build_id(TREE, "tx-bench", settings),
                "operator": build_id(TREE, "rx", dict(settings, RT950_CALLSIGN="N0ABC")),
                "palette": build_id(TREE, "rx", dict(settings, RT950_PALETTE="hacker")),
            }
            for key, path in (("art", art), ("table", table)):
                original = path.read_bytes()
                path.write_bytes(original + b"2")
                variants[key] = build_id(TREE, "rx", settings)
                path.write_bytes(original)
            with patch("build.REVISION", "c" * 40):
                variants["upstream"] = build_id(TREE, "rx", settings)
            self.assertEqual(len(set(variants.values()) | {baseline}), len(variants) + 1)

    def test_ambient_release_flags_and_profile_switch(self):
        ambient = {
            "FERRITE_OFFICIAL": "1", "FERRITE_COMMIT": "external", "FERRITE_FEATURES": "external",
            "RT950_CALLSIGN": "N0XYZ", "RT950_BOOT_IMAGE": "external.idx", "RT950_PALETTE": "hacker",
            "RT950_BACKUP": "external.bak", "FERRITE_REPEATERS": "external.bin",
        }
        with patch.dict(os.environ, ambient):
            neutral = build_environment(TREE, "rx", {})
            operator = build_environment(TREE, "rx", {"RT950_CALLSIGN": "N0ABC"})
            for env in (neutral, operator):
                for key in ("FERRITE_OFFICIAL", "RT950_BOOT_IMAGE", "RT950_PALETTE", "RT950_BACKUP", "FERRITE_REPEATERS"):
                    self.assertNotIn(key, env)
                self.assertEqual(env["FERRITE_FEATURES"], "hacker")
            self.assertNotIn("RT950_CALLSIGN", neutral)
            self.assertEqual(operator["RT950_CALLSIGN"], "N0ABC")
            self.assertEqual(neutral["FERRITE_COMMIT"], build_id(TREE, "rx", {}))
            self.assertNotEqual(operator["FERRITE_COMMIT"], neutral["FERRITE_COMMIT"])
            self.assertEqual(neutral, build_environment(TREE, "rx", {}))


if __name__ == "__main__":
    unittest.main()
