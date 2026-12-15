# License compliance

Three checks run in GitHub Actions on every pull request and every push to `main`
(`.github/workflows/license-check.yml`). Any of them failing blocks the merge once
branch protection requires the "License check" jobs.

## 1. Package licenses (Syft + Grant)

[Syft](https://github.com/anchore/syft) builds an SPDX software bill of materials
(SBOM) for the whole repository: every npm, Cargo, Python, Swift, Gradle and other
package it can find, with licenses looked up from the package registries when lockfiles
don't carry them. [Grant](https://github.com/anchore/grant) then checks every package
against `grant.yaml`. A license that isn't on the allow list, or a package with no
detectable license, fails the job. The SBOM is uploaded as a build artifact
(`sbom-spdx`) on every run.

**Rust crates** are the exception. Syft reads `Cargo.lock`, which records no licenses,
so every crate would show as "no license found". The workflow therefore leaves
`Cargo.lock` out of the Syft scan and, for each Cargo workspace, builds a CycloneDX
SBOM with [cargo-cyclonedx](https://github.com/CycloneDX/cyclonedx-rust-cargo) from
each crate's declared SPDX license, covering the crates of every target platform
(`--target all`). Grant checks those SBOMs against the same `grant.yaml`; they are
uploaded with the SPDX one. Run locally from a workspace folder:
`cargo cyclonedx --target all -f json --override-filename rust-sbom.cdx` then
`grant check <crate>/rust-sbom.cdx.json -c compliance/grant.yaml`.

**Android libraries** are handled the same way. Gradle build files carry no licenses
either, so the [CycloneDX Gradle plugin](https://github.com/CycloneDX/cyclonedx-gradle-plugin)
(applied in `mobile-android/build.gradle.kts`) writes an SBOM of the app's release
runtime classpath, that is, every library that ships inside the APK, with the license
each library's Maven POM declares. Gradle has no field for a project's own licence, so
the workflow marks this repository's own projects (Maven group
`io.github.martinmontero.usbridge`, and nothing else) as MIT, the repository's licence,
before Grant checks the SBOM against the same `grant.yaml`.
Test-only tools are not in the APK and not in that SBOM. Today that is JUnit 4
(EPL-1.0), which runs the Android unit tests on the build machine only; the same is
true of Rust dev-dependencies, which cargo-cyclonedx leaves out. Run locally:
`gradle -p mobile-android cyclonedxBom`, then the `jq` and `grant check` lines from the
"Android library SBOM and license check" step in `.github/workflows/license-check.yml`.

All three tools are pinned to exact versions and checksum-verified in the workflow. Grant is
still pre-1.0 (0.8.0), so expect its config format to change on upgrade.

## 2. Models and ML dependencies (`check_models.py`)

Package scanners can't see model weights pulled from Hugging Face at runtime, which is
where most of this project's license risk sits. `check_models.py` scans every tracked
source file (not Markdown, not `docs/`) and `.gitmodules` and compares what it finds
with `model-registry.toml`:

- A match for a **denied** entry anywhere in a file fails. This covers dependency
  lines, imports and URLs, e.g. `ultralytics`, `briaai/RMBG-2.0`, `rfdetr[plus]`,
  `nvdiffrast`, `Hunyuan3D`.
- A Hugging Face model id (in `from_pretrained(...)`, `hf_hub_download(...)`,
  `repo_id=...`, or a `huggingface.co/...` URL) or a git submodule URL with **no entry**
  fails.
- A **pending** entry prints a warning. `--strict` turns pending into a failure; use it
  for release builds.
- An **approved** entry with `conditions` prints them as notices, so the obligations
  (license copies, terms-of-service restrictions, engineering preconditions) stay
  visible. They are collected in `MODEL_OBLIGATIONS.md`.

Run locally: `python3 compliance/check_models.py` and
`python3 -m unittest discover -s compliance/tests`.

To add a model: add an `[[entry]]` with the code license and the weights license as
read at the source, and what you checked in `checked`. Only mark it `approved` when
both have been read.

## 3. New dependencies on pull requests (GitHub dependency review)

`actions/dependency-review-action` compares the dependency manifests on the PR branch
with `main` and fails if a newly added dependency has a license outside the same allow
list, or a known high-severity vulnerability. It is free on public repositories. If
the repository is made private, this job needs GitHub Advanced Security (paid) and
should be removed or turned off; the other two checks keep working.
