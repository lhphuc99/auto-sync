//! Tailscale peers from `tailscale status --json` (desktop only; Android
//! learns Tailscale addresses through hello gossip instead).
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct TailscalePeer {
    pub host_name: String,
    /// MagicDNS name without the trailing dot.
    pub dns_name: String,
    pub os: String,
    pub ips: Vec<IpAddr>,
    pub online: bool,
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "Peer", default)]
    peer: Option<HashMap<String, RawPeer>>,
}

#[derive(Deserialize)]
struct RawPeer {
    #[serde(rename = "HostName", default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "TailscaleIPs", default)]
    ips: Option<Vec<IpAddr>>,
    #[serde(rename = "Online", default)]
    online: bool,
}

pub fn parse_tailscale_status(json: &str) -> Result<Vec<TailscalePeer>> {
    let st: Status = serde_json::from_str(json)?;
    let mut peers: Vec<TailscalePeer> = st
        .peer
        .unwrap_or_default()
        .into_values()
        .map(|p| TailscalePeer {
            host_name: p.host_name,
            dns_name: p.dns_name.trim_end_matches('.').to_string(),
            os: p.os,
            ips: p.ips.unwrap_or_default(),
            online: p.online,
        })
        .collect();
    peers.sort_by(|a, b| a.host_name.cmp(&b.host_name));
    Ok(peers)
}

/// Addresses to probe: every IP of every peer; online peers first, then IPv4
/// first. Peers marked offline are kept because Tailscale often reports idle
/// Android phones as offline while they still answer.
pub fn probe_targets(peers: &[TailscalePeer], port: u16) -> Vec<SocketAddr> {
    let mut v: Vec<(bool, bool, SocketAddr)> = peers
        .iter()
        .flat_map(|p| p.ips.iter().map(move |ip| (!p.online, !ip.is_ipv4(), SocketAddr::new(*ip, port))))
        .collect();
    v.sort_by_key(|(offline, v6, _)| (*offline, *v6));
    v.into_iter().map(|(_, _, a)| a).collect()
}

/// Candidate locations of the `tailscale` CLI.
fn cli_candidates() -> Vec<&'static str> {
    let mut c = vec!["tailscale"];
    if cfg!(target_os = "macos") {
        c.push("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
        c.push("/usr/local/bin/tailscale");
        c.push("/opt/homebrew/bin/tailscale");
    }
    if cfg!(target_os = "windows") {
        c.push(r"C:\Program Files\Tailscale\tailscale.exe");
    }
    c
}

/// Runs `tailscale status --json`. Errors when the CLI is missing or stopped.
pub async fn query_status() -> Result<Vec<TailscalePeer>> {
    if cfg!(target_os = "android") {
        return Err(anyhow!("tailscale CLI not available on Android"));
    }
    let mut last_err = anyhow!("tailscale CLI not found");
    for bin in cli_candidates() {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.args(["status", "--json"]).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        match tokio::time::timeout(Duration::from_secs(5), cmd.output()).await {
            Ok(Ok(out)) if out.status.success() => {
                return parse_tailscale_status(&String::from_utf8_lossy(&out.stdout));
            }
            Ok(Ok(out)) => last_err = anyhow!("tailscale status failed: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Ok(Err(e)) => last_err = anyhow!("{bin}: {e}"),
            Err(_) => last_err = anyhow!("tailscale status timed out"),
        }
    }
    Err(last_err)
}
