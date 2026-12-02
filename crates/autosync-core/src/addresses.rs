//! Addresses of this device, advertised in hello/broadcast so peers (and
//! Android, which cannot run the `tailscale` CLI) learn every route to us.
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::types::Via;

/// Interface name prefixes that never lead to another device of the user.
const IGNORED_IFACES: &[&str] = &["docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "cni", "flannel", "lxc", "incusbr", "podman", "rmnet", "ccmni", "dummy"];

/// Keeps usable addresses, LAN first, then Tailscale (IPv4 before IPv6).
pub fn filter_ips(ifaces: Vec<(String, IpAddr)>) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = Vec::new();
    for (name, ip) in ifaces {
        if IGNORED_IFACES.iter().any(|p| name.starts_with(p)) || !usable(ip) || out.contains(&ip) {
            continue;
        }
        out.push(ip);
    }
    out.sort_by_key(|ip| (Via::of(*ip) == Via::Tailscale, ip.is_ipv6()));
    out
}

fn usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified() && !v4.is_multicast(),
        IpAddr::V6(v6) => {
            // Only Tailscale IPv6: other v6 (SLAAC, link-local) changes too often to be useful.
            Via::of(ip) == Via::Tailscale && !v6.is_loopback()
        }
    }
}

/// Addresses of this device right now.
pub fn local_ips() -> Vec<IpAddr> {
    let ifaces = if_addrs::get_if_addrs().unwrap_or_default();
    filter_ips(ifaces.into_iter().map(|i| (i.name.clone(), i.ip())).collect())
}

pub fn advertised(port: u16) -> Vec<SocketAddr> {
    local_ips().into_iter().map(|ip| SocketAddr::new(ip, port)).collect()
}

/// Directed broadcast address of each LAN IPv4 subnet (Tailscale excluded).
pub fn broadcast_targets() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = &i.addr {
            let ip = IpAddr::V4(v4.ip);
            if IGNORED_IFACES.iter().any(|p| i.name.starts_with(p)) || !usable(ip) || Via::of(ip) == Via::Tailscale {
                continue;
            }
            let b = v4.broadcast.unwrap_or_else(|| subnet_broadcast(v4.ip, v4.netmask));
            if !out.contains(&b) {
                out.push(b);
            }
        }
    }
    out
}

pub fn subnet_broadcast(ip: Ipv4Addr, mask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) | !u32::from(mask))
}
