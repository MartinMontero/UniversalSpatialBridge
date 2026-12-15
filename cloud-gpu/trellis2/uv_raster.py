# SPDX-License-Identifier: MIT
# Copyright (c) 2026 UniversalSpatialBridge contributors
"""UV-space rasterizer for texture baking, in plain PyTorch.

TRELLIS.2 bakes its PBR textures by drawing the mesh in UV space: for every texel of
the texture atlas it needs the face that covers the texel and the barycentric
coordinates of the texel centre inside that face, so it can interpolate the 3D
position behind the texel and sample the attribute volume there. This module does
exactly that job and nothing else. There is no camera, depth or perspective, so it is
a 2D triangle fill on a regular grid.

Conventions (chosen to match what the bake code expects):

* Texel (row y, column x) has its centre at uv = ((x + 0.5) / W, (y + 0.5) / H).
  Row 0 is v = 0, so the image is "upside down" relative to a picture; the bake code
  flips V when it writes the GLB, as it did before.
* Coverage is decided with exact integer arithmetic after snapping vertices to a
  1/16-texel grid, with a top-left style tie rule: a texel centre that lies exactly on
  an edge shared by two triangles belongs to exactly one of them. Shared edges are
  therefore watertight (no gaps, no double coverage).
* Triangles of either winding are drawn. Degenerate and non-finite triangles, and
  triangles with a vertex millions of texels outside the texture, are skipped.
  Where UV charts overlap, the texel goes to the highest face index, which makes
  the result deterministic.
* Face ids are int64 (-1 for empty texels), so there is no 2**24 face-count limit from
  storing ids in a float channel.

Works on CPU and CUDA; the work is split into chunks of candidate texels so memory
stays bounded however large individual triangles are.
"""

from __future__ import annotations

from typing import Sequence, Tuple, Union

import torch

__all__ = ["rasterize_uv", "interpolate"]

SUBPIXEL_BITS = 4  # 1/16 texel, the same grid precision common GPU rasterizers use
_MAX_COORD = 1 << 28  # largest |snapped coordinate|; keeps edge products below 2**60


def _resolution(resolution: Union[int, Sequence[int]]) -> Tuple[int, int]:
    if isinstance(resolution, int):
        return resolution, resolution
    h, w = (int(r) for r in resolution)
    return h, w


def _edge(ax, ay, bx, by, cx, cy):
    """Twice the signed area of (a, b, c); positive when c is left of a->b (y up)."""
    return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)


def _tie_bias(ax, ay, bx, by, sign):
    """0 if texel centres exactly on edge a->b count as inside, else -1.

    The edge direction is taken after normalising the triangle to positive winding
    (multiplying by `sign`). Two triangles that share an edge traverse it in opposite
    directions, so exactly one of them gets bias 0 and owns the texels on it.
    """
    dx = (bx - ax) * sign
    dy = (by - ay) * sign
    owns = (dy < 0) | ((dy == 0) & (dx > 0))
    return owns.to(torch.int64) - 1


@torch.no_grad()
def rasterize_uv(
    uvs: torch.Tensor,
    faces: torch.Tensor,
    resolution: Union[int, Sequence[int]],
    *,
    max_candidates: int = 1 << 22,
) -> Tuple[torch.Tensor, torch.Tensor]:
    """Rasterize a mesh in UV space.

    Args:
        uvs: (V, 2) float tensor of texture coordinates, nominally in [0, 1].
        faces: (F, 3) integer tensor of vertex indices into `uvs`.
        resolution: texture size, an int (square) or (height, width).
        max_candidates: how many (face, texel) pairs to test per chunk. Bounds memory:
            each chunk allocates a few tensors of this length.

    Returns:
        face_id: (H, W) int64, index of the covering face or -1 where no face covers.
        bary: (H, W, 3) float32 barycentric weights of the texel centre for the
            covering face's three vertices (zeros where face_id is -1).
    """
    if uvs.ndim != 2 or uvs.shape[1] != 2:
        raise ValueError(f"uvs must be (V, 2), got {tuple(uvs.shape)}")
    if faces.ndim != 2 or faces.shape[1] != 3:
        raise ValueError(f"faces must be (F, 3), got {tuple(faces.shape)}")
    h, w = _resolution(resolution)
    device = uvs.device
    faces = faces.to(device=device, dtype=torch.int64)
    n_faces = faces.shape[0]
    face_id = torch.full((h * w,), -1, dtype=torch.int64, device=device)
    bary = torch.zeros((h, w, 3), dtype=torch.float32, device=device)
    if n_faces == 0:
        return face_id.view(h, w), bary

    s = 1 << SUBPIXEL_BITS
    # Vertex positions in texel units (float64 for the barycentrics) and on the
    # integer subpixel grid (for coverage).
    scale = torch.tensor([w, h], dtype=torch.float64, device=device)
    pix = uvs.to(torch.float64) * scale
    tri = pix[faces]  # (F, 3, 2)
    # Skip non-finite faces and faces absurdly far outside the texture, whose snapped
    # coordinates could overflow int64 in the edge products below.
    finite = torch.isfinite(tri).all(dim=(1, 2)) & (tri.abs() < _MAX_COORD / s).all(dim=(1, 2))
    tri = torch.where(finite[:, None, None], tri, torch.zeros_like(tri))
    q = torch.round(tri * s).to(torch.int64)  # (F, 3, 2)
    x0, y0, x1, y1, x2, y2 = (q[:, i // 2, i % 2] for i in range(6))

    area = _edge(x0, y0, x1, y1, x2, y2)
    sign = torch.sign(area)  # +1 / -1; 0 for degenerate
    keep = finite & (sign != 0)

    b12 = _tie_bias(x1, y1, x2, y2, sign)
    b20 = _tie_bias(x2, y2, x0, y0, sign)
    b01 = _tie_bias(x0, y0, x1, y1, sign)

    # Texel-centre bounding box per face, clamped to the texture. Texel x has its
    # centre at x*s + s/2 in subpixel units.
    half = s // 2
    qx, qy = q[..., 0], q[..., 1]
    tx0 = torch.div(qx.min(1).values - half + s - 1, s, rounding_mode="floor").clamp(0, w)
    tx1 = torch.div(qx.max(1).values - half, s, rounding_mode="floor").clamp(-1, w - 1)
    ty0 = torch.div(qy.min(1).values - half + s - 1, s, rounding_mode="floor").clamp(0, h)
    ty1 = torch.div(qy.max(1).values - half, s, rounding_mode="floor").clamp(-1, h - 1)
    cw = (tx1 - tx0 + 1).clamp(min=0)
    ch = (ty1 - ty0 + 1).clamp(min=0)
    count = torch.where(keep, cw * ch, torch.zeros_like(cw))

    ends = torch.cumsum(count, 0)
    total = int(ends[-1].item())
    starts = ends - count

    step = max(1, int(max_candidates))
    for lo in range(0, total, step):
        k = torch.arange(lo, min(lo + step, total), dtype=torch.int64, device=device)
        f = torch.searchsorted(ends, k, right=True)
        local = k - starts[f]
        width = cw[f]
        tx = tx0[f] + local % width
        ty = ty0[f] + torch.div(local, width, rounding_mode="floor")
        cx = tx * s + half
        cy = ty * s + half
        sg = sign[f]
        e12 = _edge(x1[f], y1[f], x2[f], y2[f], cx, cy) * sg + b12[f]
        e20 = _edge(x2[f], y2[f], x0[f], y0[f], cx, cy) * sg + b20[f]
        e01 = _edge(x0[f], y0[f], x1[f], y1[f], cx, cy) * sg + b01[f]
        inside = (e12 >= 0) & (e20 >= 0) & (e01 >= 0)
        texel = (ty * w + tx)[inside]
        face_id.scatter_reduce_(0, texel, f[inside], reduce="amax", include_self=True)

    # Barycentrics of each covered texel centre for its winning face, from the
    # unsnapped float64 positions.
    covered = torch.nonzero(face_id >= 0, as_tuple=True)[0]
    if covered.numel():
        f = face_id[covered]
        cx = (covered % w).to(torch.float64) + 0.5
        cy = torch.div(covered, w, rounding_mode="floor").to(torch.float64) + 0.5
        t = tri[f]
        ax, ay, bx, by, qx2, qy2 = (t[:, i // 2, i % 2] for i in range(6))
        a = _edge(ax, ay, bx, by, qx2, qy2)
        l0 = _edge(bx, by, qx2, qy2, cx, cy) / a
        l1 = _edge(qx2, qy2, ax, ay, cx, cy) / a
        l2 = 1.0 - l0 - l1
        bary.view(-1, 3)[covered] = torch.stack([l0, l1, l2], dim=-1).to(torch.float32)

    return face_id.view(h, w), bary


def interpolate(
    attr: torch.Tensor,
    faces: torch.Tensor,
    face_id: torch.Tensor,
    bary: torch.Tensor,
) -> torch.Tensor:
    """Interpolate per-vertex attributes at every texel.

    Args:
        attr: (V, C) per-vertex attributes (positions, normals, ...).
        faces: (F, 3) the same faces passed to rasterize_uv.
        face_id, bary: the outputs of rasterize_uv.

    Returns:
        (H, W, C) tensor in attr's dtype; zeros where face_id is -1.
    """
    h, w = face_id.shape
    out = torch.zeros((h, w, attr.shape[-1]), dtype=attr.dtype, device=attr.device)
    mask = face_id >= 0
    if mask.any():
        verts = faces.to(device=attr.device, dtype=torch.int64)[face_id[mask]]  # (N, 3)
        wts = bary[mask].to(attr.dtype)  # (N, 3)
        out[mask] = (attr[verts] * wts[..., None]).sum(dim=1)
    return out
