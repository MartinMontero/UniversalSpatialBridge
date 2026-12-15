plugins {
    id("com.android.application") version "9.5.3" apply false
    // CycloneDX SBOM with each dependency's licence, checked by the licence gate
    // (.github/workflows/license-check.yml). Applied at the root so `cyclonedxBom`
    // writes one aggregate SBOM to build/reports/cyclonedx/bom.json.
    id("org.cyclonedx.bom") version "3.6.1"
}

// Our own projects appear in the SBOM under this group; the licence check marks them
// with the repository's licence (MIT), as Cargo.toml does for the Rust crates.
allprojects {
    group = "io.github.martinmontero.usbridge"
    version = "0.1.0"
}
