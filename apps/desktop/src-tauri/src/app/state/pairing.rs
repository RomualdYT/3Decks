use super::Shared;
use rand::{RngExt, TryRng, rand_core::UnwrapErr, rngs::SysRng};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    net::IpAddr,
    path::PathBuf,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct CredentialFile {
    // Console name -> SHA-256 of the individual bearer token.
    devices: HashMap<String, String>,
}

fn persist_credentials(path: &PathBuf, credentials: &CredentialFile) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(credentials).map_err(|error| error.to_string())?;
    let temporary = path.with_extension(format!("{}.tmp", rand::random::<u64>()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|error| error.to_string())
}

pub(super) struct Pairing {
    pub(super) code: String,
    pub(super) by_ip: HashMap<IpAddr, Vec<Instant>>,
    pub(super) all: Vec<Instant>,
}

pub(super) fn new_code() -> String {
    format!("{:06}", UnwrapErr(SysRng).random_range(0..1_000_000))
}

impl Shared {
    pub fn paired_devices(&self) -> Vec<Value> {
        self.credentials
            .lock()
            .unwrap()
            .devices
            .keys()
            .map(|name| serde_json::json!({"id":name,"name":name,"created_at":"","last_seen":""}))
            .collect()
    }

    pub fn rotate_pairing(&self) -> String {
        let code = new_code();
        self.pairing.lock().unwrap().code = code.clone();
        self.update(|status| {
            status.pairing_code = code.clone();
            status.last_event = "Pairing code rotated".into();
        });
        code
    }

    pub fn revoke_device(&self, name: &str) -> Result<bool, String> {
        let mut credentials = self.credentials.lock().unwrap();
        if !credentials.devices.contains_key(name) {
            return Ok(false);
        }
        let mut next = CredentialFile {
            devices: credentials.devices.clone(),
        };
        next.devices.remove(name);
        persist_credentials(&self.credentials_path, &next)?;
        *credentials = next;
        drop(credentials);
        let _ = self.revoked.send(name.to_owned());
        self.update(|status| {
            status.last_event = format!("Console {name} revoked");
        });
        Ok(true)
    }

    pub fn authenticate(
        &self,
        token: Option<&str>,
        pair_code: Option<&str>,
        device: &str,
        peer: IpAddr,
    ) -> Result<Option<String>, &'static str> {
        if let Some(token) = token {
            let digest = hex::encode(Sha256::digest(token.as_bytes()));
            let credentials = self.credentials.lock().unwrap();
            if credentials
                .devices
                .get(device)
                .is_some_and(|saved| saved.as_bytes().ct_eq(digest.as_bytes()).into())
            {
                return Ok(None);
            }
        }

        let mut pairing = self.pairing.lock().unwrap();
        let now = Instant::now();
        pairing
            .all
            .retain(|at| now.duration_since(*at) < Duration::from_secs(60));
        let attempts = pairing.by_ip.entry(peer).or_default();
        attempts.retain(|at| now.duration_since(*at) < Duration::from_secs(60));
        if attempts.len() >= 5 || pairing.all.len() >= 30 {
            return Err("pairing_rate_limited");
        }
        pairing.by_ip.entry(peer).or_default().push(now);
        pairing.all.push(now);
        if pair_code.map(|code| code.as_bytes().ct_eq(pairing.code.as_bytes()).into()) != Some(true)
        {
            return Err("pairing_required");
        }

        let mut raw = [0_u8; 32];
        SysRng
            .try_fill_bytes(&mut raw)
            .map_err(|_| "entropy_unavailable")?;
        let issued = hex::encode(raw);
        let digest = hex::encode(Sha256::digest(issued.as_bytes()));
        let mut credentials = self.credentials.lock().unwrap();
        let mut next = CredentialFile {
            devices: credentials.devices.clone(),
        };
        next.devices.insert(device.to_string(), digest);
        persist_credentials(&self.credentials_path, &next).map_err(|_| "credential_store_error")?;
        *credentials = next;
        pairing.code = new_code();
        let new_code = pairing.code.clone();
        drop(credentials);
        drop(pairing);
        self.update(|status| {
            status.pairing_code = new_code;
            status.last_event = format!("Console {device} paired");
        });
        Ok(Some(issued))
    }
}
