# First end-to-end loop: decisions and what is left out

The plan's first build step (Week 1 checklist, item 3) is a vertical slice: an iPhone
cuts out a physical object, sends it over the local network to the desktop app, and
the cutout lands in Figma or Notion. This records how this pull request does that
without any paid service, and what it defers.

## What works

1. The desktop app (Tauri v2, Rust) starts, creates a self-signed certificate once,
   listens on port 47615 (or any free port), advertises itself over Bonjour, and shows
   a QR code.
2. The iPhone app scans the QR code, checks the desktop's certificate against the
   fingerprint in the code, and exchanges the one-time code for its own token.
3. On a tap, the phone takes the current camera frame, cuts out the object under the
   reticle with Apple Vision on the device, and sends the PNG over HTTPS.
4. The desktop puts the PNG on the system clipboard and presses Cmd+V (macOS) or
   Ctrl+V into the app in front. Figma, Notion, Slack, Keynote and most other apps
   accept a pasted image, so no plugin is needed.

## How it was checked

- Rust: unit tests plus TLS tests over real sockets (pairing, single-use codes,
  certificate pinning, revocation, size and type limits, restart persistence).
- Linux, full loop: a stand-in phone pairs with the bridge and sends a PNG; the bridge
  writes the real X11 clipboard and sends a real Ctrl+V into a real window, which reads
  the clipboard; the test checks the pixels are identical, alpha included.
- The Tauri app itself was run under a virtual display: its QR code was read back from
  a screenshot, used to pair, and a drop was pasted.
- Swift: BridgeKit tests run on a macOS CI runner against the real Rust bridge
  (pinning, pairing, sending). The app is compiled for device in CI, unsigned.
- Not yet checked: the app on a physical iPhone, and paste into Figma/Notion on a real
  Mac or Windows desktop. Those need hardware.

## Decisions and trade-offs

**Phone platform: iPhone first, free provisioning.** Apple's foreground-mask cutout is
built into iOS 17, costs nothing, and adds nothing to the licence gate. A free Apple ID
can install the app on your own phone from Xcode; the price is a 7-day expiry, a Mac in
the loop, and no TestFlight. Android is now built too. Google's ML Kit Subject
Segmentation was not used, because it is closed-source under Google's terms and still in
beta. The Android app uses MediaPipe's Interactive Segmenter with the Magic Touch model
instead; both are Apache-2.0, which the licence gate already allows, and Martin approved
the model on PR 5 (2026-12-14).

**Transport: HTTPS with a pinned self-signed certificate, not yet mutual TLS or QUIC.**
One request per cutout over HTTP/1.1 is enough for a single PNG on a LAN, and it works
with plain `URLSession` on iOS. The plan's ECDH key exchange, mutual TLS and QUIC can
replace it behind the same pairing flow. Phones authenticate with a per-phone bearer
token; the desktop stores only its hash, and "Forget all phones" revokes them.

**Where the drop lands: the app in front, at its current insertion point.** This is the
plan's "Zero-Capture Mode". It needs no screen-recording permission, which matters
because macOS 15+ re-asks for it monthly and an unsigned app cannot keep the grant
stable. Zero-Capture Mode stays the default for a plain drop.

**Pasting where the phone points: screenshot matching first, markers as fallback.**
When the phone starts aiming, the desktop screenshots every monitor (GDI on Windows,
X11 on Linux) and extracts XFeat features from them. At the drop it matches the phone's
camera frame against each screenshot (mutual nearest neighbour on XFeat descriptors),
fits a homography with RANSAC and refits it on the closest matches, and maps the
reticle to the screen. If no monitor matches with at least 25 inliers, it shows QR
markers in the monitor corners and asks the phone to resend; the markers are then
found in the new frame. XFeat runs as a plain-Rust port of the inference code
(`crates/xfeat`), checked against the PyTorch reference to the same keypoints and
matches, so there is no ONNX or PyTorch runtime to ship. The weights are upstream's
`xfeat.pt` (Apache-2.0, 6 MB). The repository keeps no weights in git, so the build
fetches the file from upstream's pinned commit, checks its SHA-256 and compiles it in;
the Android build fetches the Magic Touch model the same way. The model licence check
now also catches direct weight-file downloads like these, not only Hugging Face ids.

LighterGlue is approved but not used yet: plain XFeat matching located the point within
a few pixels in testing, so the second network was not needed. It is the next thing to
add if real phone photos (glare, moiré, steep angles) match poorly.

macOS has no screen capture yet, so Macs use the markers. Adding it means
ScreenCaptureKit plus the screen-recording permission, which macOS re-asks for monthly
for unsigned apps.

**Desktop UI without npm.** The pairing window is a static HTML file using Tauri's
global API. No JavaScript build step and no npm dependencies for the licence gate.

**TLS crypto: aws-lc-rs.** rustls now marks its `ring` provider deprecated because it
lacks post-quantum key exchange. aws-lc-rs is the default provider and its licence is
now entirely permissive (ISC, Apache-2.0, MIT, BSD-3-Clause), so it passes the gate.

## Licence gate change

Syft reads `Cargo.lock`, which carries no licence data, so all ~500 Rust crates showed
"no license found". The gate now leaves `Cargo.lock` to cargo-cyclonedx, which reads
each crate's declared SPDX licence for every target platform, and Grant checks that
SBOM against the same `grant.yaml`. The allow list is unchanged.

`target-lexicon` (Apache-2.0 WITH LLVM-exception) was at first let through by name, as a
one-package exception. That exception is gone: on 2026-12-15 Martin approved
"Apache-2.0 WITH LLVM-exception" as an allowed licence in both Grant and dependency
review (added in PR 8), because PyTorch uses it too, so target-lexicon now passes like any other
package. It is a build-time dependency of the GTK `-sys` crates that Tauri uses on Linux (via
`system-deps` -> `cfg-expr`), runs only during the build, and is not linked into the
app. There is no drop-in replacement: every gtk-rs `-sys` crate pins `system-deps` 7,
which always enables it.

Tauri's `dbus` default feature is turned off. It only let Linux follow the desktop
dark-mode setting and pulled in dbus-rs, whose "Apache-2.0/MIT" licence string GitHub's
dependency review cannot parse.

Shipping the Rust binaries to the public will also need the crates' licence texts
bundled (MIT and Apache-2.0 require it). That is a release-packaging task
(cargo-about or similar), not done here.

## Not in this loop

- Screen capture on macOS, and LighterGlue (see above).
- Private key in the OS keychain (it is a 0600 file in the config folder for now).
- Multi-format clipboard (SVG, HTML) and host plugins.
- Signing, notarization, auto-update (paid items, not approved).
- Latency instrumentation beyond the timings the phone and desktop already report.
