//! Command-line stand-in for the phone app.
//!
//!   usb-send pair '<pairing JSON from the QR code>' [--state FILE] [--name NAME]
//!   usb-send drop IMAGE.png [--state FILE] [--frame FRAME.jpg|png] [--point X,Y]
//!   usb-send aim [--state FILE]          (tell the desktop the phone is about to point)
//!
//! With --frame, the cutout is pasted where FRAME's reticle (--point, default the
//! centre) points on the screen, found by screen matching or with the markers.
//!
//! `pair` redeems the one-time code and saves the desktop's address, fingerprint and
//! this client's token to the state file (default ./usb-send-state.json, owner-only).

use std::path::PathBuf;
use std::time::Instant;

use bridge_core::PairingPayload;
use bridge_core::client::request;

fn usage() -> ! {
    eprintln!(
        "usage:\n  usb-send pair '<pairing JSON>' [--state FILE] [--name NAME]\n  usb-send drop IMAGE.png [--state FILE]"
    );
    std::process::exit(2)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || (args[0] != "aim" && args.len() < 2) {
        usage();
    }
    let mut state = PathBuf::from("usb-send-state.json");
    let mut name = "usb-send".to_string();
    let mut frame: Option<PathBuf> = None;
    let mut point: Option<String> = None;
    let mut i = if args[0] == "aim" { 1 } else { 2 };
    while i < args.len() {
        match args[i].as_str() {
            "--state" => state = PathBuf::from(args.get(i + 1).ok_or("--state needs a value")?),
            "--name" => name = args.get(i + 1).ok_or("--name needs a value")?.clone(),
            "--frame" => frame = Some(PathBuf::from(args.get(i + 1).ok_or("--frame needs a value")?)),
            "--point" => point = Some(args.get(i + 1).ok_or("--point needs a value")?.clone()),
            _ => usage(),
        }
        i += 2;
    }

    match args[0].as_str() {
        "pair" => {
            let p: PairingPayload = serde_json::from_str(&args[1])?;
            let body = serde_json::json!({ "code": p.code, "device_name": name }).to_string();
            let mut last_err = None;
            for host in &p.hosts {
                match request(
                    host,
                    p.port,
                    &p.fp,
                    "POST",
                    "/v1/pair",
                    &[("Content-Type", "application/json")],
                    body.as_bytes(),
                )
                .await
                {
                    Ok(r) if r.status == 200 => {
                        let j = r.json();
                        let saved = serde_json::json!({
                            "host": host, "port": p.port, "fp": p.fp, "name": p.name,
                            "token": j["token"], "device_id": j["device_id"],
                        });
                        bridge_core::store::write_private(&state, serde_json::to_string_pretty(&saved)?.as_bytes())?;
                        println!("paired with {} at {host}:{}", p.name, p.port);
                        return Ok(());
                    }
                    Ok(r) => {
                        return Err(
                            format!("pairing refused ({}): {}", r.status, String::from_utf8_lossy(&r.body)).into(),
                        );
                    }
                    Err(e) => last_err = Some(format!("{host}: {e}")),
                }
            }
            Err(format!("no host reachable; last error: {}", last_err.unwrap_or_default()).into())
        }
        "aim" => {
            let s: serde_json::Value = serde_json::from_slice(&std::fs::read(&state)?)?;
            let auth = format!("Bearer {}", s["token"].as_str().ok_or("state file has no token")?);
            let host = s["host"].as_str().ok_or("state file has no host")?;
            let port = s["port"].as_u64().ok_or("state file has no port")? as u16;
            let fp = s["fp"].as_str().ok_or("state file has no fp")?;
            let r = request(
                host,
                port,
                fp,
                "POST",
                "/v1/aim/start",
                &[("Authorization", &auth)],
                b"",
            )
            .await?;
            println!("{}: {}", r.status, String::from_utf8_lossy(&r.body));
            if r.status == 200 {
                Ok(())
            } else {
                Err("aim refused".into())
            }
        }
        "drop" => {
            let s: serde_json::Value = serde_json::from_slice(&std::fs::read(&state)?)?;
            let png = std::fs::read(&args[1])?;
            let auth = format!("Bearer {}", s["token"].as_str().ok_or("state file has no token")?);
            let host = s["host"].as_str().ok_or("state file has no host")?;
            let port = s["port"].as_u64().ok_or("state file has no port")? as u16;
            let fp = s["fp"].as_str().ok_or("state file has no fp")?;
            let t = Instant::now();
            let (content_type, body) = match &frame {
                None => ("image/png".to_string(), png),
                Some(f) => {
                    let frame_bytes = std::fs::read(f)?;
                    let mut parts: Vec<(&str, &str, &[u8])> = vec![
                        ("cutout", "image/png", &png),
                        ("frame", "application/octet-stream", &frame_bytes),
                    ];
                    if let Some(p) = &point {
                        parts.push(("point", "text/plain", p.as_bytes()));
                    }
                    bridge_core::client::multipart(&parts)
                }
            };
            let r = request(
                host,
                port,
                fp,
                "POST",
                "/v1/drop",
                &[("Authorization", &auth), ("Content-Type", &content_type)],
                &body,
            )
            .await?;
            println!(
                "{} in {} ms: {}",
                r.status,
                t.elapsed().as_millis(),
                String::from_utf8_lossy(&r.body)
            );
            if r.status == 200 {
                Ok(())
            } else {
                Err("drop refused".into())
            }
        }
        _ => usage(),
    }
}
