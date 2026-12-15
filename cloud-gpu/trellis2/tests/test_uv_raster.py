# SPDX-License-Identifier: MIT
"""CPU tests for the UV-space rasterizer used by the TRELLIS.2 texture bake."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

import numpy as np
import torch

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from uv_raster import interpolate, rasterize_uv  # noqa: E402


def grid_mesh(n: int, jitter: float, seed: int = 0):
    """Triangulated n x n grid over the unit square, interior vertices jittered."""
    rng = np.random.default_rng(seed)
    xs, ys = np.meshgrid(np.linspace(0, 1, n + 1), np.linspace(0, 1, n + 1))
    uv = np.stack([xs.ravel(), ys.ravel()], -1)
    interior = (uv > 0).all(1) & (uv < 1).all(1)
    uv[interior] += rng.uniform(-jitter, jitter, (interior.sum(), 2)) / n
    faces = []
    for r in range(n):
        for c in range(n):
            a, b = r * (n + 1) + c, r * (n + 1) + c + 1
            d, e = a + n + 1, b + n + 1
            if (r + c) % 2:
                faces += [[a, b, e], [a, e, d]]
            else:
                faces += [[a, b, d], [b, e, d]]
    return torch.tensor(uv, dtype=torch.float32), torch.tensor(faces, dtype=torch.int64)


def coverage_count(uv, faces, res):
    """How many faces claim each texel, drawing each face on its own."""
    count = torch.zeros(_hw(res), dtype=torch.int64)
    for f in faces:
        fid, _ = rasterize_uv(uv, f[None], res)
        count += (fid >= 0).long()
    return count


def _hw(res):
    return (res, res) if isinstance(res, int) else tuple(res)


def texel_centres(res):
    h, w = _hw(res)
    y, x = torch.meshgrid(torch.arange(h), torch.arange(w), indexing="ij")
    return torch.stack([(x + 0.5) / w, (y + 0.5) / h], -1).double()


class Watertight(unittest.TestCase):
    def test_jittered_grid_covers_every_texel_exactly_once(self):
        for seed in range(3):
            uv, faces = grid_mesh(6, jitter=0.4, seed=seed)
            count = coverage_count(uv, faces, 48)
            self.assertEqual(int(count.min()), 1, f"seed {seed}: hole")
            self.assertEqual(int(count.max()), 1, f"seed {seed}: double coverage")

    def test_edges_through_texel_centres(self):
        # Every vertex sits on a texel centre, so many centres lie exactly on edges:
        # the tie rule must give each of them to exactly one triangle.
        res = 16
        g = (torch.arange(0, 17, 4).double().clamp(max=15) + 0.5) / res
        n = len(g) - 1
        xs, ys = torch.meshgrid(g, g, indexing="xy")
        uv = torch.stack([xs.ravel(), ys.ravel()], -1).float()
        faces = []
        for r in range(n):
            for c in range(n):
                a, b = r * (n + 1) + c, r * (n + 1) + c + 1
                d, e = a + n + 1, b + n + 1
                faces += [[a, b, e], [a, e, d]]
        faces = torch.tensor(faces)
        count = coverage_count(uv, faces, res)
        inner = count[:15, :15]  # the mesh spans centres 0..15 inclusive
        self.assertTrue(bool((inner == 1).all()), count)

    def test_winding_does_not_matter(self):
        uv, faces = grid_mesh(5, jitter=0.3, seed=7)
        a, ba = rasterize_uv(uv, faces, 40)
        b, bb = rasterize_uv(uv, faces[:, [0, 2, 1]], 40)
        self.assertTrue(torch.equal(a, b))
        self.assertTrue(torch.allclose(ba, bb[..., [0, 2, 1]], atol=1e-6))


class Geometry(unittest.TestCase):
    def test_barycentrics_reproduce_texel_centres(self):
        uv, faces = grid_mesh(7, jitter=0.35, seed=1)
        res = (37, 53)  # non-square, odd sizes
        fid, bary = rasterize_uv(uv, faces, res)
        got = interpolate(uv.double(), faces, fid, bary)
        want = texel_centres(res)
        self.assertTrue(bool((fid >= 0).all()))
        # bary is float32, so allow float32 rounding.
        self.assertLess(float((got - want).abs().max()), 1e-6)

    def test_rows_follow_v(self):
        # A triangle in the bottom half of uv space (v < 0.5) fills low row numbers.
        uv = torch.tensor([[0.0, 0.0], [1.0, 0.0], [0.0, 0.5]])
        fid, _ = rasterize_uv(uv, torch.tensor([[0, 1, 2]]), 8)
        self.assertTrue(bool((fid[0] >= 0).any()))
        self.assertFalse(bool((fid[4:] >= 0).any()))

    def test_agrees_with_plain_point_in_triangle_away_from_edges(self):
        # Independent reference: float64 point-in-triangle per texel centre. Only
        # texels farther than 1/8 texel from every edge are compared, where snapping
        # to the 1/16 grid and tie rules cannot change the answer.
        rng = np.random.default_rng(3)
        res = 64
        c = texel_centres(res).numpy() * res
        for _ in range(40):
            p = rng.uniform(-0.1, 1.1, (3, 2))
            uv = torch.tensor(p, dtype=torch.float32)
            fid, _ = rasterize_uv(uv, torch.tensor([[0, 1, 2]]), res)
            q = uv.double().numpy() * res
            dists, signs = [], []
            for i in range(3):
                a, b = q[i], q[(i + 1) % 3]
                cross = (b[0] - a[0]) * (c[..., 1] - a[1]) - (b[1] - a[1]) * (c[..., 0] - a[0])
                signs.append(np.sign(cross))
                dists.append(np.abs(cross) / max(np.linalg.norm(b - a), 1e-12))
            area = (q[1, 0] - q[0, 0]) * (q[2, 1] - q[0, 1]) - (q[1, 1] - q[0, 1]) * (q[2, 0] - q[0, 0])
            if abs(area) < 1:
                continue
            inside = np.all([s == np.sign(area) for s in signs], axis=0)
            clear = np.min(dists, axis=0) > 0.125
            ours = (fid >= 0).numpy()
            self.assertTrue(np.array_equal(ours[clear], inside[clear]))

    def test_covered_count_close_to_area(self):
        rng = np.random.default_rng(5)
        res = 128
        for _ in range(20):
            p = rng.uniform(0, 1, (3, 2))
            fid, _ = rasterize_uv(torch.tensor(p, dtype=torch.float32), torch.tensor([[0, 1, 2]]), res)
            q = p * res
            area = 0.5 * abs((q[1, 0] - q[0, 0]) * (q[2, 1] - q[0, 1]) - (q[1, 1] - q[0, 1]) * (q[2, 0] - q[0, 0]))
            perimeter = sum(np.linalg.norm(q[i] - q[(i + 1) % 3]) for i in range(3))
            self.assertLessEqual(abs(int((fid >= 0).sum()) - area), perimeter + 3)


class Robustness(unittest.TestCase):
    def test_chunk_size_does_not_change_result(self):
        uv, faces = grid_mesh(6, jitter=0.4, seed=2)
        a, ba = rasterize_uv(uv, faces, 50)
        b, bb = rasterize_uv(uv, faces, 50, max_candidates=7)
        self.assertTrue(torch.equal(a, b))
        self.assertTrue(torch.equal(ba, bb))

    def test_one_triangle_larger_than_a_chunk(self):
        uv = torch.tensor([[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]])
        fid, _ = rasterize_uv(uv, torch.tensor([[0, 1, 2]]), 32, max_candidates=100)
        self.assertTrue(bool((fid == 0).all()))

    def test_overlap_goes_to_highest_face_index(self):
        uv = torch.tensor([[0.1, 0.1], [0.9, 0.1], [0.1, 0.9]])
        faces = torch.tensor([[0, 1, 2], [0, 1, 2], [0, 2, 1]])
        fid, _ = rasterize_uv(uv, faces, 16)
        covered = fid[fid >= 0]
        self.assertTrue(bool((covered == 2).all()))

    def test_degenerate_nonfinite_and_out_of_range(self):
        uv = torch.tensor([
            [0.2, 0.2], [0.4, 0.4], [0.6, 0.6],        # collinear
            [float("nan"), 0.0], [1.0, 0.0], [0.0, 1.0],
            [-5.0, -5.0], [-4.0, -5.0], [-5.0, -4.0],  # fully outside
            [-1e9, -1e9], [1e9, 0.0], [0.0, 1e9],      # would overflow int64
        ])
        faces = torch.tensor([[0, 1, 2], [3, 4, 5], [6, 7, 8], [9, 10, 11]])
        fid, bary = rasterize_uv(uv, faces, 16)
        self.assertTrue(bool((fid == -1).all()))
        self.assertTrue(bool((bary == 0).all()))

    def test_int32_faces_and_empty_mesh(self):
        uv, faces = grid_mesh(3, jitter=0.2)
        a, _ = rasterize_uv(uv, faces, 24)
        b, _ = rasterize_uv(uv, faces.int(), 24)
        self.assertTrue(torch.equal(a, b))
        e, _ = rasterize_uv(uv, torch.zeros((0, 3), dtype=torch.int64), 8)
        self.assertTrue(bool((e == -1).all()))

    def test_face_ids_are_exact_integers(self):
        # The old float-channel trick loses exact ids above 2**24 faces; ours are int64.
        fid, _ = rasterize_uv(*grid_mesh(2, 0.0), 8)
        self.assertEqual(fid.dtype, torch.int64)

    @unittest.skipUnless(torch.cuda.is_available(), "no CUDA device")
    def test_cuda_matches_cpu(self):
        uv, faces = grid_mesh(20, jitter=0.4, seed=9)
        a, ba = rasterize_uv(uv, faces, 256)
        b, bb = rasterize_uv(uv.cuda(), faces.cuda(), 256)
        self.assertTrue(torch.equal(a, b.cpu()))
        self.assertTrue(torch.allclose(ba, bb.cpu(), atol=1e-6))


if __name__ == "__main__":
    unittest.main()
