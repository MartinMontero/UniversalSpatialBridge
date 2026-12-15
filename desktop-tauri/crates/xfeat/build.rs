//! Fetches the XFeat weights at build time, the way the Android build fetches its
//! MediaPipe model: the repository keeps no model weights in git (see .gitignore and
//! compliance/model-registry.toml), so the file comes from upstream's pinned commit and
//! is checked against its SHA-256 before it is compiled in.
//!
//! Offline builds: set XFEAT_WEIGHTS to a local copy of the same file.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

const URL: &str = "https://raw.githubusercontent.com/verlab/accelerated_features/e92685f57f8318b18725c5c8c0bd28c7fe188d9a/weights/xfeat.pt";
const SHA256: &str = "0f5187fd7bedd26c7fe6acc9685444493a165a35ecc087b33c2db3627f3ea10b";

fn sha256_hex(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=XFEAT_WEIGHTS");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("xfeat.pt");

    if sha256_hex(&out).as_deref() == Some(SHA256) {
        return;
    }
    if let Ok(local) = std::env::var("XFEAT_WEIGHTS") {
        std::fs::copy(&local, &out).unwrap_or_else(|e| panic!("copying XFEAT_WEIGHTS={local}: {e}"));
    } else {
        // curl ships with Windows 10+, macOS and every CI image we use.
        let part = out.with_extension("part");
        let status = Command::new("curl")
            .args(["-fsSL", "--retry", "4", "--retry-delay", "2", "-o"])
            .arg(&part)
            .arg(URL)
            .status()
            .unwrap_or_else(|e| panic!("running curl to fetch {URL}: {e}. Set XFEAT_WEIGHTS to a local copy instead."));
        assert!(
            status.success(),
            "curl could not fetch {URL} ({status}). Set XFEAT_WEIGHTS to a local copy instead."
        );
        std::fs::rename(&part, &out).expect("moving the downloaded weights into place");
    }
    let got = sha256_hex(&out).unwrap_or_default();
    if got != SHA256 {
        let _ = std::fs::remove_file(&out);
        panic!("XFeat weights have SHA-256 {got}, expected {SHA256}");
    }
}
