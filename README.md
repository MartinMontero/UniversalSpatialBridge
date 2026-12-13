# UniversalSpatialBridge

Production v1 of AR CutPaste: point a phone at a physical object, cut it out, and drop
it into whatever app is on the computer screen, as a cutout, a vector, a 3D model or
structured text. Local-first: the basic cut and paste runs on the phone, the desktop
and the local network; cloud GPU work is optional.

Built from the AR CutPaste production v1 blueprint and Production Transformation Plan.
The 2020 research prototype it started from is archived in
`reference/ar-cutpaste-2020/`; see `docs/day0-audit.md` for what was kept and why.

## Layout

| Folder | What goes there |
| --- | --- |
| `mobile-ios/` | Native Swift capture app |
| `mobile-android/` | Native Kotlin capture app |
| `desktop-tauri/` | Tauri v2 desktop app and Rust daemon (screen capture, localization, drop) |
| `cloud-gpu/` | Optional cloud inference workers |
| `plugins/` | Host-app integrations (Photoshop, Figma, Blender, MCP, ...) |
| `shared-proto/` | Message formats shared by all of the above |
| `reference/` | Read-only material from the 2020 prototype; never built |
| `compliance/` | License policy, model registry and the checker |
| `docs/` | Audit notes and design records |

## License gate

Every pull request runs a license check: an SPDX software bill of materials with a
license allow list, a registry of approved and denied ML models, and GitHub's review
of newly added dependencies. See `compliance/README.md`.

## License

MIT. See `LICENSE`. Third-party notices are in `THIRD_PARTY_NOTICES.md`.
