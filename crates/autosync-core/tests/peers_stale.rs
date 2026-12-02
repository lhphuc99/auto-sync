//! Regression: a reinstalled app gets a new device id at the same address; the
//! old identity must not stay listed next to the new one. Strangers that stop
//! announcing themselves drop off the list.
use std::net::SocketAddr;

use autosync_core::peers::{PeerRegistry, STRANGER_TTL_MS};
use autosync_core::{now_millis, Hello, PeerInfo, Platform};

fn hello(id: &str, name: &str) -> Hello {
    Hello { device_id: id.into(), name: name.into(), platform: Platform::Android, version: "1".into(), port: 47820, addresses: vec![] }
}

fn sa(s: &str) -> SocketAddr {
    s.parse().unwrap()
}

#[test]
fn new_identity_at_same_address_replaces_old_stranger() {
    let r = PeerRegistry::new();
    r.on_hello(sa("192.168.98.129:47820"), &hello("old", "LG V40"), "mdns");
    assert!(r.on_hello(sa("192.168.98.129:47820"), &hello("new", "LG V40"), "mdns"));
    let names: Vec<_> = r.snapshot().into_iter().map(|p| p.device_id).collect();
    assert_eq!(names, vec!["new".to_string()]);
    assert!(r.view("old").is_none(), "stranger with no address left is dropped");
}

#[test]
fn paired_device_keeps_entry_but_loses_taken_address() {
    let r = PeerRegistry::new();
    r.set_paired(PeerInfo { device_id: "old".into(), name: "LG V40".into(), platform: Platform::Android }, true);
    r.on_hello(sa("192.168.98.129:47820"), &hello("old", "LG V40"), "known");
    r.on_hello(sa("192.168.98.129:47820"), &hello("new", "LG V40"), "mdns");
    let old = r.view("old").unwrap();
    assert!(old.paired);
    assert!(!old.online, "its address now answers as another device");
    assert!(r.view("new").unwrap().online);
}

#[test]
fn strangers_expire_when_they_stop_announcing() {
    let r = PeerRegistry::new();
    r.on_hello(sa("192.168.98.50:47820"), &hello("x", "Phone"), "broadcast");
    let now = now_millis();
    assert_eq!(r.snapshot_at(now).len(), 1);
    assert!(r.snapshot_at(now + STRANGER_TTL_MS + 1).is_empty());
}

#[test]
fn paired_devices_never_expire_from_the_list() {
    let r = PeerRegistry::new();
    r.set_paired(PeerInfo { device_id: "p".into(), name: "Mac".into(), platform: Platform::Macos }, true);
    r.on_hello(sa("100.92.73.101:47820"), &hello("p", "Mac"), "known");
    assert_eq!(r.snapshot_at(now_millis() + STRANGER_TTL_MS * 10).len(), 1);
}
