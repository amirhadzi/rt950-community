"""Materialize the editable overlay on its pinned upstream Git revision."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = "https://github.com/FerriteFW/ferrite.git"
REVISION = "6dfee849f9b43fed4978e9ded2ab74854a9b57b1"


def git(path, *args):
    return subprocess.check_output(["git", "-C", str(path), *args], text=True).strip()


def prepare(source=UPSTREAM):
    overlay = ROOT / "overlay"
    files = sorted(p for p in overlay.rglob("*") if p.is_file())
    if not files:
        raise RuntimeError("Empty firmware overlay")
    digest = hashlib.sha256(REVISION.encode())
    for p in files:
        if p.is_symlink():
            raise ValueError(f"Unexpected symbolic link in overlay: {p}")
        digest.update(p.relative_to(overlay).as_posix().encode() + b"\0")
        digest.update(hashlib.sha256(p.read_bytes()).digest())
    workspace = ROOT / ".work"
    workspace.mkdir(exist_ok=True)
    tree = workspace / digest.hexdigest()[:16]
    if not tree.exists():
        stage = Path(tempfile.mkdtemp(prefix="prepare-", dir=workspace))
        try:
            subprocess.run(["git", "clone", "--quiet", "--no-checkout", "--", source, str(stage)], check=True)
            git(stage, "checkout", "--quiet", "--detach", REVISION)
            for p in files:
                dest = stage / p.relative_to(overlay)
                if stage not in dest.resolve().parents:
                    raise ValueError(f"Destination outside checkout: {dest}")
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(p, dest)
            git(stage, "add", "--all")
            (stage / ".git" / "rt950-tree").write_text(git(stage, "write-tree"), encoding="ascii")
            try:
                stage.rename(tree)
            except OSError:
                if not tree.is_dir():
                    raise
        finally:
            if stage.exists():
                shutil.rmtree(stage)
    marker = tree / ".git" / "rt950-tree"
    if (not marker.is_file() or git(tree, "rev-parse", "HEAD") != REVISION
            or git(tree, "write-tree") != marker.read_text(encoding="ascii")
            or git(tree, "diff", "--name-only") or git(tree, "ls-files", "--others", "--exclude-standard")):
        raise RuntimeError(f"Generated source changed in {tree}. Save any edits to overlay/ before using a clean checkout.")
    return tree


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", default=os.environ.get("RT950_UPSTREAM", UPSTREAM),
                        help="Git URL or local Git checkout containing the pinned upstream commit")
    print(prepare(parser.parse_args().upstream))
