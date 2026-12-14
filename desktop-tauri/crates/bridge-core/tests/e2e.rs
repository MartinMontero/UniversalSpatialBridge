//! End-to-end over real TLS sockets: pair like the phone does, then send a cutout.
//! The clipboard is replaced by a recording sink so the test runs headless.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

use bridge_core::client::request;
use bridge_core::sink::Rgba;
use bridge_core::{Bridge, BridgeConfig, ClickAt, DropResult, DropSink, Error, Event};

#[derive(Default)]
struct Recording {
    got: Mutex<Vec<(u32, u32, bool)>>,
}

impl DropSink for Recording {
    fn deliver(&self, rgba: Rgba, auto_paste: bool, _at: Option<ClickAt>) -> Result<DropResult, Error> {
        self.got.lock().unwrap().push((rgba.width, rgba.height, auto_paste));
        Ok(if auto_paste {
            DropResult::Pasted
        } else {
            DropResult::Copied
        })
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba([255, 0, 0, if x % 2 == 0 { 255 } else { 0 }]));
    let mut buf = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .unwrap();
    buf
}

fn start(dir: &std::path::Path, sink: Arc<Recording>) -> Bridge {
    let mut cfg = BridgeConfig::new(dir.to_path_buf(), "Test Desk");
    cfg.port = Some(0);
    cfg.bind = IpAddr::V4(Ipv4Addr::LOCALHOST);
    cfg.advertise_mdns = false;
    Bridge::start(cfg, sink).unwrap()
}

const H: &str = "127.0.0.1";

#[tokio::test]
async fn pair_then_drop() {
    let dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(Recording::default());
    let bridge = start(dir.path(), sink.clone());
    let mut events = bridge.subscribe();
    let port = bridge.port();
    let fp = bridge.fingerprint().to_string();

    // Wrong pin: the TLS handshake must fail.
    assert!(
        request(H, port, &"0".repeat(64), "GET", "/v1/info", &[], b"")
            .await
            .is_err()
    );

    let info = request(H, port, &fp, "GET", "/v1/info", &[], b"").await.unwrap();
    assert_eq!(info.status, 200);
    assert_eq!(info.json()["name"], "Test Desk");

    let payload = bridge.new_pairing_payload();
    assert_eq!(payload.fp, fp);
    let ct = [("Content-Type", "application/json")];

    let wrong = serde_json::json!({"code": "nope", "device_name": "Phone"}).to_string();
    assert_eq!(
        request(H, port, &fp, "POST", "/v1/pair", &ct, wrong.as_bytes())
            .await
            .unwrap()
            .status,
        401
    );

    let body = serde_json::json!({"code": payload.code, "device_name": "Test iPhone"}).to_string();
    let paired = request(H, port, &fp, "POST", "/v1/pair", &ct, body.as_bytes())
        .await
        .unwrap();
    assert_eq!(paired.status, 200, "{:?}", String::from_utf8_lossy(&paired.body));
    let token = paired.json()["token"].as_str().unwrap().to_string();
    assert!(matches!(events.recv().await.unwrap(), Event::Paired { device_name } if device_name == "Test iPhone"));

    // The code is single use.
    assert_eq!(
        request(H, port, &fp, "POST", "/v1/pair", &ct, body.as_bytes())
            .await
            .unwrap()
            .status,
        401
    );

    let auth = format!("Bearer {token}");
    let hdrs = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "image/png"),
        ("X-USB-Capture-Ms", "180"),
    ];
    let dropped = request(H, port, &fp, "POST", "/v1/drop", &hdrs, &png(40, 30))
        .await
        .unwrap();
    assert_eq!(dropped.status, 200, "{:?}", String::from_utf8_lossy(&dropped.body));
    let j = dropped.json();
    assert_eq!(j["result"], "pasted");
    assert_eq!((j["width"].as_u64(), j["height"].as_u64()), (Some(40), Some(30)));
    assert_eq!(sink.got.lock().unwrap().as_slice(), &[(40, 30, true)]);
    match events.recv().await.unwrap() {
        Event::Dropped { phone_ms, result, .. } => {
            assert_eq!(phone_ms, Some(180));
            assert_eq!(result, DropResult::Pasted);
        }
        e => panic!("unexpected {e:?}"),
    }

    // Auto-paste off: copied only.
    bridge.set_auto_paste(false).unwrap();
    let dropped = request(H, port, &fp, "POST", "/v1/drop", &hdrs, &png(4, 4))
        .await
        .unwrap();
    assert_eq!(dropped.json()["result"], "copied");

    // Not a PNG.
    let r = request(H, port, &fp, "POST", "/v1/drop", &hdrs, b"GIF89a-not-png")
        .await
        .unwrap();
    assert_eq!(r.status, 415);

    // No token / bad token.
    let r = request(
        H,
        port,
        &fp,
        "POST",
        "/v1/drop",
        &[("Content-Type", "image/png")],
        &png(2, 2),
    )
    .await
    .unwrap();
    assert_eq!(r.status, 401);
    let r = request(
        H,
        port,
        &fp,
        "POST",
        "/v1/drop",
        &[("Authorization", "Bearer x")],
        &png(2, 2),
    )
    .await
    .unwrap();
    assert_eq!(r.status, 401);

    // Revocation.
    bridge.forget_all_devices().unwrap();
    let r = request(H, port, &fp, "POST", "/v1/drop", &hdrs, &png(2, 2))
        .await
        .unwrap();
    assert_eq!(r.status, 401);

    bridge.shutdown();
}

#[tokio::test]
async fn rejects_oversized_body() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = start(dir.path(), Arc::new(Recording::default()));
    let fp = bridge.fingerprint().to_string();
    let payload = bridge.new_pairing_payload();
    let body = serde_json::json!({"code": payload.code, "device_name": "P"}).to_string();
    let paired = request(H, bridge.port(), &fp, "POST", "/v1/pair", &[], body.as_bytes())
        .await
        .unwrap();
    let auth = format!("Bearer {}", paired.json()["token"].as_str().unwrap());
    let big = vec![0u8; 33 * 1024 * 1024];
    let r = request(
        H,
        bridge.port(),
        &fp,
        "POST",
        "/v1/drop",
        &[("Authorization", &auth)],
        &big,
    )
    .await;
    // The server may answer 413 or cut the connection mid-upload; both refuse the body.
    if let Ok(r) = r {
        assert_eq!(r.status, 413);
    }
}

#[tokio::test]
async fn identity_and_pairings_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (fp, token) = {
        let bridge = start(dir.path(), Arc::new(Recording::default()));
        let fp = bridge.fingerprint().to_string();
        let payload = bridge.new_pairing_payload();
        let body = serde_json::json!({"code": payload.code, "device_name": "P"}).to_string();
        let paired = request(H, bridge.port(), &fp, "POST", "/v1/pair", &[], body.as_bytes())
            .await
            .unwrap();
        bridge.shutdown();
        (fp, paired.json()["token"].as_str().unwrap().to_string())
    };
    let sink = Arc::new(Recording::default());
    let bridge = start(dir.path(), sink.clone());
    assert_eq!(bridge.fingerprint(), fp);
    let auth = format!("Bearer {token}");
    let r = request(
        H,
        bridge.port(),
        &fp,
        "POST",
        "/v1/drop",
        &[("Authorization", &auth)],
        &png(5, 5),
    )
    .await
    .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(sink.got.lock().unwrap().len(), 1);
}
