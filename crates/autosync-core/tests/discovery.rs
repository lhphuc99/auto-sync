mod common;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use autosync_core::discovery::{SourceState, SourceStatus};
use autosync_core::node::{Node, NodeOptions};
use autosync_core::Event;
use common::*;

const T: Duration = Duration::from_secs(5);

fn fast(o: &mut NodeOptions) {
    o.timing.probe_interval = Duration::from_millis(100);
    o.timing.broadcast_interval = Duration::from_millis(100);
    o.timing.tailscale_interval = Duration::from_millis(100);
    o.timing.request_timeout = Duration::from_millis(500);
}

fn state_of(st: &[SourceStatus], name: &str) -> Option<SourceState> {
    st.iter().find(|s| s.name == name).map(|s| s.state.clone())
}

fn online(n: &Node, id: &str) -> bool {
    n.peers().iter().any(|p| p.device_id == id && p.online)
}

fn source_of(n: &Node, id: &str) -> Option<String> {
    n.peers().into_iter().find(|p| p.device_id == id).and_then(|p| p.source)
}

#[tokio::test]
async fn known_addresses_are_probed_without_multicast() {
    let mut a = start_with("alpha", |o| {
        fast(o);
        o.discovery.known_peers = true;
    })
    .await;
    let free = std::net::TcpListener::bind((LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let mut b = start_with("beta", |o| o.port = Some(free)).await;
    pair(&mut a, &mut b).await;
    let b_id = b.id();
    assert!(online(&a.node, &b_id));

    // b goes away: offline after 3 failed probes.
    let TestNode { node, dir, .. } = b;
    node.shutdown().await;
    assert!(eventually(|| !online(&a.node, &b_id), T).await, "b marked offline");

    // b comes back on the same address: found again by probing alone.
    let mut o = test_options(dir.path(), "beta");
    o.port = Some(free);
    let _b = Node::start(o).await.unwrap();
    assert!(eventually(|| online(&a.node, &b_id), T).await, "b back online");
    assert_eq!(source_of(&a.node, &b_id).as_deref(), Some("known"));
    drop(dir);
}

#[tokio::test]
async fn restarted_node_finds_paired_peer_from_stored_addresses() {
    let mut a = start("alpha").await;
    let mut b = start("beta").await;
    pair(&mut a, &mut b).await;
    let b_id = b.id();
    let TestNode { node, dir, .. } = a;
    node.shutdown().await;
    let mut o = test_options(dir.path(), "alpha");
    fast(&mut o);
    o.discovery.known_peers = true;
    let a2 = Node::start(o).await.unwrap();
    assert!(!a2.peers().is_empty(), "paired peer listed right away");
    assert!(eventually(|| online(&a2, &b_id), T).await);
}

#[tokio::test]
async fn udp_broadcast_announces_devices() {
    let a = start_with("alpha", |o| {
        fast(o);
        o.discovery.broadcast = true;
        o.discovery.udp_port = Some(0);
        o.discovery.broadcast_targets = Some(vec![]);
    })
    .await;
    let a_udp = a.node.udp_port().expect("broadcast socket bound");
    let b = start_with("beta", |o| {
        fast(o);
        o.discovery.broadcast = true;
        o.discovery.udp_port = Some(0);
        o.discovery.broadcast_targets = Some(vec![SocketAddr::new(LOCALHOST, a_udp)]);
    })
    .await;
    let b_id = b.id();
    assert!(eventually(|| online(&a.node, &b_id), T).await, "a hears b's broadcast");
    let view = a.node.peers().into_iter().find(|p| p.device_id == b_id).unwrap();
    assert!(!view.paired);
    assert_eq!(view.name, "beta");
    assert_eq!(view.source.as_deref(), Some("broadcast"));
    assert_eq!(view.addr, Some(b.addr()));
    assert_eq!(state_of(&a.node.discovery_status(), "broadcast"), Some(SourceState::Running));
}

#[tokio::test]
async fn tailscale_peers_are_probed() {
    let b = start("beta").await;
    let a = start_with("alpha", |o| {
        fast(o);
        o.discovery.tailscale = true;
        o.discovery.tailscale_targets = Some(vec![b.addr()]);
    })
    .await;
    let b_id = b.id();
    assert!(eventually(|| online(&a.node, &b_id), T).await);
    assert_eq!(source_of(&a.node, &b_id).as_deref(), Some("tailscale"));
    assert_eq!(state_of(&a.node.discovery_status(), "tailscale"), Some(SourceState::Running));

    // Turning the option off applies immediately (Req 10.7).
    let mut c = a.node.config();
    c.tailscale_discovery = false;
    a.node.set_config(c).unwrap();
    assert!(
        eventually(|| state_of(&a.node.discovery_status(), "tailscale") == Some(SourceState::Disabled), T).await,
        "tailscale source disabled live"
    );
}

#[tokio::test]
async fn a_broken_source_is_disabled_alone() {
    let blocker = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let busy = blocker.local_addr().unwrap().port();
    let mut a = start_with("alpha", |o| {
        fast(o);
        o.discovery.broadcast = true;
        o.discovery.udp_port = Some(busy);
        o.discovery.known_peers = true;
    })
    .await;
    let mut b = start("beta").await;
    pair(&mut a, &mut b).await;
    let st = a.node.discovery_status();
    match state_of(&st, "broadcast") {
        Some(SourceState::Failed(reason)) => assert!(!reason.is_empty()),
        other => panic!("broadcast should have failed, got {other:?}"),
    }
    assert_eq!(state_of(&st, "known"), Some(SourceState::Running));
    assert_eq!(state_of(&st, "mdns"), Some(SourceState::Disabled));
    assert!(online(&a.node, &b.id()));
    drop(blocker);
}

#[tokio::test]
async fn mdns_finds_devices_on_the_lan() {
    let any = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let a = start_with("alpha", |o| {
        fast(o);
        o.bind = any;
        o.advertise = None;
        o.discovery.mdns = true;
    })
    .await;
    let b = start_with("beta", |o| {
        fast(o);
        o.bind = any;
        o.advertise = None;
        o.discovery.mdns = true;
    })
    .await;
    let (a_id, b_id) = (a.id(), b.id());
    assert!(eventually(|| online(&a.node, &b_id), Duration::from_secs(15)).await, "a sees b via mDNS");
    assert!(eventually(|| online(&b.node, &a_id), Duration::from_secs(15)).await, "b sees a via mDNS");
    assert_eq!(source_of(&a.node, &b_id).as_deref(), Some("mdns"));
}

#[tokio::test]
async fn settings_apply_without_restart() {
    let mut a = start("alpha").await;
    let b = start("beta").await;
    let mut c = a.node.config();
    c.device_name = "alpha-renamed".into();
    a.node.set_config(c).unwrap();
    assert!(a.wait_for(|e| matches!(e, Event::ConfigChanged), T).await.is_some());
    assert_eq!(a.node.hello().name, "alpha-renamed");
    let seen = b.node.add_manual_address(&a.addr().to_string()).await.unwrap();
    assert_eq!(seen.name, "alpha-renamed", "other devices see the new name");
    assert_eq!(a.node.config().device_name, "alpha-renamed");
}
