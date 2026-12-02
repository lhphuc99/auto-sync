mod common;

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use autosync_core::client::{Client, ClientError};
use autosync_core::identity::Identity;
use autosync_core::pairing::{decode_qr, encode_qr, pair_code, PairQr};
use autosync_core::Event;
use common::*;

const T: Duration = Duration::from_secs(5);

fn outsider() -> (tempfile::TempDir, Client) {
    let dir = tempfile::tempdir().unwrap();
    let id = Identity::load_or_create(dir.path()).unwrap();
    (dir, Client::new(id, Duration::from_secs(3)))
}

fn client_of(t: &TestNode) -> Client {
    Client::new(Identity::load_or_create(&t.data_dir()).unwrap(), Duration::from_secs(3))
}

async fn status(c: &Client, addr: SocketAddr, method: &str, path: &str) -> u16 {
    c.request(addr, None, method, path, Some(b"{}".to_vec())).await.expect("request").status
}

#[test]
fn pair_code_is_symmetric_six_digits() {
    let a = "aa".repeat(32);
    let b = "bb".repeat(32);
    let c1 = pair_code(&a, &b);
    assert_eq!(c1, pair_code(&b, &a));
    assert_eq!(c1.len(), 6);
    assert!(c1.chars().all(|c| c.is_ascii_digit()));
    assert_ne!(c1, pair_code(&a, &"cc".repeat(32)));
}

#[test]
fn qr_payload_roundtrip() {
    let q = PairQr {
        device_id: "ab".repeat(32),
        name: "Máy Linux".into(),
        addresses: vec!["192.168.1.2:47820".parse().unwrap(), "100.74.55.81:47820".parse().unwrap()],
    };
    let s = encode_qr(&q);
    assert!(s.starts_with("autosync:"));
    assert_eq!(decode_qr(&s).unwrap(), q);
    assert!(decode_qr("https://example.com").is_err());
}

#[tokio::test]
async fn hello_and_manual_address() {
    let a = start("alpha").await;
    let b = start("beta").await;
    let (hello, _cert) = client_of(&a).hello(b.addr(), None).await.unwrap();
    assert_eq!(hello.device_id, b.id());
    assert_eq!(hello.name, "beta");
    assert_eq!(hello.port, b.node.port());
    assert!(hello.addresses.contains(&b.addr()));

    // Req 2.5: add by "ip:port" and by "localhost:port" (name resolution).
    let v = a.node.add_manual_address(&b.addr().to_string()).await.unwrap();
    assert_eq!(v.device_id, b.id());
    assert!(v.online);
    assert!(!v.paired);
    let v2 = a.node.add_manual_address(&format!("localhost:{}", b.node.port())).await.unwrap();
    assert_eq!(v2.device_id, b.id());
    assert!(a.node.peers().iter().any(|p| p.device_id == b.id() && p.online));
}

#[tokio::test]
async fn pairing_with_matching_codes_saves_both_sides() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    let session = a.node.request_pair(b.addr()).await.unwrap();
    assert_eq!(session.peer.device_id, b.id());
    let ev = b.wait_for(|e| matches!(e, Event::PairRequest { .. }), T).await.unwrap();
    let Event::PairRequest { session: sid, peer, code } = ev else { unreachable!() };
    assert_eq!(code, session.code, "both screens show the same code");
    assert_eq!(code, pair_code(&a.id(), &b.id()));
    assert_eq!(peer.device_id, a.id());
    assert_eq!(peer.name, "alpha");
    b.node.respond_pair(&sid, true);
    let res = a.wait_for(|e| matches!(e, Event::PairResult { .. }), T).await.unwrap();
    assert!(matches!(res, Event::PairResult { ok: true, .. }));

    assert!(a.node.paired_peers().iter().any(|p| p.device_id == b.id()));
    assert!(b.node.paired_peers().iter().any(|p| p.device_id == a.id()));
    assert!(a.node.peers().iter().any(|p| p.device_id == b.id() && p.paired));

    // Survives a restart.
    let a = restart(a, "alpha").await;
    assert!(a.node.paired_peers().iter().any(|p| p.device_id == b.id()));
}

#[tokio::test]
async fn rejected_pairing_saves_nothing() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    a.node.request_pair(b.addr()).await.unwrap();
    let ev = b.wait_for(|e| matches!(e, Event::PairRequest { .. }), T).await.unwrap();
    let Event::PairRequest { session, .. } = ev else { unreachable!() };
    b.node.respond_pair(&session, false);
    let res = a.wait_for(|e| matches!(e, Event::PairResult { .. }), T).await.unwrap();
    assert!(matches!(res, Event::PairResult { ok: false, .. }));
    assert!(a.node.paired_peers().is_empty());
    assert!(b.node.paired_peers().is_empty());
}

#[tokio::test]
async fn unanswered_pairing_expires() {
    let mut a = start("alpha").await;
    let mut b = start_with("beta", |o| o.timing.pair_timeout = Duration::from_millis(300)).await;
    a.node.request_pair(b.addr()).await.unwrap();
    assert!(b.wait_for(|e| matches!(e, Event::PairRequest { .. }), T).await.is_some());
    let res = a.wait_for(|e| matches!(e, Event::PairResult { .. }), T).await.unwrap();
    assert!(matches!(res, Event::PairResult { ok: false, .. }), "expired request is a refusal");
    assert!(b.node.paired_peers().is_empty());
}

#[tokio::test]
async fn unpaired_devices_get_403_on_data_endpoints() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    let (_d, stranger) = outsider();
    for (m, p) in [("POST", "/v1/clip"), ("POST", "/v1/transfers"), ("GET", "/v1/transfers/x/1"), ("DELETE", "/v1/transfers/x")] {
        assert_eq!(status(&stranger, b.addr(), m, p).await, 403, "{m} {p}");
    }
    assert_eq!(status(&stranger, b.addr(), "GET", "/v1/hello").await, 200, "hello stays open");

    pair(&mut a, &mut b).await;
    let paired = client_of(&a);
    assert_ne!(status(&paired, b.addr(), "POST", "/v1/clip").await, 403, "paired device allowed");
    assert_eq!(status(&stranger, b.addr(), "POST", "/v1/clip").await, 403);
}

#[tokio::test]
async fn unpairing_revokes_access() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    pair(&mut a, &mut b).await;
    let from_b = client_of(&b);
    assert_ne!(status(&from_b, a.addr(), "POST", "/v1/clip").await, 403);
    a.node.unpair(&b.id()).unwrap();
    assert!(a.node.paired_peers().is_empty());
    assert_eq!(status(&from_b, a.addr(), "POST", "/v1/clip").await, 403);
}

#[tokio::test]
async fn certificate_mismatch_is_refused_and_reported() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    let c = start("impostor").await;
    pair(&mut a, &mut b).await;
    // Something else now answers at an address we try for b.
    let err = a.node.probe_peer(&b.id(), c.addr()).await.unwrap_err();
    assert!(matches!(err, ClientError::CertMismatch), "{err:?}");
    let w = a.wait_for(|e| matches!(e, Event::Warning { .. }), T).await.unwrap();
    let Event::Warning { code, .. } = w else { unreachable!() };
    assert_eq!(code, "cert_mismatch");
    // The real b still works.
    a.node.probe_peer(&b.id(), b.addr()).await.unwrap();
}

#[tokio::test]
async fn probing_a_paired_peer_learns_its_addresses() {
    let mut a = start("alpha").await;
    let extra: IpAddr = "10.9.8.7".parse().unwrap();
    let mut b = start_with("beta", |o| o.advertise = Some(vec![LOCALHOST, extra])).await;
    pair(&mut a, &mut b).await;
    a.node.probe_peer(&b.id(), b.addr()).await.unwrap();
    let stored = a.node.paired_peers().into_iter().find(|p| p.device_id == b.id()).unwrap();
    let addrs: Vec<SocketAddr> = stored.known_addrs.iter().map(|k| k.addr).collect();
    assert!(addrs.contains(&b.addr()));
    assert!(addrs.contains(&SocketAddr::new(extra, b.node.port())), "gossiped address stored: {addrs:?}");
}

#[tokio::test]
async fn pairing_from_qr_checks_fingerprint() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    let qr = b.node.qr_payload();
    let decoded = decode_qr(&qr).unwrap();
    assert_eq!(decoded.device_id, b.id());

    // Tampered QR: right address, wrong fingerprint → refused before any request.
    let mut bad = decoded.clone();
    bad.device_id = "00".repeat(32);
    assert!(a.node.pair_from_qr(&encode_qr(&bad)).await.is_err());
    assert!(b.wait_for(|e| matches!(e, Event::PairRequest { .. }), Duration::from_millis(300)).await.is_none());

    let session = a.node.pair_from_qr(&qr).await.unwrap();
    let ev = b.wait_for(|e| matches!(e, Event::PairRequest { .. }), T).await.unwrap();
    let Event::PairRequest { session: sid, code, .. } = ev else { unreachable!() };
    assert_eq!(code, session.code);
    b.node.respond_pair(&sid, true);
    let res = a.wait_for(|e| matches!(e, Event::PairResult { .. }), T).await.unwrap();
    assert!(matches!(res, Event::PairResult { ok: true, .. }));
}

#[tokio::test]
async fn busy_port_falls_back_to_a_free_one() {
    let blocker = std::net::TcpListener::bind((LOCALHOST, 0)).unwrap();
    let busy = blocker.local_addr().unwrap().port();
    let a = start_with("alpha", |o| o.port = Some(busy)).await;
    assert_ne!(a.node.port(), busy);
    assert_ne!(a.node.port(), 0);
    let (hello, _) = outsider().1.hello(a.addr(), None).await.unwrap();
    assert_eq!(hello.port, a.node.port(), "hello advertises the port really used");
    drop(blocker);
}
