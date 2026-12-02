use std::net::SocketAddr;

use autosync_core::store::{Store, MAX_KNOWN_ADDRS};
use autosync_core::{ClipContent, ClipItem, Config, KnownAddr, PairedPeer, Platform, Via};

fn peer(id: &str) -> PairedPeer {
    PairedPeer {
        device_id: id.to_string(),
        name: format!("dev-{id}"),
        platform: Platform::Android,
        cert_der: vec![1, 2, 3, 4],
        known_addrs: vec![],
        paired_at: 1,
    }
}

fn ka(s: &str, t: i64) -> KnownAddr {
    let addr: SocketAddr = s.parse().unwrap();
    KnownAddr { addr, via: Via::of(addr.ip()), last_ok: Some(t) }
}

fn text(origin: &str, t: &str) -> ClipItem {
    ClipItem::new(origin.into(), ClipContent::Text { text: t.into() })
}

#[test]
fn fresh_store_has_default_config_and_saves_changes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    assert_eq!(s.config(), Config::default());
    let mut c = s.config();
    c.device_name = "renamed".into();
    c.clipboard_sync = false;
    s.save_config(&c).unwrap();
    assert_eq!(s.config().device_name, "renamed");
    drop(s);
    let s2 = Store::open(dir.path()).unwrap();
    assert_eq!(s2.config().device_name, "renamed");
    assert!(!s2.config().clipboard_sync);
    assert!(dir.path().join("config.json").exists());
}

#[test]
fn paired_peers_persist_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.upsert_peer(peer("aa")).unwrap();
    s.upsert_peer(peer("bb")).unwrap();
    let mut renamed = peer("aa");
    renamed.name = "new-name".into();
    s.upsert_peer(renamed).unwrap();
    drop(s);

    let s = Store::open(dir.path()).unwrap();
    let ps = s.peers();
    assert_eq!(ps.len(), 2);
    assert_eq!(s.peer("aa").unwrap().name, "new-name");
    assert_eq!(s.peer("aa").unwrap().cert_der, vec![1, 2, 3, 4]);
    s.remove_peer("aa").unwrap();
    drop(s);
    let s = Store::open(dir.path()).unwrap();
    assert!(s.peer("aa").is_none());
    assert!(s.peer("bb").is_some());
    assert!(dir.path().join("peers.json").exists());
}

#[test]
fn known_addresses_merge_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.upsert_peer(peer("aa")).unwrap();
    s.remember_addrs("aa", &[ka("192.168.1.2:47820", 1), ka("100.70.0.1:47820", 1)]).unwrap();
    s.remember_addrs("aa", &[ka("10.0.0.9:47820", 5), ka("192.168.1.2:47820", 5)]).unwrap();
    let addrs: Vec<String> = s.peer("aa").unwrap().known_addrs.iter().map(|k| k.addr.to_string()).collect();
    assert_eq!(addrs, vec!["10.0.0.9:47820", "192.168.1.2:47820", "100.70.0.1:47820"]);
    assert_eq!(s.peer("aa").unwrap().known_addrs[2].via, Via::Tailscale);
}

#[test]
fn known_addresses_are_capped_at_16() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.upsert_peer(peer("aa")).unwrap();
    for i in 0..20 {
        s.remember_addrs("aa", &[ka(&format!("192.168.1.{i}:47820"), i)]).unwrap();
    }
    let p = s.peer("aa").unwrap();
    assert_eq!(MAX_KNOWN_ADDRS, 16);
    assert_eq!(p.known_addrs.len(), 16);
    assert_eq!(p.known_addrs[0].addr.to_string(), "192.168.1.19:47820");
    drop(s);
    let s = Store::open(dir.path()).unwrap();
    assert_eq!(s.peer("aa").unwrap().known_addrs.len(), 16);
}

#[test]
fn remembering_addresses_of_unknown_peer_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.remember_addrs("zz", &[ka("192.168.1.2:47820", 1)]).unwrap();
    assert!(s.peer("zz").is_none());
}

#[test]
fn history_is_newest_first_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    let a = text("me", "one");
    let mut b = text("peer", "two");
    b.created_at = a.created_at + 1;
    let mut c = ClipItem::new("peer".into(), ClipContent::Image { png: vec![9, 8, 7], width: 2, height: 3 });
    c.created_at = a.created_at + 2;
    s.add_history(&a).unwrap();
    s.add_history(&b).unwrap();
    s.add_history(&c).unwrap();
    drop(s);
    let s = Store::open(dir.path()).unwrap();
    let h = s.history(10).unwrap();
    assert_eq!(h.len(), 3);
    assert_eq!(h[0], c);
    assert_eq!(h[1], b);
    assert_eq!(h[2], a);
    assert_eq!(s.clip(&b.id.to_string()).unwrap(), Some(b.clone()));
    assert_eq!(s.history(2).unwrap().len(), 2);
}

#[test]
fn history_drops_oldest_beyond_limit() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    let mut c = s.config();
    c.history_limit = 3;
    s.save_config(&c).unwrap();
    let base = autosync_core::now_millis();
    let mut ids = vec![];
    for i in 0..5 {
        let mut it = text("me", &format!("item {i}"));
        it.created_at = base + i;
        ids.push(it.id);
        s.add_history(&it).unwrap();
    }
    let h = s.history(100).unwrap();
    assert_eq!(h.len(), 3);
    assert_eq!(h[0].id, ids[4]);
    assert_eq!(h[2].id, ids[2]);
}

#[test]
fn same_clip_id_is_stored_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    let a = text("me", "dup");
    s.add_history(&a).unwrap();
    s.add_history(&a).unwrap();
    assert_eq!(s.history(10).unwrap().len(), 1);
    s.clear_history().unwrap();
    assert!(s.history(10).unwrap().is_empty());
}
