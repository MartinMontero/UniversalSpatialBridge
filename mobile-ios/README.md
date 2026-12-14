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

## Install on your own iPhone from Windows, free

No Mac and no paid Apple account. CI builds the app on a GitHub macOS machine and
uploads it unsigned (`USBridge-unsigned-ipa` artifact of the **iOS** workflow).
[Sideloadly](https://sideloadly.io) on Windows signs it with a free Apple ID and
installs it over USB. Needs an iPhone on iOS 17 or later.

What has been checked, and what hasn't: CI confirms the IPA is a Release build for
arm64 (the iPhone's processor), with the standard `Payload/USBridge.app` layout these
tools expect, and that the app needs no entitlement a free Apple ID can't sign
(camera, local network and Bonjour are plain Info.plist permissions). Signing with an
Apple ID and installing on a real phone can only be done on your machine; that is the
first real-phone test.

One-time setup on the Windows PC:

1. Install **iTunes** and **iCloud** from apple.com, not from the Microsoft Store.
   Sideloadly's FAQ says the Store versions cause connection errors
   (`NP_E_CONN_FAILED`, `AFC_E_MUX_ERROR`).
2. Install Sideloadly from sideloadly.io.
3. Consider a separate free Apple ID just for this. Sideloadly is closed source; its
   FAQ says the password goes only to Apple, but that can't be checked from outside.

Each install (and every 7 days to renew):

4. Download the latest `USBridge-unsigned-ipa` artifact from the iOS workflow run on
   GitHub (Actions tab) and unzip it to get `USBridge-unsigned.ipa`.
5. Plug in the iPhone with a cable, unlock it, tap **Trust**. Open iTunes once so it
   sees the phone.
6. In Sideloadly: drop the `.ipa` in, enter the Apple ID, press **Start**, and type the
   two-factor code Apple sends. If it reports the bundle ID is taken, tick
   **Advanced options > Change bundle ID** and try again.
7. First time only, on the iPhone: Settings > Privacy & Security > **Developer Mode**
   on (the phone restarts), then Settings > General > VPN & Device Management > tap
   your Apple ID > **Trust**.
8. On the PC, start the desktop app and allow it through Windows Firewall on
   **private networks** when asked; the Wi-Fi must be set as a private network in
   Windows, or the phone can't reach it. Open Bridge on the phone, allow camera and
   local-network access, and scan the QR code.

## Install from a Mac instead

Needs Xcode 16 or later.

1. `brew install xcodegen`, then in `mobile-ios/`: `xcodegen generate`.
2. Copy `Config/Local.xcconfig.example` to `Config/Local.xcconfig`. Put your Personal
   Team ID in it (Xcode > Settings > Accounts > add your Apple ID; the team is shown
   as "Your Name (Personal Team)"), and make the bundle ID unique, for example by
   adding your name.
3. Open `USBridge.xcodeproj`, plug in the iPhone, select it as the run destination
   and press Run. Then steps 7 and 8 above.

### What the free Apple ID costs in capability

- The app stops launching **7 days** after you install it. Repeat steps 4 to 6 with the
  same Apple ID to renew; the pairing should survive because it is in the Keychain.
- At most 3 apps from free provisioning on a device at a time, and 10 new app IDs per 7 days, and only on devices you
  register yourself. No TestFlight, no App Store, no way to give it to testers.
- Capabilities that need the paid program (push notifications, iCloud, Sign in with
  Apple, associated domains, NFC, Apple Pay, in-app purchase) are unavailable. This loop uses
  none of them: camera, Vision, Bonjour, local networking and the Keychain all work.

The paid Apple Developer Program removes these limits and is needed for TestFlight
and release. It stays out of scope until approved.
