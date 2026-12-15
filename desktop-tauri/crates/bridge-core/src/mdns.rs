//! Advertises the desktop on the local network as `_usbridge._tcp` so a paired phone
//! can find it again after the desktop's IP address changes.

use mdns_sd::{ServiceDaemon, ServiceInfo};

use crate::Error;

pub const SERVICE_TYPE: &str = "_usbridge._tcp.local.";

pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    pub fn start(instance_name: &str, fingerprint: &str, port: u16) -> Result<Self, Error> {
        let daemon = ServiceDaemon::new().map_err(|e| Error::Mdns(e.to_string()))?;
        let host = format!("usbridge-{}.local.", &fingerprint[..12]);
        let props = [("v", "1"), ("fp", fingerprint)];
        let info = ServiceInfo::new(SERVICE_TYPE, instance_name, &host, "", port, &props[..])
            .map_err(|e| Error::Mdns(e.to_string()))?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info).map_err(|e| Error::Mdns(e.to_string()))?;
        Ok(Self { daemon, fullname })
    }

    pub fn stop(self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}
