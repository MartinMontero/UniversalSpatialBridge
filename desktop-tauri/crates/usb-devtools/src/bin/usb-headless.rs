//! Runs the desktop bridge without any window: prints the pairing QR payload (JSON)
//! and logs every drop. Handy on a headless box, in CI, or to test the iPhone app
//! before the Tauri app is built.
//!
//!   usb-headless [--config-dir DIR] [--name NAME] [--port PORT] [--no-paste] [--no-mdns]

use std::path::PathBuf;
use std::sync::Arc;

use bridge_core::{Bridge, BridgeConfig, SystemSink};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();

    let mut args = std::env::args().skip(1);
    let mut dir = std::env::temp_dir().join("usbridge-headless");
    let mut name = "UniversalSpatialBridge (headless)".to_string();
    let mut port = None;
    let mut paste = true;
    let mut mdns = true;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config-dir" => dir = PathBuf::from(args.next().ok_or("--config-dir needs a value")?),
            "--name" => name = args.next().ok_or("--name needs a value")?,
            "--port" => port = Some(args.next().ok_or("--port needs a value")?.parse()?),
            "--no-paste" => paste = false,
            "--no-mdns" => mdns = false,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }

    let mut cfg = BridgeConfig::new(dir, name);
    cfg.port = port;
    cfg.advertise_mdns = mdns;
    let bridge = Bridge::start(cfg, Arc::new(SystemSink::new()))?;
    bridge.set_auto_paste(paste)?;
    let mut events = bridge.subscribe();

    println!("{}", serde_json::to_string(&bridge.new_pairing_payload())?);
    eprintln!("Pairing payload above is valid for 5 minutes. Ctrl+C to stop.");

    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(ev) => eprintln!("event: {}", serde_json::to_string(&ev)?),
                Err(_) => continue,
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    bridge.shutdown();
    Ok(())
}
