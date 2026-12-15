# TRELLIS.2 for the 3D tier, without NVIDIA's research-only code

Tier 4 (single image to textured 3D) runs Microsoft's TRELLIS.2 (MIT). Stock
TRELLIS.2 needs NVIDIA's nvdiffrast for one step of its GLB export, and its preview
renderers also use nvdiffrec. Both are under the NVIDIA Source Code License, which
limits use by anyone but NVIDIA to research and evaluation, so the product can't ship
them (issue #2; both are `denied` in `compliance/model-registry.toml`).

This directory replaces that step and builds a TRELLIS.2 source tree with neither
package in it.

## What nvdiffrast did, and what replaces it

The GLB export bakes PBR textures by drawing the mesh in UV space. For each texel of
the texture atlas it needs the face covering the texel and the barycentric weights
of the texel centre in that face, so it can find the 3D point behind the texel and
sample colour and material there. TRELLIS.2 did this with `dr.rasterize` +
`dr.interpolate` in two places:

- `o-voxel/o_voxel/postprocess.py`, `to_glb` (the image-to-3D export path)
- `trellis2/pipelines/trellis2_texturing.py`, `postprocess_mesh` (the texturing
  pipeline)

Neither use needs a camera, depth or perspective: it is a flat 2D triangle fill on
a grid. [`uv_raster.py`](uv_raster.py) does that in under 200 lines of plain PyTorch
(CPU or CUDA, no compiled extension):

- Coverage is exact integer arithmetic after snapping vertices to a 1/16-texel grid
  (the same precision nvdiffrast's CUDA rasterizer uses), with a tie rule that gives a
  texel centre lying exactly on a shared edge to exactly one of the two triangles. So
  shared edges have no gaps and no double coverage.
- Texel centres, row order and the V flip match what the bake code expected before.
- Face ids are int64. The old code stored face ids in a float32 channel, which is
  exact only up to 2^24 faces (the source of upstream's `mesh.simplify(16777216)
  # nvdiffrast limit`); that limit is gone.
- Work is split into bounded chunks of candidate texels, so memory stays flat however
  large a single triangle is.

The two call sites change by a few lines each; the rest of the bake (BVH projection
back to the high-resolution mesh, trilinear sampling, `cv2.inpaint` dilation) is
unchanged.

### Why not PyTorch3D

The issue allowed PyTorch3D (BSD) as the replacement. It would work, but it is the
heavier option here: it has no prebuilt wheels for current PyTorch/CUDA, so the
worker image would compile it from source against the exact torch build; its
rasterizer is built for perspective screen space (NDC with +X left, bins,
`faces_per_pixel`), so UV baking means bending UVs into that convention; and its
coverage rule differs from nvdiffrast's on shared edges. The in-repo rasterizer is
smaller than the glue PyTorch3D would need, and it is fully covered by CPU tests.
PyTorch3D stays approved in the registry if we ever need a server-side preview
renderer.

## Building the tree

```sh
python cloud-gpu/trellis2/prepare.py --dest build/trellis2
```

`prepare.py` clones microsoft/TRELLIS.2 at the pinned commit `75fbf01`, checks that
each file it replaces is byte-for-byte the version the overlay was made from, copies
[`overlay/`](overlay/) over it, adds `uv_raster.py` to the `o_voxel` package, and
deletes what the product doesn't run (preview renderers and the modules that import
them, demo apps, examples, training code, the data toolkit, example assets). It then
scans every remaining file with the registry's `denied` patterns and fails if any
match, and removes `.git` so the original files don't travel in the history.

Install from the result with its `setup.sh`, which is upstream's minus the two NVIDIA
install options:

```sh
cd build/trellis2
. ./setup.sh --new-env --basic --flash-attn --cumesh --o-voxel --flexgemm
```

The overlay files carry a header saying what changed; `git diff` against upstream
shows the same thing.

## What has been verified, and what hasn't

Verified on CPU (no GPU was available for this work):

- `tests/test_uv_raster.py`: watertight coverage on jittered meshes and on edges that
  pass exactly through texel centres (every texel covered exactly once), barycentrics
  that reproduce texel centres to float32 precision, agreement with an independent
  float64 point-in-triangle test away from edges, area checks, winding, chunking,
  overlaps, degenerate and out-of-range input. The watertightness tests fail if the
  tie rule is broken (checked by mutating it).
- `tests/test_prepare.py`: the overlay matches the replacement list and the scanner
  finds denied names in both file contents and paths.
- `prepare.py` run against a real TRELLIS.2 checkout at `75fbf01`: it builds the tree,
  the scan comes back clean, and every remaining Python file compiles.
- Speed on 4 CPU cores: 500k faces at 2048² in 1.5 s; 980k faces at 4096² in 6 s.
  The GPU will be faster; it hasn't been timed.

Not verified, because it needs a CUDA GPU with at least 24 GB (TRELLIS.2's own
requirement):

- A full image-to-GLB run through the prepared tree.
- The equivalence check against stock TRELLIS.2: export the same 5+ assets (with thin
  parts and visible seams) with the same seed from stock TRELLIS.2 (evaluation use,
  which nvdiffrast's licence permits) and from the prepared tree, then run
  `python compare_bakes.py baseline/*.glb --candidate-dir patched/`. It checks that the
  meshes and UVs match and reports PSNR, SSIM and the share of changed texels for the
  base colour, alpha, metallic and roughness maps. Expect differences only on texels at
  UV chart edges, and those are small: where two faces share an edge in 3D, either
  face's interpolation lands on the same 3D point.
- GPU timing of the bake at 2048² and 4096² against the stock path.

## Running the tests

```sh
pip install torch numpy pytest
python -m pytest cloud-gpu/trellis2/tests
```

They are not in CI yet: PyTorch's declared licence includes
`Apache-2.0 WITH LLVM-exception`, which the licence gate does not allow, so adding
it as a declared dependency needs the owner's decision first.
