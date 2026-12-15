#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the TRELLIS.2 source tree that the 3D tier ships.

Takes microsoft/TRELLIS.2 at one pinned commit and turns it into the tree the cloud
worker installs from:

1. Checks out the pinned commit (or uses --source, which must be at that commit).
2. Checks that every upstream file this script replaces is byte-for-byte the version
   the overlay was written against, so an upstream change can't slip through.
3. Copies the overlay files over it and adds uv_raster.py to the o_voxel package. The
   texture bake then rasterizes in UV space with uv_raster.py.
4. Deletes what the product doesn't run: the preview renderers, the demo apps and
   examples, training code, the data toolkit and the example assets.
5. Scans every remaining file with the `denied` patterns of
   compliance/model-registry.toml and fails if anything matches.
6. Deletes .git, so the original upstream files don't ride along in the history, and
   records the upstream commit in UPSTREAM_COMMIT.

Usage:
    python prepare.py --dest build/trellis2              # clones from GitHub
    python prepare.py --dest build/trellis2 --source /path/to/TRELLIS.2

Then install from the result with its setup.sh (see README.md).
Standard library only.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
REGISTRY = REPO_ROOT / "compliance" / "model-registry.toml"
OVERLAY = HERE / "overlay"

UPSTREAM_URL = "https://github.com/microsoft/TRELLIS.2"
UPSTREAM_COMMIT = "75fbf0183001ed9876c8dbb35de6b68552ee08bd"

# Upstream files the overlay replaces, with the sha256 of the upstream version the
# overlay was made from. If upstream moves, re-derive the overlay and update these.
REPLACED = {
    "o-voxel/o_voxel/postprocess.py": "ef51a1ba0f2748ffb4c265b47d382cee956f23c6a52d0f3587e6d8beccb7e54a",
    "trellis2/pipelines/trellis2_texturing.py": "100d9b91aea42e235dd19c20a59abdfd526378ca1dea13a8c7b528c8db4cdfe3",
    "trellis2/__init__.py": "6eb340add1370ec95a8c19c36d5e7deb96e5950f1ffd2464e988fd77b813c130",
    "setup.sh": "76ae48346aa8596be366baf8f3e801ed90bbe352404052f912ce6dd4d9ec5ef6",
}
ADDED = {"o-voxel/o_voxel/uv_raster.py": HERE / "uv_raster.py"}

# Not part of the product: preview renderers and everything that imports them,
# demo apps and examples, training, dataset tooling and example assets.
REMOVED = [
    "trellis2/renderers",
    "trellis2/utils/render_utils.py",
    "trellis2/utils/vis_utils.py",
    "trellis2/trainers",
    "trellis2/datasets",
    "train.py",
    "app.py",
    "app_texturing.py",
    "example.py",
    "example_texturing.py",
    "data_toolkit",
    "assets",
    "configs/scvae",
    "o-voxel/examples",
    "o-voxel/assets",
    "README.md",
]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args: str, cwd: Path) -> str:
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def denied_patterns() -> list[tuple[str, re.Pattern]]:
    data = tomllib.loads(REGISTRY.read_text(encoding="utf-8"))
    return [
        (e["name"], re.compile(m, re.IGNORECASE))
        for e in data.get("entry", [])
        if e["status"] == "denied"
        for m in e["match"]
    ]


def scan(root: Path) -> list[str]:
    """Every denied-pattern match in the tree, as 'path:line: match (entry)'."""
    patterns = denied_patterns()
    hits = []
    for p in sorted(root.rglob("*")):
        if not p.is_file() or ".git" in p.relative_to(root).parts:
            continue
        rel = p.relative_to(root).as_posix()
        try:
            text = p.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            text = p.read_bytes().decode("latin-1")
        for name, pat in patterns:
            # Path names count too (e.g. a directory named after a denied package).
            if m := pat.search(rel):
                hits.append(f"{rel}: path matches '{m.group(0)}' ({name})")
                break
            if m := pat.search(text):
                line = text.count("\n", 0, m.start()) + 1
                hits.append(f"{rel}:{line}: '{m.group(0)}' ({name})")
                break
    return hits


def prepare(dest: Path, source: Path | None) -> None:
    if dest.exists():
        raise SystemExit(f"{dest} already exists; remove it or pick another --dest")
    dest.parent.mkdir(parents=True, exist_ok=True)
    if source is None:
        subprocess.run(["git", "clone", "--quiet", UPSTREAM_URL, str(dest)], check=True)
        git("checkout", "--quiet", UPSTREAM_COMMIT, cwd=dest)
    else:
        shutil.copytree(source, dest, symlinks=True)
    head = git("rev-parse", "HEAD", cwd=dest)
    if head != UPSTREAM_COMMIT:
        raise SystemExit(f"upstream is at {head}, expected {UPSTREAM_COMMIT}")
    # o-voxel needs its Eigen submodule to build.
    git("submodule", "update", "--init", "--recursive", "--quiet", cwd=dest)

    for rel, want in REPLACED.items():
        got = sha256(dest / rel)
        if got != want:
            raise SystemExit(f"upstream {rel} changed (sha256 {got}); re-derive the overlay")

    for src in sorted(OVERLAY.rglob("*")):
        if src.is_file():
            rel = src.relative_to(OVERLAY).as_posix()
            if rel not in REPLACED:
                raise SystemExit(f"overlay file {rel} is not listed in REPLACED")
            shutil.copy2(src, dest / rel)
    for rel, src in ADDED.items():
        shutil.copy2(src, dest / rel)

    for rel in REMOVED:
        p = dest / rel
        if p.is_dir():
            shutil.rmtree(p)
        elif p.exists():
            p.unlink()
        else:
            raise SystemExit(f"expected {rel} in upstream; the removal list is out of date")

    hits = scan(dest)
    if hits:
        print("Denied packages are still referenced in the prepared tree:", file=sys.stderr)
        for h in hits:
            print(f"  {h}", file=sys.stderr)
        raise SystemExit(1)

    for g in dest.rglob(".git"):
        shutil.rmtree(g) if g.is_dir() else g.unlink()
    (dest / "UPSTREAM_COMMIT").write_text(f"{UPSTREAM_URL} {UPSTREAM_COMMIT}\n")
    print(f"Prepared {dest}: TRELLIS.2 @ {UPSTREAM_COMMIT[:7]}, overlay applied, no denied packages referenced.")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dest", type=Path, required=True, help="where to write the prepared tree")
    ap.add_argument("--source", type=Path, help="existing TRELLIS.2 checkout at the pinned commit")
    args = ap.parse_args(argv)
    prepare(args.dest.resolve(), args.source.resolve() if args.source else None)
    return 0


if __name__ == "__main__":
    sys.exit(main())
