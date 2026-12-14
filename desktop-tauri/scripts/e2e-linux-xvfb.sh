#!/usr/bin/env bash
# Full loop on Linux under a virtual X display, no phone needed:
#   usb-send (stand-in phone) --HTTPS, pinned--> usb-headless (desktop bridge)
#   --> real system clipboard --> Ctrl+V into a real window (paste_target.py)
# and checks the pasted pixels match what was sent.
# Needs: xvfb-run, xclip, python3 with tkinter, and a built workspace (cargo build).
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${BIN:-target/debug}
PY=${PYTHON:-python3}
WORK=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; [ -n "${KEEP:-}" ] && echo "kept $WORK" || rm -rf "$WORK"' EXIT

if [ -z "${DISPLAY:-}" ]; then
  exec xvfb-run -a -s "-screen 0 1280x800x24" "$0" "$@"
fi

"$PY" - "$WORK/sent.png" <<'PY'
import struct, sys, zlib
w, h = 64, 48
rows = b"".join(b"\x00" + b"".join(
    bytes([x * 4, y * 5, 200, 255 if (x // 8 + y // 8) % 2 else 0]) for x in range(w)) for y in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
PY

"$PY" scripts/paste_target.py "$WORK/pasted.png" > "$WORK/target.log" &
TARGET=$!
for _ in $(seq 50); do grep -q ready "$WORK/target.log" 2>/dev/null && break; sleep 0.1; done

"$BIN/usb-headless" --config-dir "$WORK/desk" --port 0 --no-mdns > "$WORK/qr.json" 2> "$WORK/desk.log" &
for _ in $(seq 100); do [ -s "$WORK/qr.json" ] && break; sleep 0.1; done

"$BIN/usb-send" pair "$(head -1 "$WORK/qr.json")" --state "$WORK/phone.json" --name "CI phone"
"$BIN/usb-send" drop "$WORK/sent.png" --state "$WORK/phone.json" | tee "$WORK/drop.log"
grep -q '"result":"pasted"' "$WORK/drop.log"

wait $TARGET
cat "$WORK/target.log"

"$PY" - "$WORK/sent.png" "$WORK/pasted.png" <<'PY'
import sys, subprocess, zlib, struct
def pixels(path):
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"{path} is not a PNG"
    pos, idat, ihdr = 8, b"", None
    while pos < len(data):
        n, = struct.unpack(">I", data[pos:pos+4]); t = data[pos+4:pos+8]; d = data[pos+8:pos+8+n]
        if t == b"IHDR": ihdr = struct.unpack(">IIBBBBB", d)
        if t == b"IDAT": idat += d
        pos += 12 + n
    w, h, depth, ctype = ihdr[:4]
    assert depth == 8 and ctype == 6, f"{path}: expected 8-bit RGBA, got depth {depth} type {ctype}"
    raw, bpp, stride = zlib.decompress(idat), 4, w * 4
    out, prev = [], bytearray(stride)
    for y in range(h):
        f = raw[y*(stride+1)]; line = bytearray(raw[y*(stride+1)+1:(y+1)*(stride+1)])
        for i in range(stride):
            a = line[i-bpp] if i >= bpp else 0; b = prev[i]; c = prev[i-bpp] if i >= bpp else 0
            if f == 1: line[i] = (line[i] + a) & 255
            elif f == 2: line[i] = (line[i] + b) & 255
            elif f == 3: line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c; pa, pb, pc = abs(p-a), abs(p-b), abs(p-c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        out.append(bytes(line)); prev = line
    return (w, h), b"".join(out)
s, p = pixels(sys.argv[1]), pixels(sys.argv[2])
assert s[0] == p[0], f"size changed {s[0]} -> {p[0]}"
assert s[1] == p[1], "pixels changed between phone and target app"
print(f"OK: target app received the exact {s[0][0]}x{s[0][1]} RGBA cutout, alpha intact")
PY
