//! Pairing: Bluetooth-style numeric comparison and the QR payload.
//!
//! Both devices show `pair_code(fp_a, fp_b)`; a man in the middle would have a
//! different certificate, hence a different code on at least one screen.
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;

use anyhow::{anyhow, bail, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use crate::types::{DeviceId, Hello, PeerInfo};

const QR_PREFIX: &str = "autosync:pair:";

/// Six digits derived from both fingerprints (order independent).
pub fn pair_code(a: &str, b: &str) -> String {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let mut h = Sha256::new();
    h.update(lo.as_bytes());
    h.update(b"|");
    h.update(hi.as_bytes());
    let d = h.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
    format!("{n:06}")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairQr {
    #[serde(rename = "d")]
    pub device_id: DeviceId,
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "a")]
    pub addresses: Vec<SocketAddr>,
}

pub fn encode_qr(q: &PairQr) -> String {
    let json = serde_json::to_vec(q).expect("serializable");
    format!("{QR_PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
}

pub fn decode_qr(s: &str) -> Result<PairQr> {
    let Some(rest) = s.trim().strip_prefix(QR_PREFIX) else { bail!("not an AutoSync QR code") };
    let json = URL_SAFE_NO_PAD.decode(rest).map_err(|e| anyhow!("bad QR payload: {e}"))?;
    let q: PairQr = serde_json::from_slice(&json)?;
    if q.device_id.len() != 64 || q.addresses.is_empty() {
        bail!("incomplete QR payload");
    }
    Ok(q)
}

/// Returned to the requesting side: show `code` until the result event arrives.
#[derive(Debug, Clone, Serialize)]
pub struct PairSession {
    pub peer: PeerInfo,
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PairRequestBody {
    pub hello: Hello,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PairResponseBody {
    pub accepted: bool,
    pub hello: Option<Hello>,
}

/// Incoming requests waiting for the user's answer.
#[derive(Default)]
pub struct PendingPairs {
    waiting: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl PendingPairs {
    pub fn open(&self) -> (String, oneshot::Receiver<bool>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().insert(id.clone(), tx);
        (id, rx)
    }

    pub fn answer(&self, session: &str, accept: bool) -> bool {
        match self.waiting.lock().unwrap().remove(session) {
            Some(tx) => tx.send(accept).is_ok(),
            None => false,
        }
    }

    pub fn close(&self, session: &str) {
        self.waiting.lock().unwrap().remove(session);
    }
}
