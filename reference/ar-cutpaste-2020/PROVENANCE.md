# Provenance: ar-cutpaste (2020 research prototype)

Read-only reference material. Nothing in this folder is built, installed, or shipped.
It records how the original interaction loop worked so the production code can be
written from a known baseline.

- Source: https://github.com/MartinMontero/ar-cutpaste at commit
  `155fddc9b16d5e6ab4f67864c87875d832626feb` (2021-09-30). That commit is identical
  to upstream https://github.com/cyrildiagne/ar-cutpaste `master`; the fork has no
  commits, branches or changes of its own.
- License: MIT, Copyright (c) 2020 Cyril Diagne. The license text is kept in
  `LICENSE` next to this file, as the MIT license requires.
- Copied on 2026-12-13 as part of the Day-0 audit (`docs/day0-audit.md`).

## What was kept and why

| File | What it shows |
| --- | --- |
| `app/App.tsx` | The press-and-hold gesture: press = capture and cut, release = point at the screen and paste. Also the capture sizes the prototype used (256x256 crop for cut, 350x700 for paste). |
| `app/components/ProgressIndicator.tsx` | The dot-grid "working" animation shown while a cut is in flight. |
| `app/components/Server.tsx` | The phone-to-desktop request shape (`/ping`, `/cut`, `/paste`, multipart `data` field). Has a hard-coded LAN IP. |
| `server/main.py` | The desktop-side pipeline: receive photo, call a remote BASNet service for the mask, composite RGBA, then on paste take a screenshot and locate the phone's view on screen with SIFT (via `screenpoint`). |
| `server/ps.py`, `server/script.js` | Photoshop paste via the legacy Remote Connection and ExtendScript, with hard-coded document offsets. |

## What was left out and why

- `app/components/Base64.tsx`: copied from a Stack Overflow answer (linked in its
  first line). Stack Overflow content is licensed CC BY-SA, a share-alike license, so
  it is not MIT despite sitting in an MIT repository. Use the platform's own base64
  APIs instead.
- `app/package.json`, `app/package-lock.json`, `server/requirements.txt`: Expo SDK 37,
  React Native 0.61, Flask 1.1.1, Pillow 8.3.2 and other 2020 dependencies, many with
  published security advisories. Left out so dependency scanners and tooling never
  try to install them. The versions are listed in `docs/day0-audit.md`.
- `app/assets/*.png`, Expo config files, READMEs: no reuse value.
