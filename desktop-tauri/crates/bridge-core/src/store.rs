//! Paired phones and settings, kept as JSON in the config folder. Only the SHA-256 of
//! each phone's token is stored.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::Error;

const STATE_FILE: &str = "paired-devices.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Hex SHA-256 of the bearer token.
    pub token_sha256: String,
    pub paired_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub auto_paste: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { auto_paste: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    devices: Vec<Device>,
    #[serde(default)]
    settings: Settings,
}

#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    state: State,
}

pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Writes a file readable only by the current user (on Unix).
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let tmp = path.with_extension("tmp");
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

impl Store {
    pub fn load(dir: &Path) -> Result<Self, Error> {
        fs::create_dir_all(dir)?;
        let path = dir.join(STATE_FILE);
        let state = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { path, state })
    }

    fn save(&self) -> Result<(), Error> {
        write_private(&self.path, &serde_json::to_vec_pretty(&self.state)?)
    }

    pub fn devices(&self) -> &[Device] {
        &self.state.devices
    }

    pub fn settings(&self) -> &Settings {
        &self.state.settings
    }

    pub fn set_auto_paste(&mut self, on: bool) -> Result<(), Error> {
        self.state.settings.auto_paste = on;
        self.save()
    }

    pub fn add_device(&mut self, id: String, name: String, token: &str) -> Result<Device, Error> {
        let device = Device {
            id,
            name,
            token_sha256: token_hash(token),
            paired_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        };
        self.state.devices.push(device.clone());
        self.save()?;
        Ok(device)
    }

    pub fn forget_all(&mut self) -> Result<(), Error> {
        self.state.devices.clear();
        self.save()
    }

    /// Returns the device that owns `token`, comparing hashes in constant time.
    pub fn authenticate(&self, token: &str) -> Option<&Device> {
        let presented = token_hash(token);
        self.state
            .devices
            .iter()
            .find(|d| bool::from(d.token_sha256.as_bytes().ct_eq(presented.as_bytes())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_persist_and_authenticate() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::load(dir.path()).unwrap();
        s.add_device("d_1".into(), "Phone".into(), "secret").unwrap();
        let s = Store::load(dir.path()).unwrap();
        assert_eq!(s.authenticate("secret").unwrap().id, "d_1");
        assert!(s.authenticate("wrong").is_none());
        assert!(s.settings().auto_paste);
        let raw = std::fs::read_to_string(dir.path().join(STATE_FILE)).unwrap();
        assert!(!raw.contains("secret"), "token must not be stored in clear");
    }

    #[test]
    fn forget_all_revokes() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::load(dir.path()).unwrap();
        s.add_device("d_1".into(), "Phone".into(), "secret").unwrap();
        s.forget_all().unwrap();
        assert!(s.authenticate("secret").is_none());
    }
}
