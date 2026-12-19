//! Core of the UniversalSpatialBridge desktop app, without any UI: the TLS identity,
//! pairing, the HTTPS API the phone calls, mDNS advertising, and the clipboard drop.
//! The Tauri app in `desktop-tauri/src-tauri` wraps this; tests drive it directly.

pub mod capture;
pub mod client;
pub mod identity;
pub mod locate;
pub mod mdns;
pub mod pairing;
mod server;
pub mod sink;
pub mod store;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

pub use identity::Identity;
pub use pairing::PairingPayload;
pub use server::Overlay;
pub use sink::{ClickAt, DropResult, DropSink, SystemSink};
pub use store::Device;

/// Port tried first; if taken, the OS picks one and the QR code carries it.
pub const DEFAULT_PORT: u16 = 47615;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("tls: {0}")]
    Tls(String),
    #[error("mdns: {0}")]
    Mdns(String),
    #[error("clipboard: {0}")]
    Clipboard(String),
    #[error("body is not a PNG")]
    NotPng,
}

/// Things the UI may want to show.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Paired {
        device_name: String,
    },
    Dropped {
        device_name: String,
        result: DropResult,
        width: u32,
        height: u32,
        desktop_ms: u64,
        phone_ms: Option<u64>,
        located: Option<locate::Location>,
    },
}

pub struct BridgeConfig {
    /// Where the certificate, key and paired devices live.
    pub config_dir: PathBuf,
    /// Shown on the phone and used as the mDNS instance name.
    pub name: String,
    pub app_version: String,
    /// `None` tries [`DEFAULT_PORT`] then falls back to any free port.
    pub port: Option<u16>,
    pub bind: IpAddr,
    pub advertise_mdns: bool,
    /// Shows the pointing markers; `None` means drops always go to the cursor.
    pub overlay: Option<Arc<dyn Overlay>>,
    /// Screenshots for locating the phone's view without markers (needs `overlay` for
    /// the monitor list). `None` means markers only.
    pub capture: Option<Arc<dyn locate::screen::ScreenCapture>>,
}

impl BridgeConfig {
    pub fn new(config_dir: PathBuf, name: impl Into<String>) -> Self {
        Self {
            config_dir,
            name: name.into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            port: None,
            bind: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            advertise_mdns: true,
            overlay: None,
            capture: None,
        }
    }
}

pub struct Bridge {
    shared: Arc<server::Shared>,
    identity: Identity,
    port: u16,
    handle: axum_server::Handle<SocketAddr>,
    mdns: Mutex<Option<mdns::Advertiser>>,
}

fn bind(addr: IpAddr, port: Option<u16>) -> std::io::Result<TcpListener> {
    let listener = match port {
        Some(p) => TcpListener::bind(SocketAddr::new(addr, p))?,
        None => TcpListener::bind(SocketAddr::new(addr, DEFAULT_PORT))
            .or_else(|_| TcpListener::bind(SocketAddr::new(addr, 0)))?,
    };
    listener.set_nonblocking(true)?;
    Ok(listener)
}

impl Bridge {
    /// Starts the HTTPS server (and mDNS advertising) on the current Tokio runtime.
    pub fn start(config: BridgeConfig, sink: Arc<dyn DropSink>) -> Result<Self, Error> {
        let identity = Identity::load_or_create(&config.config_dir)?;
        let store = store::Store::load(&config.config_dir)?;
        let (events, _) = broadcast::channel(64);
        let shared = Arc::new(server::Shared {
            name: config.name.clone(),
            app_version: config.app_version.clone(),
            store: Mutex::new(store),
            codes: Mutex::new(pairing::PairingCodes::default()),
            sink,
            events,
            overlay: config.overlay.clone(),
            aim: Mutex::new(None),
            capture: config.capture.clone(),
            screens: Mutex::new(None),
        });

        let listener = bind(config.bind, config.port)?;
        let port = listener.local_addr()?.port();
        let tls = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(identity.server_config()?));
        let handle = axum_server::Handle::new();
        let server = axum_server::from_tcp_rustls(listener, tls)?.handle(handle.clone());
        let app = server::router(shared.clone());
        tokio::spawn(async move {
            if let Err(e) = server.serve(app.into_make_service()).await {
                tracing::error!("server stopped: {e}");
            }
        });

        let mdns = if config.advertise_mdns {
            match mdns::Advertiser::start(&config.name, &identity.fingerprint, port) {
                Ok(a) => Some(a),
                Err(e) => {
                    tracing::warn!("mDNS advertising unavailable, phones will use saved addresses: {e}");
                    None
                }
            }
        } else {
            None
        };

        tracing::info!(port, fingerprint = %identity.fingerprint, "bridge listening");
        Ok(Self {
            shared,
            identity,
            port,
            handle,
            mdns: Mutex::new(mdns),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn fingerprint(&self) -> &str {
        &self.identity.fingerprint
    }

    pub fn name(&self) -> &str {
        &self.shared.name
    }

    /// Issues a fresh one-time code and returns what the QR code should contain.
    pub fn new_pairing_payload(&self) -> PairingPayload {
        let code = self.shared.codes.lock().expect("codes lock").issue();
        PairingPayload {
            v: 1,
            name: self.shared.name.clone(),
            hosts: lan_ipv4_addresses(),
            port: self.port,
            fp: self.identity.fingerprint.clone(),
            code,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.shared.events.subscribe()
    }

    pub fn devices(&self) -> Vec<Device> {
        self.shared.store.lock().expect("store lock").devices().to_vec()
    }

    pub fn forget_all_devices(&self) -> Result<(), Error> {
        self.shared.store.lock().expect("store lock").forget_all()
    }

    pub fn auto_paste(&self) -> bool {
        self.shared.store.lock().expect("store lock").settings().auto_paste
    }

    pub fn set_auto_paste(&self, on: bool) -> Result<(), Error> {
        self.shared.store.lock().expect("store lock").set_auto_paste(on)
    }

    pub fn shutdown(&self) {
        self.handle.shutdown();
        if let Some(a) = self.mdns.lock().expect("mdns lock").take() {
            a.stop();
        }
    }
}

/// IPv4 addresses a phone on the same network can try, best first.
///
/// The address of the interface that carries the default route comes first: that is
/// almost always the Wi-Fi or Ethernet the phone shares. Virtual adapters (WSL,
/// Hyper-V, Docker, VirtualBox, VMware) are left out: a phone can never reach them, and
/// each one it tries costs it a connection timeout before it reaches the real address.
pub fn lan_ipv4_addresses() -> Vec<String> {
    let ifaces = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) => Some((i.name, v4)),
            _ => None,
        })
        .collect();
    order_addresses(ifaces, default_route_ipv4())
}

/// The local address the OS would use to reach the internet. Connecting a UDP socket
/// only picks a route: no packet is sent, and it works offline as long as there is a
/// default route (a phone hotspot without data still has one).
fn default_route_ipv4() -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    sock.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_unspecified() && !v4.is_loopback() => Some(v4),
        _ => None,
    }
}

/// Adapter names, lower-cased, that belong to virtual machines and containers.
const VIRTUAL_ADAPTER_MARKERS: &[&str] = &[
    "vethernet",
    "wsl",
    "hyper-v",
    "virtualbox",
    "vbox",
    "vmware",
    "vmnet",
    "docker",
    "veth",
    "virbr",
    "br-",
];

fn is_virtual_adapter(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    VIRTUAL_ADAPTER_MARKERS.iter().any(|m| name.contains(m))
}

fn order_addresses(ifaces: Vec<(String, Ipv4Addr)>, primary: Option<Ipv4Addr>) -> Vec<String> {
    let mut addrs: Vec<Ipv4Addr> = ifaces
        .into_iter()
        .filter(|(name, ip)| {
            !ip.is_loopback() && !ip.is_link_local() && (Some(*ip) == primary || !is_virtual_adapter(name))
        })
        .map(|(_, ip)| ip)
        .collect();
    addrs.sort_by_key(|a| (Some(*a) != primary, !a.is_private(), *a));
    addrs.dedup();
    addrs.into_iter().map(|a| a.to_string()).collect()
}

#[cfg(test)]
mod address_tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn drops_wsl_and_puts_default_route_first() {
        // NobleSteed on a home network: the WSL adapter sorted first and cost the phone
        // a 3 s timeout before it tried the real Wi-Fi address.
        let ifaces = vec![
            ("vEthernet (WSL (Hyper-V firewall))".to_string(), ip("172.30.224.1")),
            ("Wi-Fi".to_string(), ip("192.168.0.56")),
            ("Local Area Connection* 10".to_string(), ip("169.254.38.141")),
        ];
        assert_eq!(order_addresses(ifaces, Some(ip("192.168.0.56"))), vec!["192.168.0.56"]);
    }

    #[test]
    fn default_route_first_even_when_it_sorts_later() {
        let ifaces = vec![
            ("Ethernet 2".to_string(), ip("10.0.0.7")),
            ("Wi-Fi".to_string(), ip("192.168.1.20")),
        ];
        assert_eq!(
            order_addresses(ifaces, Some(ip("192.168.1.20"))),
            vec!["192.168.1.20", "10.0.0.7"]
        );
    }

    #[test]
    fn without_a_default_route_private_addresses_come_first() {
        let ifaces = vec![
            ("tailscale0".to_string(), ip("100.64.1.2")),
            ("wlan0".to_string(), ip("192.168.43.5")),
            ("docker0".to_string(), ip("172.17.0.1")),
        ];
        assert_eq!(order_addresses(ifaces, None), vec!["192.168.43.5", "100.64.1.2"]);
    }

    #[test]
    fn keeps_a_virtual_adapter_that_carries_the_default_route() {
        let ifaces = vec![("vEthernet (External Switch)".to_string(), ip("192.168.0.9"))];
        assert_eq!(order_addresses(ifaces, Some(ip("192.168.0.9"))), vec!["192.168.0.9"]);
    }
}
