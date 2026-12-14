# Day-0 audit: MartinMontero/ar-cutpaste

Date: 2026-12-13. This is the "Day-0 Repository Reconciliation Protocol" from the
production plan: compare the fork with upstream, keep what is reusable, set up the
new repository, and put a license gate in place before any new code lands.

## 1. Fork versus upstream

The fork has no work of its own.

- `MartinMontero/ar-cutpaste` has one branch, `master`, at commit `155fddc`
  (2021-09-30, "Merge pull request #100", by Cyril Diagne).
- `cyrildiagne/ar-cutpaste` `master` is at the same commit. `git rev-list
  --left-right --count HEAD...upstream/master` returns `0 0`: nothing ahead, nothing
  behind.
- Upstream also has a `clipboard` branch (5 commits, macOS clipboard output in place of
  Photoshop) and ten unmerged Dependabot branches. None of them are in the fork.

So the plan's concern that the fork might hold custom mobile flows, upgraded
dependencies or experimental backends does not apply. The baseline is simply the MIT
upstream prototype.

## 2. What the prototype is

22 tracked files in two parts:

- `app/`: an Expo SDK 37 / React Native 0.61 app. Press and hold to take a photo and
  send it to the desktop server for cutting; release while pointing at the screen to
  paste.
- `server/`: a Flask 1.1.1 server on the desktop. It forwards the photo to a separately
  hosted BASNet background-removal service, composites the result, and on paste takes a
  screenshot, finds where the phone is pointing with OpenCV SIFT (the `screenpoint`
  library), and drives Photoshop through its legacy Remote Connection and ExtendScript
  with hard-coded document offsets.

## 3. What was kept

Copied into `reference/ar-cutpaste-2020/` as read-only reference, with the MIT
license and a provenance note. Nothing there is built or shipped.

- The press-and-hold gesture flow and its capture sizes (`app/App.tsx`).
- The progress animation (`app/components/ProgressIndicator.tsx`).
- The phone-to-desktop request shape (`app/components/Server.tsx`).
- The desktop pipeline (`server/main.py`) and the Photoshop paste path (`server/ps.py`,
  `server/script.js`).

Honest assessment of reuse value: low as code, useful as a specification. Every
component is replaced in the plan (native Swift/Kotlin for Expo, a Rust/Tauri daemon
for Flask, on-device segmentation for remote BASNet, XFeat + LighterGlue for SIFT, UXP
for Photoshop Remote Connection). There are no shaders and no test assets in the
repository. What carries over is the interaction design and the knowledge of where the
prototype was fragile (hard-coded IP, hard-coded Photoshop document size and offsets,
a blank document defeating SIFT).

## 4. License findings

### Inherited code

| Item | License | Finding |
| --- | --- | --- |
| ar-cutpaste itself | MIT (Cyril Diagne, 2020) | Fine for commercial use. Notice kept in `reference/ar-cutpaste-2020/LICENSE` and `THIRD_PARTY_NOTICES.md`. |
| `app/components/Base64.tsx` | **CC BY-SA** (Stack Overflow) | Its first line links the Stack Overflow answer it was copied from. Stack Overflow content is share-alike licensed, not MIT. **Left out of the archive.** Small, but exactly the kind of thing a buyer's diligence would flag. |
| `screenpoint` 0.1.1 | MIT | Pins `opencv-contrib-python==3.4.2.17` to get SIFT from the old "nonfree" module. SIFT's patent expired in 2020 and it is in mainline OpenCV now; not carried forward anyway. |
| `photoshop-connection` 0.1.1 | MIT (repo LICENSE) | PyPI metadata has no license field, so automated scanners report it as unknown. |
| BASNet (model) and `basnet-http` | MIT | Called over HTTP, not bundled. Not carried forward. |

### Inherited dependency tree

A Syft SBOM of the fork (with registry license lookup) lists 794 packages: 654 MIT,
62 ISC, 34 BSD variants, 10+ Apache-2.0, and a tail of odd ones. Run against the new
policy (`compliance/grant.yaml`), **22 packages fail**: 14 with no detectable license
(for example `react-native` pinned to a tarball URL, `photoshop-connection`,
`expo-2d-context`), plus `caniuse-lite` (CC-BY-4.0), `spdx-exceptions` (CC-BY-3.0),
`tess2` (SGI-B-2.0), `xmldom` 0.1.31 (LGPL-2.0-or-MIT) and a few non-SPDX names. All
of these are transitive dependencies of the 2020 Expo toolchain. None of them come
across, because no manifest from the old app was copied. Versions for the record:
Expo ~37.0.3, React 16.9, React Native SDK 37, TypeScript 3.8; Flask 1.1.1, flask-cors
3.0.9, Pillow 8.3.2, requests 2.23.0, pyscreenshot 1.0. Most have published security
advisories.

### Models the plan selects

Updated 2026-12-14. Every model in the plan is now approved. Some come with conditions
the product has to meet, and one needs a small engineering change before the 3D tier
ships. Source repositories were read directly. Hugging Face model cards can't be reached
from the build environment, so they were read by another Claude session at Martin's
request; the registry says which is which.

| Model | License | Status | Conditions |
| --- | --- | --- | --- |
| RF-DETR-Seg, all sizes | Apache-2.0 | approved | none |
| VTracer | MIT or Apache-2.0 | approved | none |
| BiRefNet V1 (ZhengPeng7) | MIT; author confirmed commercial use | approved | Original checkpoints only. Residual risk: DIS5K data and ImageNet backbones have their own caveats. V2 adds DINOv3's conditions. |
| StarVector 1B / 8B | Apache-2.0 code and weight tags | approved | Built on StarCoder base models under BigCode OpenRAIL-M: their use restrictions go into our terms of service |
| SigLIP (StarVector-8B encoder) | Apache-2.0 | approved | none |
| TRELLIS.2 + TRELLIS.2-4B | MIT | approved | Ships only after the nvdiffrast swap below (issue #2); DINOv3 conditions |
| DINOv3 (TRELLIS.2 encoder, BiRefNet-V2 backbone) | DINOv3 License, commercial use allowed | approved | Pass the license on with any distribution; no ITAR, military, nuclear, espionage or weapons use |
| PyTorch3D (nvdiffrast replacement) | BSD-3-Clause | approved | none |

**TRELLIS.2 and NVIDIA's rasterizer: an engineering task, not a licensing blocker.**
TRELLIS.2's code and weights are MIT. NVIDIA's `nvdiffrast` (research or evaluation use
only, section 3.3 of its license) appears in the production path for exactly one job:
when the 3D model is exported as a GLB file, it lays each triangle flat onto the texture
image and works out which 3D point sits behind every texture pixel. That is two calls
(`rasterize` and `interpolate`) in two places: `o-voxel/o_voxel/postprocess.py`
(`to_glb`) and `trellis2/pipelines/trellis2_texturing.py` (`postprocess_mesh`).
Everything else that uses `nvdiffrast` or `nvdiffrec` is preview rendering and model
training, which the product doesn't need. The fix is to replace those calls with
PyTorch3D's rasterizer (BSD) or a small rasterizer of our own. The job is flat 2D
triangles at texture resolution, so it's a modest piece of code. Then check the
replacement by baking the same assets both ways and comparing the textures. Tracked in
[issue #2](https://github.com/MartinMontero/UniversalSpatialBridge/issues/2). No NVIDIA
license is needed. Kaolin is not an option, because it ships an NVIDIA non-commercial
license file alongside Apache-2.0. `nvdiffrast`, `nvdiffrec` and Kaolin are all on the
deny list, so CI fails if any of them comes back.

What the first version of this audit got wrong: it called this a blocker and offered "or
buy an NVIDIA license" as an option, without first looking at how small the NVIDIA
dependency is. Reading the call sites shows it is a contained replacement.

Product obligations from these licenses are collected in `compliance/MODEL_OBLIGATIONS.md`.

**RF-DETR nuance.** The `rfdetr[plus]` extras (Atto, Femto, Pico, XL and 2XL
*detection* models) are under Roboflow's PML 1.0, which needs a paid Enterprise add-on
for self-hosting. The segmentation models the plan actually picks are all Apache-2.0.
The registry denies the plus extras.

## 5. What was set up

- Monorepo layout from the plan: `mobile-ios/`, `mobile-android/`, `desktop-tauri/`,
  `cloud-gpu/`, `plugins/`, `shared-proto/`, each with a short scope note and no code.
- `reference/ar-cutpaste-2020/` as above.
- Automatic license check (`.github/workflows/license-check.yml`), described in
  `compliance/README.md`.

## 6. Decisions (Martin, 2026-12-13)

- The repository stays public.
- The repository is MIT-licensed (`LICENSE`).
- The dependency allow list is permissive licenses plus MPL-2.0 (weak, file-level copyleft). MPL-2.0 was briefly removed on 2026-12-13 after a misreading and restored on 2026-12-14 at Martin's direction.

## 7. Deliberately not done

- No paid services: Apple Developer Program, Azure Trusted Signing and Modal are not
  set up. The license check uses only free, open-source tools (Syft and Grant, both
  Apache-2.0) and GitHub features that are free on public repositories.
