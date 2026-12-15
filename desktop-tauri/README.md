# desktop-tauri

The desktop half of the first end-to-end loop. A Tauri v2 app that sits in the tray,
shows a pairing QR code, receives cutouts from the phone over the local network, and
pastes them into whatever app is in front (the plan's "Layer 0: universal OS drop").

It can also paste where the phone points: it matches the phone's camera frame against
a screenshot with XFeat (`crates/xfeat`), and falls back to QR markers in the screen
corners when it cannot capture the screen (macOS for now) or the match fails. Later scope
from the plan (VTracer, local MCP server) builds on this.

## Layout

| Path | What it is |
| --- | --- |
| `crates/bridge-core/` | Everything except the UI: TLS identity, pairing, the HTTPS API, mDNS, clipboard paste, screen capture, locating where the phone points. Tested headless. |
| `crates/xfeat/` | Plain-Rust XFeat feature extractor and matcher, with the upstream weights (Apache-2.0). |
| `src-tauri/` | The Tauri app: tray menu and the pairing window. |
| `ui/` | The pairing window (plain HTML/JS, no build step, no npm). |
| `crates/usb-devtools/` | `usb-headless` (the bridge without a window) and `usb-send` (a command-line stand-in for the phone). |
| `scripts/e2e-linux-xvfb.sh` | Full loop on Linux under a virtual display, used in CI. |

The wire protocol is in `shared-proto/PROTOCOL.md`.

## Run it

Prerequisites: Rust (stable) and, on Linux only,
`libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`.

```sh
cd desktop-tauri
cargo run -p usbridge-desktop          # the app, with tray icon and QR window
```

That is a development build: unsigned on every platform, which is fine on your own
machine. To make an installable bundle (`.app`/`.dmg`, `.msi`, `.deb`/`.AppImage`):
`cargo install tauri-cli --version "^2" --locked`, then `cargo tauri build` from
`desktop-tauri/src-tauri`. On macOS the bundle is ad-hoc signed (`signingIdentity: "-"`),
which runs on the Mac that built it; it is not notarized, because that needs the paid
Apple Developer Program.

### What each OS asks for

- **macOS**: the first auto-paste triggers a request for Accessibility access (System
  Settings > Privacy & Security > Accessibility). Without it the cutout still lands on
  the clipboard and you press Cmd+V. If you rebuild the app, macOS may treat it as a
  new app and ask again. The first incoming connection may also trigger the firewall
  prompt.
- **Windows**: allow the app on private networks when Windows Firewall asks.
- **Linux**: auto-paste works on X11. On Wayland the cutout lands on the clipboard and
  you press Ctrl+V.

### Without the phone app

```sh
cargo run -p usb-devtools --bin usb-headless            # prints the pairing JSON
cargo run -p usb-devtools --bin usb-send -- pair '<that JSON>'
cargo run -p usb-devtools --bin usb-send -- drop some.png
```

## Tests

```sh
cargo test --workspace                  # unit tests + TLS pairing/drop over real sockets
./scripts/e2e-linux-xvfb.sh             # Linux: real clipboard + real Ctrl+V into a window
```

CI (`.github/workflows/desktop.yml`) runs both on Linux and builds and tests on macOS
and Windows.

## Config folder

The certificate, private key and paired-phone list live in the OS config folder
(`~/Library/Application Support/io.github.martinmontero.usbridge` on macOS,
`%APPDATA%\io.github.martinmontero.usbridge` on Windows,
`~/.config/io.github.martinmontero.usbridge` on Linux). Deleting it resets the
desktop's identity, so every phone has to pair again.
