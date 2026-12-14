# mobile-android

The Android phone app. Same job and same protocol as the iPhone app
(`shared-proto/PROTOCOL.md`): pair with the desktop app by scanning its QR code, cut
the object under the cross, then either aim at the computer screen and press
**Paste here** (the desktop pastes where the cross points) or press **Cursor** (pastes
at the mouse cursor).

Nothing here costs money: no Play Store account, no paid SDK. CI builds a debug APK,
signed with a throwaway debug key, that installs on any Android phone that allows
installing apps from outside the Play Store.

## Cutout model

MediaPipe's Interactive Segmenter with the Magic Touch model (Apache-2.0, approved in
`compliance/model-registry.toml`) cuts out the object under the cross, on the phone.
The build downloads the 6 MB model and checks it against a pinned SHA-256
(`fetchMagicTouch` in `app/build.gradle.kts`) instead of committing it. If the model
ever fails to load, the app falls back to a plain square crop and says so on screen.

## Layout

| File | What it does |
|---|---|
| `MainActivity.kt` | Camera preview (CameraX), reticle, buttons, the cut / aim / paste flow |
| `Pairing.kt` | Parses the pairing QR payload; what the phone remembers about the computer |
| `PairingStore.kt` | Keeps that record, token included, encrypted with an Android Keystore key |
| `BridgeClient.kt` | HTTPS to the desktop, trusting only the certificate fingerprint from the QR code |
| `DesktopLocator.kt` | Finds the computer: saved addresses first, then mDNS (`_usbridge._tcp`) matched by fingerprint |
| `QrScanner.kt` | Reads the pairing QR from camera frames (ZXing) |
| `MagicTouchSegmenter.kt` | Magic Touch cutout: confidence mask to a cropped, soft-edged PNG |
| `Segmenter.kt` | Cutout interface and the square-crop fallback |

## Build and test

CI (`.github/workflows/android.yml`) runs the unit tests, including a live test of
`BridgeClient` against the real Rust desktop bridge (wrong pin refused, pairing, single
use code, sending a cutout, aiming), then builds `app-debug.apk` and uploads it as the
`USBridge-android-debug-apk` artifact.

Locally, with JDK 17+, Gradle 9.6+ and the Android SDK (platform 36):

```
gradle -p mobile-android testDebugUnitTest assembleDebug
```

The repo carries no Gradle wrapper (it would add a binary to the repo); CI pins the
Gradle version instead.

## Licences

`gradle -p mobile-android cyclonedxBom` writes the SBOM of every library that ships in
the APK; the licence check in CI runs Grant on it against `compliance/grant.yaml`
(see `compliance/README.md`). JUnit 4 (EPL-1.0) is used only to run tests on the
build machine and is not in the APK.
