#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare the textures of two GLBs baked from the same TRELLIS.2 run.

The equivalence check for issue #2: export the same assets (same image, same seed)
once with stock TRELLIS.2 and once from the tree prepare.py builds, then run

    python compare_bakes.py baseline/*.glb --candidate-dir patched/

Each baseline GLB is paired with the file of the same name in --candidate-dir. The
script first checks that both files carry the same mesh and UVs (only the bake
should differ), then compares the base colour, alpha, metallic and roughness maps:
PSNR, SSIM, the largest per-texel difference and the share of texels that differ by
more than 2/255. Differences are expected only along UV chart edges, where the two
rasterizers can give an edge texel to different (adjacent) faces.

Needs numpy, Pillow and trimesh, which the TRELLIS.2 environment already has.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np


def psnr(a: np.ndarray, b: np.ndarray) -> float:
    mse = np.mean((a.astype(np.float64) - b.astype(np.float64)) ** 2)
    return float("inf") if mse == 0 else 10 * np.log10(255.0**2 / mse)


def _box(x: np.ndarray, r: int) -> np.ndarray:
    """Mean over a (2r+1)^2 window, valid region only, via an integral image."""
    s = np.pad(x, ((1, 0), (1, 0))).cumsum(0).cumsum(1)
    k = 2 * r + 1
    return (s[k:, k:] - s[:-k, k:] - s[k:, :-k] + s[:-k, :-k]) / (k * k)


def ssim(a: np.ndarray, b: np.ndarray, r: int = 3) -> float:
    """Mean SSIM of two single-channel 8-bit images (7x7 box window)."""
    a = a.astype(np.float64)
    b = b.astype(np.float64)
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    ma, mb = _box(a, r), _box(b, r)
    va = _box(a * a, r) - ma**2
    vb = _box(b * b, r) - mb**2
    cov = _box(a * b, r) - ma * mb
    s = ((2 * ma * mb + c1) * (2 * cov + c2)) / ((ma**2 + mb**2 + c1) * (va + vb + c2))
    return float(s.mean())


def maps(path: Path) -> tuple[dict[str, np.ndarray], np.ndarray, np.ndarray, np.ndarray]:
    import trimesh

    mesh = trimesh.load(path, force="mesh", process=False)
    mat = mesh.visual.material
    rgba = np.asarray(mat.baseColorTexture.convert("RGBA"))
    mr = np.asarray(mat.metallicRoughnessTexture.convert("RGB"))
    out = {
        "base_r": rgba[..., 0], "base_g": rgba[..., 1], "base_b": rgba[..., 2],
        "alpha": rgba[..., 3], "roughness": mr[..., 1], "metallic": mr[..., 2],
    }
    return out, np.asarray(mesh.vertices), np.asarray(mesh.faces), np.asarray(mesh.visual.uv)


def compare(base: Path, cand: Path) -> bool:
    bm, bv, bf, buv = maps(base)
    cm, cv, cf, cuv = maps(cand)
    if bv.shape != cv.shape or bf.shape != cf.shape or not np.array_equal(bf, cf) \
            or not np.allclose(bv, cv, atol=1e-6) or not np.allclose(buv, cuv, atol=1e-6):
        print(f"{base.name}: meshes or UVs differ, so the runs are not comparable "
              "(check seed and inputs)")
        return False
    print(f"{base.name}: {len(bf)} faces, texture {bm['alpha'].shape[1]}x{bm['alpha'].shape[0]}")
    for key in bm:
        a, b = bm[key], cm[key]
        d = np.abs(a.astype(np.int16) - b.astype(np.int16))
        print(f"  {key:10s} PSNR {psnr(a, b):7.2f} dB  SSIM {ssim(a, b):.5f}  "
              f"max diff {int(d.max()):3d}  texels > 2/255: {100 * np.mean(d > 2):.3f}%")
    return True


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("baseline", nargs="+", type=Path, help="GLBs from stock TRELLIS.2")
    ap.add_argument("--candidate-dir", type=Path, required=True,
                    help="directory with the GLBs of the same names from the prepared tree")
    args = ap.parse_args(argv)
    ok = True
    for base in args.baseline:
        cand = args.candidate_dir / base.name
        if not cand.exists():
            print(f"{base.name}: no file of that name in {args.candidate_dir}")
            ok = False
            continue
        ok &= compare(base, cand)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
