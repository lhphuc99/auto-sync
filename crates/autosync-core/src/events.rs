//! Events pushed from the core to the UI.
use serde::Serialize;

use crate::types::{ClipItem, DeviceId, PeerInfo, TransferView};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    PeersChanged,
    PairRequest { session: String, peer: PeerInfo, code: String },
    PairResult { peer: DeviceId, ok: bool },
    ClipReceived { clip: ClipItem },
    ClipSent { clip: ClipItem },
    TransferOffer { transfer: TransferView },
    TransferProgress { transfer: TransferView },
    TransferDone { transfer: TransferView },
    DiscoveryChanged,
    ConfigChanged,
    /// User-visible warning (clip too large, clipboard errors, cert mismatch, ...).
    Warning { code: String, message: String },
}
