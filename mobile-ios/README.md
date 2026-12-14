# mobile-ios

The phone half of the first end-to-end loop: a native SwiftUI app that scans the
desktop's pairing QR code, cuts out the object under the reticle with Apple Vision
(`VNGenerateForegroundInstanceMaskRequest`, on device, iOS 17+), and sends the PNG to
the desktop app over the local network.

| Path | What it is |
| --- | --- |
| `USBridge/` | The app: camera, QR scanning, Vision cutout, Bonjour discovery, Keychain. |
| `BridgeKit/` | Swift package with the platform-independent parts: pairing payload, certificate pinning, API client. `swift test` runs it on a Mac, including a live test against the Rust desktop bridge. |
| `project.yml` | XcodeGen spec; the `.xcodeproj` is generated, not committed. |

No third-party Swift packages. Vision, AVFoundation, Network and Security are part of
iOS.

## Install on your own iPhone with a free Apple ID

Needs a Mac with Xcode 16 or later and an iPhone on iOS 17 or later.

1. `brew install xcodegen`, then in `mobile-ios/`: `xcodegen generate`.
2. Copy `Config/Local.xcconfig.example` to `Config/Local.xcconfig`. Put your Personal
   Team ID in it (Xcode > Settings > Accounts > add your Apple ID; the team is shown
   as "Your Name (Personal Team)"), and make the bundle ID unique, for example by
   adding your name.
3. Open `USBridge.xcodeproj`, plug in the iPhone, select it as the run destination
   and press Run.
4. On the iPhone, the first time: Settings > General > VPN & Device Management >
   trust your developer certificate. Also turn on Developer Mode when iOS asks
   (Settings > Privacy & Security > Developer Mode).
5. Start the desktop app, open Bridge on the phone, allow camera and local-network
   access, and scan the QR code.

### What the free Apple ID costs in capability

- The app stops launching **7 days** after you install it. Re-run step 3 to renew; the
  pairing survives because it is in the Keychain.
- At most 3 apps from free provisioning on a device at a time, and only on devices you
  register yourself. No TestFlight, no App Store, no way to give it to testers.
- Capabilities that need the paid program (push notifications, iCloud, Sign in with
  Apple, associated domains, NFC, Apple Pay, in-app purchase) are unavailable. This loop uses
  none of them: camera, Vision, Bonjour, local networking and the Keychain all work.

The paid Apple Developer Program removes these limits and is needed for TestFlight
and release. It stays out of scope until approved.
