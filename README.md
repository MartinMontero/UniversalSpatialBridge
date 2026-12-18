# UniversalSpatialBridge

UniversalSpatialBridge lets you point a phone at a physical object, cut the object out
of the camera picture, then point the phone at your computer screen and have the
cutout appear in whatever program is open there: a design tool, a document, a chat
window. The long-term aim is to paste the object in four forms: as a cutout image, as
a vector drawing (an image made of shapes rather than pixels, so it scales without
blurring), as a 3D model, or as structured text pulled from it.

It is designed to work "local-first": the basic cut and paste runs only on your phone,
your computer and your home or office network, with nothing sent to the internet.
Heavier jobs that need a powerful graphics card (the 3D model, for example) are
planned as optional extras that run on rented cloud machines.

This is the production version of **AR CutPaste**, a 2020 research prototype by Cyril
Diagne. It is being built from two planning documents, the *AR CutPaste production v1
blueprint* and the *AR CutPaste Production Transformation Plan*. The plan's week
counts and team sizes are not a schedule for this repository; the work is done with
AI coding agents.

The code is open source under the MIT licence (see [Licence](#licence)), and the
product is meant for the general public.

## Where things stand (December 2026)

### Built and working in automated tests

- **An iPhone app**, an **Android app** and a **desktop app** that pair with each
  other and pass a cutout from the phone to the computer.
- **Cutting out the object on the phone itself.** The iPhone uses Apple's built-in
  Vision feature (iOS 17 or later). Android uses Google's MediaPipe Interactive
  Segmenter with its "Magic Touch" model. Neither sends the photo anywhere.
- **Pasting into whatever program is in front.** The desktop app puts the cutout on
  the computer's clipboard and presses the paste shortcut for you (Ctrl+V on Windows
  and Linux, Cmd+V on Mac). Any program that accepts a pasted image works this way,
  including Figma, Notion, Slack and Keynote, with no add-on needed.
- **Pasting where the phone points.** On Windows and Linux the desktop app compares
  the phone's camera view with a screenshot of each monitor, works out which spot on
  the screen the phone's crosshair is aimed at, clicks there and pastes. When that
  comparison fails, or on a Mac, it falls back to small QR codes in the screen
  corners (details below).
- **A licence gate.** Every proposed change is automatically checked so that no code,
  library or AI model with an unacceptable licence gets in (details below).
- **Groundwork for the 3D feature.** Microsoft's TRELLIS.2 model turns one photo into
  a textured 3D model, but stock TRELLIS.2 depends on NVIDIA code that may only be
  used for research. That dependency has been replaced with our own code, which
  passes its tests on an ordinary processor.

### Not done or not yet checked

- **No test on a real phone yet.** Everything above was checked by automated tests,
  with a program standing in for the phone. Installing the iPhone app on Martin's
  iPhone 13 Pro and trying it against the Windows desktop app is the next step.
  Pasting into Figma or Notion on a real Windows or Mac desktop has not been tried
  either.
- **No screen capture on Mac**, so a Mac can only use the corner QR codes for
  "paste where the phone points". Adding it needs Apple's ScreenCaptureKit and the
  Screen Recording permission, which macOS asks for again every month for apps that
  are not signed with a paid Apple developer certificate.
- **The 3D feature has not been run on a graphics card.** It needs an NVIDIA card with
  at least 24 GB of memory, which is a paid cloud rental and needs approval first.
  Tracked in [issue 6](https://github.com/MartinMontero/UniversalSpatialBridge/issues/6).
- **Vector, 3D and text output, the cloud workers and the add-ons for specific
  programs** (Photoshop, Figma and so on) are planned but not started. Only the
  cutout image is pasted today.
- **No signing, notarization (Apple's malware check for apps sold outside its store)
  or automatic updates.** These cost money and are not approved. As a result Windows
  shows a SmartScreen warning the first time you run the desktop app, and the free
  iPhone install expires every 7 days.
- Smaller items left for later: storing the desktop's private key in the operating
  system's secure key store instead of a protected file; pasting richer formats
  such as SVG vectors or formatted text; detailed speed measurements beyond the
  timings the phone and desktop already report; and bundling the licence texts of
  the desktop app's Rust libraries, which MIT and Apache-2.0 require before the app
  is handed to the public.

## How it works

### Pairing the phone with the computer

1. The first time the desktop app starts, it creates its own security certificate
   (a digital ID that proves which computer the phone is talking to) and a matching
   private key. Because the certificate is "self-signed", no outside authority vouches
   for it; instead the phone remembers its **fingerprint**, a short code calculated
   from the certificate that no other certificate will match.
2. The desktop app shows a QR code. It contains the computer's name, its addresses on
   the local network, the network port it listens on (47615 by default, or any free
   one), the certificate fingerprint, and a one-time pairing code. The code works
   once and expires after 5 minutes; showing a new QR code cancels the old one.
3. The phone scans the QR code, connects, and refuses to continue unless the
   computer's certificate matches the fingerprint. This is called **certificate
   pinning**: it stops another machine on the network from posing as your computer.
4. The phone hands over the one-time code and gets back its own long-lived **token**,
   a random secret that it sends with every later request to prove it is a paired
   phone. The phone keeps the token in its secure storage (the iPhone Keychain, or on
   Android a file encrypted with a key held in the Android Keystore). The computer
   keeps only a scrambled version (a SHA-256 hash), so the token cannot be read back
   out of the computer's files. "Forget all phones" on the computer cancels every
   token.

Later, the phone finds the computer again by listening for its announcement on the
local network (Bonjour, also called mDNS, the same mechanism printers use to show up
automatically) and picking the one with the matching fingerprint. If it hears nothing,
it tries the addresses it saved when pairing.

All traffic is HTTPS, the same encryption web browsers use. The planned stronger
setup from the blueprint (a key exchange on pairing, both sides proving their
identity with certificates, and the faster QUIC network protocol, plus a relay
through the cloud for when phone and computer are not on the same network) can
replace this later without changing the pairing steps.

### Cutting and pasting

The phone screen shows a crosshair. You aim it at an object and tap; the phone cuts
out the object under the crosshair and keeps it as a PNG image with a transparent
background. Then you have two choices:

- **Paste at the cursor.** The phone sends the cutout and the desktop pastes it where
  the text cursor or selection already is in the program in front. The blueprint
  calls this "Zero-Capture Mode": it never needs permission to record the screen,
  which matters because macOS keeps asking for that permission again for unsigned
  apps. It is the default for a plain paste.
- **Paste where the phone points.** After the cut, the phone tells the desktop it is
  about to aim. On Windows and Linux the desktop silently screenshots every monitor
  and analyses them in the background. You point the phone at a spot on the screen
  and press "Paste here"; the phone sends the cutout together with a photo of what
  its camera sees. The desktop then:
  1. Finds hundreds of small distinctive details (corners, edges, bits of text) in
     the phone's photo and in each screenshot, using **XFeat**, a small open-source
     AI model built for this job, and pairs up details that look the same in both.
  2. From those pairs, works out the geometric mapping between the photo and the
     screen (a **homography**: the stretch-and-tilt that turns a flat surface seen at
     an angle into a straight-on view). It uses a standard method called **RANSAC**,
     which tries many small random subsets of the pairs and keeps the mapping that
     most pairs agree with, then refines it using the closest-agreeing pairs. Pairs
     that agree are called **inliers**.
  3. Uses that mapping to turn the crosshair's position in the photo into a point on
     the screen, clicks there and pastes.

  If no monitor matches with at least 25 inliers (for example, the camera sees a
  blank or fast-changing screen), the desktop does not paste. It shows four small QR
  codes in the corners of every monitor and asks the phone to try again; the phone
  waits about a third of a second and resends with a fresh photo, and the desktop
  works out the position from the corner codes instead. On a Mac, or when screen
  capture is not allowed, the corner codes are used from the start. They disappear
  after 15 seconds, when you cancel, or when the paste happens. If fewer than two
  corner codes can be seen, the cutout is pasted at the cursor instead. If the phone
  is asked to retry twice in a row, it stops and tells you, and keeps the cutout.

In testing, XFeat on its own placed the point within a few pixels. A second, already
approved model called LighterGlue, which pairs up details more reliably, is not used
yet; it is the next thing to add if real phone photos (with glare, screen
interference patterns or steep angles) match poorly.

XFeat runs inside the desktop app as our own Rust translation of its code, which was
checked against the original Python version to give the same results. This avoids
shipping a separate AI runtime with the app. The model's trained settings (its
"weights", a 6 MB file under the Apache-2.0 licence) are not stored in this
repository: the build downloads them from a fixed version of the original project and
checks the file's SHA-256 fingerprint before using it. The Android build fetches the
Magic Touch model the same way.

The full technical specification of the messages between phone and desktop is in
[`shared-proto/PROTOCOL.md`](shared-proto/PROTOCOL.md).

### What each computer asks you to allow

- **Windows:** when Windows asks whether to let the app through Windows Firewall,
  choose Allow. If that prompt was dismissed, Windows silently blocks the app and the
  phone's pairing times out; the desktop window then shows an **Allow through
  firewall** button that fixes it after one administrator prompt.
- **Public or guest Wi-Fi** (hotels, hostels, cafés) usually stops devices on it from
  reaching each other, whatever the computer allows. The desktop window says so when
  Windows marks the network as public. The fix is to turn on the phone's hotspot,
  connect the computer to it, and press New code.
- **Mac:** the first automatic paste asks for Accessibility access (System Settings >
  Privacy & Security > Accessibility), which lets the app press Cmd+V for you. Without
  it the cutout still lands on the clipboard and you press Cmd+V yourself. Rebuilding
  the app can make macOS ask again. The first incoming connection may also bring up
  the firewall prompt.
- **Linux:** automatic paste works on the X11 display system. On the newer Wayland
  system the cutout lands on the clipboard and you press Ctrl+V yourself.

### Known security limits of this first version

- Anyone who can see the QR code during its 5-minute window can pair a phone.
- The desktop's private key sits in a file only your user account can read, not yet in
  the operating system's key store.
- The desktop listens on every network connection the computer has, so a firewall
  prompt on first run is expected.

## Trying it yourself

Every proposed change is built and tested automatically on GitHub's machines (this is
called CI, continuous integration). Each run also produces ready-made files you can
download from the repository's **Actions** tab; GitHub calls these files
"artifacts". None of them are signed.

- **Windows desktop app:** artifact `UniversalSpatialBridge-windows-exe`, a single
  `.exe` that runs on its own. It needs Microsoft's WebView2 component, which Windows
  10 and 11 already include. Expect a SmartScreen warning on first run because it is
  unsigned.
- **iPhone app, from a Windows PC, free:** artifact `USBridge-unsigned-ipa`. You
  install it with Sideloadly (a free Windows tool, closed source) and a free Apple ID.
  It needs iOS 17 or later, stops working after 7 days until you reinstall it, and
  allows at most 3 such apps on the phone at once. Step-by-step instructions, and what
  the free Apple ID can and cannot do, are in
  [`mobile-ios/README.md`](mobile-ios/README.md). A Mac with Xcode works too.
- **Android app:** artifact `USBridge-android-debug-apk`. It installs on any Android
  phone that allows apps from outside the Play Store. See
  [`mobile-android/README.md`](mobile-android/README.md).
- **Running the desktop app from source, or without a phone:** see
  [`desktop-tauri/README.md`](desktop-tauri/README.md). It includes a command-line
  stand-in for the phone that can pair and send an image.

## What the automated tests check

- **Desktop (Rust):** unit tests, plus tests over real network connections covering
  pairing, single-use codes, certificate pinning, cancelling phones, size and file-type
  limits, and surviving a restart. On Linux, a full run in which a stand-in phone sends
  an image and the test confirms that the pixels pasted into a real window are
  identical to those sent, transparency included. The desktop app itself is also
  started on a virtual screen, its QR code read back from a screenshot and used to
  pair. Builds and tests also run on Mac and Windows.
- **iPhone:** the phone's networking code is tested on a GitHub Mac against the real
  desktop code, and the app is compiled for a real iPhone (unsigned). The tests also
  confirm the app needs nothing a free Apple ID cannot sign.
- **Android:** unit tests, including a live test against the real desktop code (wrong
  certificate refused, pairing, single-use code, sending a cutout, aiming).
- **3D groundwork:** tests of the replacement texture code on an ordinary processor.

## The 3D feature (TRELLIS.2)

The planned 3D tier turns a single photo into a textured 3D model using Microsoft's
TRELLIS.2 (MIT licence). One step of saving that model as a GLB file (a common 3D file
format) lays every triangle of the model flat onto the texture image and works out
which point on the 3D surface sits behind each texture pixel. Stock TRELLIS.2 does this
with NVIDIA's nvdiffrast, whose licence allows only research and evaluation use; it
also uses NVIDIA's nvdiffrec for preview images. Neither can ship in a public product.

[`cloud-gpu/trellis2/`](cloud-gpu/trellis2/README.md) replaces that step with a small
rasterizer (the code that fills in triangles on a pixel grid) of our own, under 200
lines of plain PyTorch, and builds a copy of TRELLIS.2 with both NVIDIA packages
removed. The replacement also lifts a limit in the original: TRELLIS.2 could only
handle models up to about 16.7 million triangles because of how it stored triangle
numbers. It has been tested thoroughly on an ordinary processor. What still needs a
24 GB NVIDIA card: a full photo-to-3D run, a side-by-side comparison of textures made
the old way and the new way, and speed measurements
([issue 6](https://github.com/MartinMontero/UniversalSpatialBridge/issues/6)).

Other cloud jobs in the plan (high-quality cutout edges, converting images to vectors,
reading structured text) are not started. The plan names Modal as the cloud provider,
but that is a paid account and is not set up; the worker code is meant to stay
independent of any one provider so it can also run on your own graphics card.

## The licence gate

Before any change can join the main version of the code, three automatic checks must
pass. GitHub enforces this with a rule on the `main` branch, so a change with a
licence problem cannot be merged. Martin has to approve any loosening of these checks
personally.

1. **Package licences.** A tool called Syft lists every outside library the project
   uses, in a standard inventory format called an SBOM (software bill of materials;
   this one uses the SPDX format). A second tool, Grant, checks each library's
   licence against an allow list in [`compliance/grant.yaml`](compliance/grant.yaml).
   A library whose licence is not on the list, or whose licence cannot be found,
   fails the check. The Rust libraries used by the desktop app and the Java/Kotlin
   libraries packed into the Android app are listed with separate tools, because
   their lock files do not record licences; Grant checks them against the same list.
   Tools that only run tests on the build machine and never ship in the apps (JUnit 4
   for Android, for example) are not counted.
2. **AI models.** Ordinary licence scanners cannot see AI models downloaded while the
   program runs, which is where most of this project's licence risk sits. A script,
   [`compliance/check_models.py`](compliance/check_models.py), searches the code for
   model names, Hugging Face model IDs and direct downloads of model files, and
   compares them with a register of approved and banned models,
   [`compliance/model-registry.toml`](compliance/model-registry.toml). Any banned
   model, or any model not in the register, fails the check. For approved models that
   come with conditions, it prints the conditions.
3. **New libraries in a change.** GitHub's own dependency review checks any library a
   proposed change adds, failing it if the licence is outside the same allow list or
   if it has a known serious security hole. This check is free only because the
   repository is public.

**Allowed licences:** permissive licences (MIT, MIT-0, Apache-2.0, BSD-2-Clause,
BSD-3-Clause, 0BSD, ISC, Zlib, BSL-1.0, Unicode-3.0, Unicode-DFS-2016, CC0-1.0,
Unlicense, Python-2.0, PSF-2.0, HPND), Apache-2.0 with the LLVM exception (which only
adds permissions; PyTorch uses it), and MPL-2.0, a weak copyleft licence that only
requires sharing changes to the MPL-licensed files themselves. Stronger copyleft
licences (LGPL, GPL, AGPL), which can oblige you to publish your own code, are not
allowed.

**Models approved, with their conditions:** RF-DETR-Seg, VTracer, BiRefNet V1 (from
its original author only), StarVector, Google SigLIP, Microsoft TRELLIS.2, Meta
DINOv3, PyTorch3D, XFeat and LighterGlue, and MediaPipe Magic Touch. Some conditions
fall on the finished product, not the code: the public terms of service must carry
the usage restrictions of the BigCode OpenRAIL-M licence (StarVector is built on
BigCode's StarCoder) and DINOv3's ban on military, weapons, nuclear and espionage
uses; DINOv3's full licence text must ship with the product; and the 3D feature must
not be offered in countries under sanctions. These are listed in full in
[`compliance/MODEL_OBLIGATIONS.md`](compliance/MODEL_OBLIGATIONS.md).

**Models banned:** BRIA RMBG, Ultralytics YOLO, Tencent Hunyuan3D, the paid "plus"
RF-DETR models, NVIDIA nvdiffrast and nvdiffrec, and NVIDIA Kaolin.

How each check works in detail, and how to run them on your own computer, is in
[`compliance/README.md`](compliance/README.md).

## What is in this repository

| Folder | What it holds |
| --- | --- |
| [`mobile-ios/`](mobile-ios/README.md) | The iPhone app, written in Swift, Apple's own language. Uses no outside libraries. |
| [`mobile-android/`](mobile-android/README.md) | The Android app, written in Kotlin, Android's main language. |
| [`desktop-tauri/`](desktop-tauri/README.md) | The desktop app. Built with Tauri v2, a toolkit for small desktop apps, with the core written in the Rust language: pairing, the network connection, screen capture, working out where the phone points, and pasting. It sits in the system tray (the row of small icons by the clock). |
| [`cloud-gpu/`](cloud-gpu/README.md) | Optional jobs for rented cloud graphics cards. Today only the TRELLIS.2 3D groundwork. |
| [`plugins/`](plugins/README.md) | Future add-ons for specific programs (Photoshop, Illustrator, Figma, Affinity, Canva, Blender, Unity) and an MCP server, a standard way for AI assistants to use the bridge as a tool. Empty so far. Photoshop work will use UXP, Adobe's current add-on system. |
| [`shared-proto/`](shared-proto/README.md) | The specification of the messages the phone, desktop, cloud jobs and add-ons exchange. |
| [`reference/`](reference/ar-cutpaste-2020/PROVENANCE.md) | Selected files from the 2020 prototype, kept read-only as a record of how it worked. Never built or shipped. |
| [`compliance/`](compliance/README.md) | The licence policy, the model register and the checking script. |
| [`docs/`](docs/) | Audit notes and records of design decisions. |
| `.github/workflows/` | The automated build, test and licence-check jobs. |

## Background reading

- [`docs/day0-audit.md`](docs/day0-audit.md): what was in the 2020 prototype, what was
  kept, and the licence problems found in it (one small file copied from Stack
  Overflow under a share-alike licence was left out, and 22 old libraries failed the
  new licence policy; none of them were carried over). The prototype's value is as a
  description of the interaction design rather than as code: every part of it is being
  replaced.
- [`docs/first-loop.md`](docs/first-loop.md): the decisions and trade-offs behind the
  first phone-to-desktop version. It was written before the Android app; its Android
  and licence-gate notes have since been brought up to date, but this README is the
  current overview.

## Licence

MIT. See [`LICENSE`](LICENSE). Notices for outside code included in this repository
are in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
