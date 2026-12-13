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

The plan asked for these to be confirmed at Day-0. Source repositories were read
directly; Hugging Face model cards were not reachable from the audit environment.

| Model | Code license (verified) | Weights | Status in registry |
| --- | --- | --- | --- |
| RF-DETR-Seg, all sizes | Apache-2.0 | Apache-2.0 per the repo's license table | approved |
| VTracer | MIT or Apache-2.0 | n/a | approved |
| BiRefNet / BiRefNet-matting | MIT | not yet verified per checkpoint | pending |
| StarVector 1B / 8B | Apache-2.0 | not yet verified; built on StarCoder-family base models whose licenses may carry use restrictions | pending |
| TRELLIS.2 | MIT | MIT per README | **pending, with a blocker** (below) |

**TRELLIS.2 blocker.** TRELLIS.2 itself is MIT, but its README says its rendering and
PBR texture path uses NVIDIA's `nvdiffrast` and `nvdiffrec`, which are under the NVIDIA
Source Code License. That license allows non-NVIDIA use only "for research or evaluation
purposes". The plan's "MIT for code and model weights" is true of TRELLIS.2 alone and
misses this. Before Tier 4 ships, either the production pipeline has to run without
those two packages (geometry-only output, or a replacement rasterizer), or a commercial
license from NVIDIA is needed. The registry denies `nvdiffrast`/`nvdiffrec` outright so
this cannot slip in unnoticed.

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
- The dependency allow list is permissive-only; MPL-2.0 was removed.

## 7. Deliberately not done

- No paid services: Apple Developer Program, Azure Trusted Signing and Modal are not
  set up. The license check uses only free, open-source tools (Syft and Grant, both
  Apache-2.0) and GitHub features that are free on public repositories.
