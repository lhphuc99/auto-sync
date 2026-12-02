//! Device identity: a self-signed certificate; device_id = SHA-256 of it.
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use crate::types::DeviceId;

#[derive(Clone)]
pub struct Identity {
    pub device_id: DeviceId,
    pub cert_der: Vec<u8>,
    key_der: Vec<u8>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("device_id", &self.device_id).finish()
    }
}

impl Identity {
    /// Reads `<dir>/identity/{cert,key}.der`, creating them on first run.
    pub fn load_or_create(dir: &Path) -> Result<Identity> {
        let idir = dir.join("identity");
        let cert_path = idir.join("cert.der");
        let key_path = idir.join("key.der");
        if cert_path.exists() && key_path.exists() {
            let cert_der = fs::read(&cert_path).context("read cert")?;
            let key_der = fs::read(&key_path).context("read key")?;
            return Ok(Identity { device_id: fingerprint(&cert_der), cert_der, key_der });
        }
        fs::create_dir_all(&idir).context("create identity dir")?;
        let ck = rcgen::generate_simple_self_signed(vec!["autosync.local".to_string()])?;
        let cert_der = ck.cert.der().to_vec();
        let key_der = ck.signing_key.serialize_der();
        fs::write(&key_path, &key_der).context("write key")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
        }
        fs::write(&cert_path, &cert_der).context("write cert")?;
        Ok(Identity { device_id: fingerprint(&cert_der), cert_der, key_der })
    }

    /// PKCS#8 private key.
    pub fn key_der(&self) -> &[u8] {
        &self.key_der
    }
}

/// SHA-256 hex of a DER certificate.
pub fn fingerprint(cert_der: &[u8]) -> DeviceId {
    hex::encode(Sha256::digest(cert_der))
}
