# SPDX-License-Identifier: MIT
"""Tests for prepare.py that need no network and no upstream checkout."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import prepare  # noqa: E402


class Overlay(unittest.TestCase):
    def test_every_overlay_file_is_a_listed_replacement(self):
        files = {p.relative_to(prepare.OVERLAY).as_posix()
                 for p in prepare.OVERLAY.rglob("*") if p.is_file()}
        self.assertEqual(files, set(prepare.REPLACED))

    def test_overlay_and_rasterizer_reference_no_denied_package(self):
        self.assertEqual(prepare.scan(prepare.OVERLAY), [])
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "uv_raster.py").write_text((prepare.HERE / "uv_raster.py").read_text())
            self.assertEqual(prepare.scan(Path(d)), [])


class Scan(unittest.TestCase):
    def test_finds_denied_names_in_text_and_paths(self):
        # Built from the registry's own patterns, so this file names no package.
        patterns = prepare.denied_patterns()
        self.assertTrue(patterns)
        # The first denied pattern that is a plain word, used as a package name.
        name = next(p.pattern for _, p in patterns if p.pattern.isalpha())
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "a.py").write_text(f"x = 1\nimport {name}.torch as dr\n")
            (root / name).mkdir()
            (root / name / "b.txt").write_text("nothing here\n")
            (root / "clean.py").write_text("import torch\n")
            hits = prepare.scan(root)
        self.assertEqual(len(hits), 2, hits)
        self.assertTrue(any(h.startswith("a.py:2:") for h in hits), hits)
        self.assertTrue(any("path matches" in h for h in hits), hits)


if __name__ == "__main__":
    unittest.main()
