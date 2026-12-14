//! One-time pairing codes and the QR payload that carries them.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

pub const CODE_TTL: Duration = Duration::from_secs(5 * 60);

/// Contents of the pairing QR code (see shared-proto/PROTOCOL.md).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PairingPayload {
    pub v: u32,
    pub name: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub fp: String,
    pub code: String,
}

pub fn random_b64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

#[derive(Debug, Default)]
pub struct PairingCodes {
    current: Option<(String, Instant)>,
}

impl PairingCodes {
    /// Issues a fresh code and invalidates any earlier one.
    pub fn issue(&mut self) -> String {
        let code = random_b64(16);
        self.current = Some((code.clone(), Instant::now() + CODE_TTL));
        code
    }

    /// Accepts `code` once if it matches the live code and has not expired.
    pub fn redeem(&mut self, code: &str) -> bool {
        self.redeem_at(code, Instant::now())
    }

    fn redeem_at(&mut self, code: &str, now: Instant) -> bool {
        let ok = match &self.current {
            Some((live, expires)) => now < *expires && bool::from(live.as_bytes().ct_eq(code.as_bytes())),
            None => false,
        };
        if ok {
            self.current = None;
        }
        ok
    }

    pub fn expires_in(&self) -> Option<Duration> {
        self.current
            .as_ref()
            .map(|(_, exp)| exp.saturating_duration_since(Instant::now()))
    }
}

/// Renders the payload as an SVG QR code.
pub fn qr_svg(payload: &PairingPayload) -> String {
    let json = serde_json::to_string(payload).expect("payload serializes");
    let code = qrcode::QrCode::with_error_correction_level(json.as_bytes(), qrcode::EcLevel::M)
        .expect("payload fits in a QR code");
    code.render::<qrcode::render::svg::Color>()
        .min_dimensions(280, 280)
        .quiet_zone(true)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_single_use() {
        let mut p = PairingCodes::default();
        let c = p.issue();
        assert!(!p.redeem("nope"));
        assert!(p.redeem(&c));
        assert!(!p.redeem(&c));
    }

    #[test]
    fn new_code_invalidates_old() {
        let mut p = PairingCodes::default();
        let old = p.issue();
        let new = p.issue();
        assert!(!p.redeem(&old));
        assert!(p.redeem(&new));
    }

    #[test]
    fn code_expires() {
        let mut p = PairingCodes::default();
        let c = p.issue();
        assert!(!p.redeem_at(&c, Instant::now() + CODE_TTL + Duration::from_secs(1)));
    }

    #[test]
    fn qr_renders() {
        let svg = qr_svg(&PairingPayload {
            v: 1,
            name: "Desk".into(),
            hosts: vec!["192.168.1.20".into(), "10.0.0.5".into()],
            port: 47615,
            fp: "a".repeat(64),
            code: random_b64(16),
        });
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
    }
}
