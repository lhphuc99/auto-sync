use std::net::SocketAddr;

use autosync_core::peers::{PeerRegistry, OFFLINE_AFTER_FAILURES};
use autosync_core::{Hello, PeerInfo, Platform, Via};

fn hello(id: &str) -> Hello {
    Hello {
        device_id: id.into(),
        name: format!("dev-{id}"),
        platform: Platform::Macos,
        version: "1".into(),
        port: 47820,
        addresses: vec![],
    }
}

fn sa(s: &str) -> SocketAddr {
    s.parse().unwrap()
}

fn info(id: &str) -> PeerInfo {
    PeerInfo { device_id: id.into(), name: format!("dev-{id}"), platform: Platform::Macos }
}

#[test]
fn hello_marks_peer_online_with_route() {
    let r = PeerRegistry::new();
    assert!(r.on_hello(sa("192.168.1.5:47820"), &hello("a"), "mdns"), "first sighting is a change");
    let v = r.view("a").unwrap();
    assert!(v.online);
    assert!(!v.paired);
    assert_eq!(v.via, Some(Via::Lan));
    assert_eq!(v.addr, Some(sa("192.168.1.5:47820")));
    assert_eq!(v.source.as_deref(), Some("mdns"));
    assert!(v.last_seen.is_some());
    assert!(r.is_online("a"));
}

#[test]
fn lan_is_preferred_over_tailscale() {
    let r = PeerRegistry::new();
    r.on_hello(sa("100.92.73.101:47820"), &hello("a"), "tailscale");
    assert_eq!(r.best_addr("a"), Some(sa("100.92.73.101:47820")));
    assert_eq!(r.view("a").unwrap().via, Some(Via::Tailscale));
    r.on_hello(sa("192.168.98.40:47820"), &hello("a"), "broadcast");
    assert_eq!(r.best_addr("a"), Some(sa("192.168.98.40:47820")));
    assert_eq!(r.view("a").unwrap().via, Some(Via::Lan));
    // Tailscale seen again later: LAN still wins.
    r.on_hello(sa("100.92.73.101:47820"), &hello("a"), "tailscale");
    assert_eq!(r.best_addr("a"), Some(sa("192.168.98.40:47820")));
}

#[test]
fn offline_only_after_three_consecutive_failures() {
    let r = PeerRegistry::new();
    let addr = sa("192.168.1.5:47820");
    r.on_hello(addr, &hello("a"), "known");
    assert_eq!(OFFLINE_AFTER_FAILURES, 3);
    assert!(!r.on_probe_failed("a", addr));
    assert!(!r.on_probe_failed("a", addr));
    assert!(r.is_online("a"), "two failures are not enough");
    assert!(r.on_probe_failed("a", addr), "third failure flips to offline");
    assert!(!r.is_online("a"));
    assert_eq!(r.best_addr("a"), None);
    assert!(r.on_hello(addr, &hello("a"), "known"), "back online is a change");
    assert!(r.is_online("a"));
}

#[test]
fn a_success_resets_the_failure_count() {
    let r = PeerRegistry::new();
    let addr = sa("192.168.1.5:47820");
    r.on_hello(addr, &hello("a"), "known");
    r.on_probe_failed("a", addr);
    r.on_probe_failed("a", addr);
    r.on_hello(addr, &hello("a"), "known");
    r.on_probe_failed("a", addr);
    r.on_probe_failed("a", addr);
    assert!(r.is_online("a"));
}

#[test]
fn falls_back_to_tailscale_when_lan_dies() {
    let r = PeerRegistry::new();
    let lan = sa("192.168.1.5:47820");
    let ts = sa("100.70.1.2:47820");
    r.on_hello(lan, &hello("a"), "mdns");
    r.on_hello(ts, &hello("a"), "tailscale");
    for _ in 0..3 {
        r.on_probe_failed("a", lan);
    }
    assert!(r.is_online("a"));
    assert_eq!(r.best_addr("a"), Some(ts));
    assert_eq!(r.view("a").unwrap().via, Some(Via::Tailscale));
}

#[test]
fn paired_peers_stay_listed_when_offline_strangers_do_not() {
    let r = PeerRegistry::new();
    r.set_paired(info("p"), true);
    r.on_hello(sa("192.168.1.9:47820"), &hello("s"), "broadcast");
    let addr = sa("192.168.1.9:47820");
    for _ in 0..3 {
        r.on_probe_failed("s", addr);
    }
    let snap = r.snapshot();
    let p = snap.iter().find(|v| v.device_id == "p").expect("paired peer listed");
    assert!(p.paired);
    assert!(!p.online);
    assert!(snap.iter().all(|v| v.device_id != "s"), "offline stranger hidden");
}

#[test]
fn routes_lists_every_known_address() {
    let r = PeerRegistry::new();
    r.on_hello(sa("192.168.1.5:47820"), &hello("a"), "mdns");
    r.on_hello(sa("100.70.1.2:47820"), &hello("a"), "tailscale");
    let mut routes = r.routes("a");
    routes.sort();
    assert_eq!(routes, vec![sa("100.70.1.2:47820"), sa("192.168.1.5:47820")]);
    r.forget("a");
    assert!(r.view("a").is_none());
}
