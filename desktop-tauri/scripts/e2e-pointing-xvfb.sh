#!/usr/bin/env bash
# Pointing, end to end, on Linux under a virtual X display, with the real desktop app:
#   1. start the Tauri app, read its pairing QR code off the screen, pair (usb-send);
#   2. "aim" (what the phone does after a cut): the app screenshots the screen;
#   3. screenshot the screen and render a tilted "phone camera" view of it (usb-fakecam),
#      which also says where the frame's centre lands on screen;
#   4. send the cutout with that frame; the app must find the view in its screenshot
#      (XFeat), click at that spot and paste there;
#   5. again with a frame that shows nothing of the screen: the app must answer
#      need_markers and show its markers; a fresh view of the screen (markers visible)
#      must then be located with the markers.
# A full-screen window with text records each click and paste.
# Needs: xvfb-run, xclip, zbarimg, ImageMagick `import`, python3 with tkinter, a
# window manager is not needed. Build first: cargo build --workspace.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${BIN:-target/debug}
PY=${PYTHON:-python3}
TOL=${TOL:-25}
WORK=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; [ -n "${KEEP:-}" ] && echo "kept $WORK" || rm -rf "$WORK"' EXIT

if [ -z "${DISPLAY:-}" ]; then
  exec xvfb-run -a -s "-screen 0 1600x900x24" "$0" "$@"
fi

start_target() {
  rm -f "$WORK/pasted.png" "$WORK/click.txt"
  "$PY" scripts/paste_target.py "$WORK/pasted.png" "$WORK/click.txt" 60 > "$WORK/target.log" &
  for _ in $(seq 50); do grep -q ready "$WORK/target.log" 2>/dev/null && break; sleep 0.1; done
}

check_click() { # EX EY
  for _ in $(seq 50); do [ -s "$WORK/click.txt" ] && break; sleep 0.1; done
  cat "$WORK/target.log"
  read -r CX CY < "$WORK/click.txt"
  "$PY" - "$1" "$2" "$CX" "$CY" "$TOL" <<'PY'
import sys
ex, ey, cx, cy, tol = map(float, sys.argv[1:])
d = ((ex - cx) ** 2 + (ey - cy) ** 2) ** 0.5
print(f"clicked at {cx:.0f},{cy:.0f}; expected {ex:.0f},{ey:.0f}; off by {d:.1f}px (tolerance {tol:.0f})")
sys.exit(0 if d <= tol else 1)
PY
  [ -s "$WORK/pasted.png" ]
}

# Full-screen paste target first, so the app's windows open above it.
start_target

XDG_CONFIG_HOME="$WORK/cfg" "$BIN/usbridge-desktop" > "$WORK/app.log" 2>&1 &
QR=""
for _ in $(seq 60); do
  sleep 0.5
  import -window root "$WORK/start.png" 2>/dev/null || continue
  QR=$(zbarimg --raw -q "$WORK/start.png" 2>/dev/null | head -1 || true)
  [ -n "$QR" ] && break
done
[ -n "$QR" ] || { echo "pairing QR never appeared"; cat "$WORK/app.log"; exit 1; }

"$BIN/usb-send" pair "$QR" --state "$WORK/phone.json" --name "CI phone"
convert -size 120x90 xc:'rgba(255,128,0,1)' "$WORK/cutout.png" 2>/dev/null \
  || cp "$(dirname "$0")/../src-tauri/icons/32x32.png" "$WORK/cutout.png"

echo "== 1. screen matching (no markers)"
"$BIN/usb-send" aim --state "$WORK/phone.json" | tee "$WORK/aim.log"
grep -q '"matching":true' "$WORK/aim.log"
import -window root "$WORK/screen.png"
read -r EX EY < <("$BIN/usb-fakecam" "$WORK/screen.png" "$WORK/frame.jpg")
echo "phone reticle should land at $EX,$EY"
"$BIN/usb-send" drop "$WORK/cutout.png" --frame "$WORK/frame.jpg" --state "$WORK/phone.json" | tee "$WORK/drop.log"
grep -q '"result":"pasted"' "$WORK/drop.log"
grep -q '"method":"screen"' "$WORK/drop.log"
check_click "$EX" "$EY"
echo "OK: pasted where the phone pointed, found by screen matching"

echo "== 2. fallback to markers"
start_target
"$BIN/usb-send" aim --state "$WORK/phone.json" | tee "$WORK/aim.log"
convert -size 1080x1920 xc:'gray50' "$WORK/blank.jpg"
"$BIN/usb-send" drop "$WORK/cutout.png" --frame "$WORK/blank.jpg" --state "$WORK/phone.json" | tee "$WORK/drop.log"
grep -q '"result":"need_markers"' "$WORK/drop.log"
import -window root "$WORK/screen2.png"
read -r EX EY < <("$BIN/usb-fakecam" "$WORK/screen2.png" "$WORK/frame2.jpg")
echo "phone reticle should land at $EX,$EY"
"$BIN/usb-send" drop "$WORK/cutout.png" --frame "$WORK/frame2.jpg" --state "$WORK/phone.json" | tee "$WORK/drop.log"
grep -q '"result":"pasted"' "$WORK/drop.log"
grep -q '"method":"markers"' "$WORK/drop.log"
check_click "$EX" "$EY"
echo "OK: pasted where the phone pointed, found with the markers after matching failed"
