# Phone-to-desktop protocol, version 1

This is the wire format for the first end-to-end loop: the phone cuts an object out of
a photo, sends the cutout to the desktop app on the same local network, and the
desktop app pastes it into whatever app is in front.

Version 1 is deliberately small. It is plain HTTPS with a pinned self-signed
certificate and a per-phone bearer token. The plan's target (ECDH key exchange,
mutual TLS, QUIC, cloud relay fallback) replaces the transport later without
changing the steps below.

## Roles

- **Desktop**: the Tauri app in `desktop-tauri/`. Runs an HTTPS server on the local
  network and advertises itself over mDNS (Bonjour).
- **Phone**: the app in `mobile-ios/` (and later `mobile-android/`).

## Desktop identity

On first start the desktop creates, and keeps in its config folder:

- a self-signed TLS certificate and private key (ECDSA P-256);
- its **fingerprint**: the SHA-256 of the certificate's DER bytes, as 64 lowercase
  hex characters.

The phone trusts the desktop only if the certificate it presents has exactly this
fingerprint (certificate pinning). No certificate authority is involved.

## Pairing

1. The desktop shows a QR code. Its content is UTF-8 JSON:

   ```json
   {
     "v": 1,
     "name": "Martin's MacBook",
     "hosts": ["192.168.1.20", "10.0.0.5"],
     "port": 47615,
     "fp": "3f5a…64 hex chars…",
     "code": "Xk3…base64url…"
   }
   ```

   - `hosts`: the desktop's current non-loopback IPv4 addresses.
   - `code`: a one-time pairing code, 16 random bytes encoded as unpadded base64url.
     It expires 5 minutes after it is shown and works once. Showing a new QR code
     invalidates the previous code.

2. The phone scans it, connects to the first reachable host over HTTPS (pinning
   `fp`), and sends:

   ```
   POST /v1/pair
   Content-Type: application/json

   {"code": "<code from QR>", "device_name": "Martin's iPhone"}
   ```

3. The desktop answers `200`:

   ```json
   {"device_id": "d_8f2c…", "token": "<32 random bytes, unpadded base64url>"}
   ```

   The desktop stores only the SHA-256 of the token. The phone stores the token,
   `fp`, `name`, `hosts` and `port` in its secure store (iOS Keychain).

   Errors: `401` wrong or expired code, `400` malformed body.

## Finding the desktop again

The desktop advertises `_usbridge._tcp` over mDNS with TXT records:

| Key  | Value                                |
| ---- | ------------------------------------ |
| `v`  | `1`                                  |
| `fp` | the desktop certificate fingerprint  |

The phone browses for that service type, picks the instance whose `fp` matches the
paired desktop, and connects to the resolved address. If nothing matches within a
short timeout, it falls back to the `hosts` and `port` saved at pairing.

## Sending a cutout

```
POST /v1/drop
Authorization: Bearer <token>
Content-Type: image/png
X-USB-Capture-Ms: 212            (optional: phone-side milliseconds, capture to upload start)

<PNG bytes with alpha>
```

Limits: the body must be a PNG (checked by its signature), at most 32 MiB.

The desktop puts the image on the system clipboard and, unless auto-paste is off,
sends the paste shortcut (Cmd+V on macOS, Ctrl+V elsewhere) to the app in front. It
answers `200`:

```json
{"result": "pasted", "desktop_ms": 41, "width": 1024, "height": 768}
```

`result` is `"pasted"` or `"copied"` (on the clipboard but not pasted, because
auto-paste is off or the paste keystroke failed).

Errors: `401` missing or unknown token, `413` too large, `415` not a PNG,
`500` clipboard failure.

## Other endpoints

- `GET /v1/info` (no token): `{"v": 1, "name": "…", "app_version": "…"}`. Lets the
  phone check reachability and the pinned certificate before pairing.

## Security notes for version 1

- Anyone who can see the QR code within its 5-minute window can pair. That matches
  the plan's QR pairing model.
- Tokens are per phone and can be revoked from the desktop ("Forget paired phones").
- The TLS private key sits in the desktop's config folder with owner-only file
  permissions, not yet in the OS keychain. Moving it there is a follow-up.
- The server binds to all interfaces on the chosen port, so a host firewall prompt is
  expected on first run.
