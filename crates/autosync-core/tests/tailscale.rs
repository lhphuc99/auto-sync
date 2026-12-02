use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use autosync_core::addresses::{advertised, filter_ips, subnet_broadcast};
use autosync_core::discovery::tailscale::{parse_tailscale_status, probe_targets};

const FIXTURE: &str = include_str!("fixtures/tailscale-status.json");

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn parses_peers_and_skips_self() {
    let peers = parse_tailscale_status(FIXTURE).unwrap();
    assert_eq!(peers.len(), 4);
    assert!(peers.iter().all(|p| p.host_name != "my-linux"));
    let mac = peers.iter().find(|p| p.host_name == "macbook").unwrap();
    assert!(mac.online);
    assert_eq!(mac.dns_name, "macbook.example-tailnet.ts.net");
    assert_eq!(mac.ips, vec![ip("100.92.73.101"), ip("fd7a:115c:a1e0::bb02")]);
    let win = peers.iter().find(|p| p.host_name == "window-pc").unwrap();
    assert!(!win.online);
}

#[test]
fn targets_are_all_peers_online_first_ipv4_first() {
    let peers = parse_tailscale_status(FIXTURE).unwrap();
    let t = probe_targets(&peers, 47820);
    let s: Vec<String> = t.iter().map(|a| a.to_string()).collect();
    assert!(s.contains(&"100.92.73.101:47820".to_string()));
    assert!(s.contains(&"100.114.237.34:47820".to_string()));
    // Tailscale often reports idle Android phones as offline while they still
    // answer, so "offline" peers are probed too, after the online ones.
    let offline_pos = s.iter().position(|x| x.starts_with("100.102.180.14")).expect("offline peers probed");
    assert!(s.iter().position(|x| x == "100.114.237.34:47820").unwrap() < offline_pos);
    let v4_pos = s.iter().position(|x| x == "100.92.73.101:47820").unwrap();
    let v6_pos = s.iter().position(|x| x.contains("bb02")).unwrap();
    assert!(v4_pos < v6_pos);
}

#[test]
fn garbage_status_is_an_error_not_a_panic() {
    assert!(parse_tailscale_status("not json").is_err());
    assert_eq!(parse_tailscale_status(r#"{"BackendState":"Stopped"}"#).unwrap().len(), 0);
}

#[test]
fn interface_filter_keeps_lan_and_tailscale_drops_noise() {
    let ifaces = vec![
        ("lo".to_string(), ip("127.0.0.1")),
        ("lo".to_string(), ip("::1")),
        ("wlan0".to_string(), ip("192.168.98.176")),
        ("wlan0".to_string(), ip("fe80::1234")),
        ("tun0".to_string(), ip("100.114.237.34")),
        ("tailscale0".to_string(), ip("fd7a:115c:a1e0::bb02")),
        ("docker0".to_string(), ip("172.17.0.1")),
        ("veth12ab".to_string(), ip("172.18.0.1")),
        ("eth0".to_string(), ip("169.254.10.10")),
    ];
    let kept = filter_ips(ifaces);
    assert_eq!(kept, vec![ip("192.168.98.176"), ip("100.114.237.34"), ip("fd7a:115c:a1e0::bb02")]);
}

#[test]
fn advertised_addresses_carry_the_port() {
    let a = advertised(47821);
    assert!(a.iter().all(|s| s.port() == 47821));
    assert!(a.iter().all(|s| !s.ip().is_loopback()));
    let _: Vec<SocketAddr> = a;
}

#[test]
fn subnet_broadcast_address() {
    assert_eq!(
        subnet_broadcast(Ipv4Addr::new(192, 168, 98, 176), Ipv4Addr::new(255, 255, 255, 0)),
        Ipv4Addr::new(192, 168, 98, 255)
    );
    assert_eq!(
        subnet_broadcast(Ipv4Addr::new(10, 1, 2, 3), Ipv4Addr::new(255, 255, 0, 0)),
        Ipv4Addr::new(10, 1, 255, 255)
    );
}
