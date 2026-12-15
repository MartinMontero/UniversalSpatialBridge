# shared-proto

Message and data formats shared between the phone apps, the desktop daemon, the cloud
workers and the plugins (capture payloads, pairing handshake, job status). Single
source of truth so each client generates its types from here rather than redefining
them.

Version 1 of the phone-to-desktop protocol (pairing, discovery, sending a cutout) is in
`PROTOCOL.md`. The Rust types live in `desktop-tauri/crates/bridge-core` and the Swift
types in `mobile-ios/BridgeKit`; a CI test runs the Swift client against the Rust
server so the two cannot drift apart unnoticed. Generating both from one schema is a
follow-up once there is more than one message type.
