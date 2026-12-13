# desktop-tauri

Tauri v2 desktop app with a Rust daemon. Planned scope, per the production plan:
screen capture (ScreenCaptureKit on macOS, Windows.Graphics.Capture on Windows),
locating where the phone is pointing on screen, receiving captures from the phone
over the local network, local raster-to-SVG with VTracer, and the "drop" into the
target app (clipboard and synthetic cursor drop).

Empty until the first vertical slice. Code signing and notarization (Apple Developer
ID, Azure Trusted Signing) are paid and deliberately not set up yet; unsigned
development builds are fine for internal testing.
