//! Probes every stored address of every paired device. Needs no multicast or
//! broadcast, so it works across VLANs and over Tailscale.
use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::future::join_all;

use super::{set_status, SourceState};
use crate::node::Inner;

pub async fn run(inner: Arc<Inner>) {
    loop {
        let peers = inner.store.peers();
        set_status(
            &inner,
            "known",
            SourceState::Running,
            Some(format!("Hỏi {} máy mỗi {} giây", peers.len(), inner.timing.probe_interval.as_secs().max(1))),
        );
        let mut checks = Vec::new();
        for p in peers {
            let mut addrs: BTreeSet<_> = p.known_addrs.iter().map(|k| k.addr).collect();
            addrs.extend(inner.registry.routes(&p.device_id));
            for a in addrs {
                let inner = inner.clone();
                let id = p.device_id.clone();
                checks.push(async move {
                    let _ = inner.probe(&id, a, "known").await;
                });
            }
        }
        join_all(checks).await;
        tokio::select! {
            _ = inner.cancel.cancelled() => return,
            _ = tokio::time::sleep(inner.timing.probe_interval) => {}
        }
    }
}
