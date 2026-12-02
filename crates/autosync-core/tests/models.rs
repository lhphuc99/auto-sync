use std::net::IpAddr;

use autosync_core::{ClipContent, Config, Via, DEFAULT_PORT};

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn config_defaults_match_requirement_1_3() {
    let c = Config::default();
    assert!(!c.device_name.is_empty(), "device name defaults to hostname");
    assert_eq!(c.port, DEFAULT_PORT);
    assert_eq!(c.port, 47820);
    assert!(c.download_dir.as_os_str().len() > 0, "download dir defaults to Downloads");
    assert!(c.clipboard_sync);
    assert!(c.auto_accept_from_paired);
    assert_eq!(c.max_clip_bytes, 20 * 1024 * 1024);
    assert_eq!(c.history_limit, 200);
    assert!(c.tailscale_discovery);
}

#[test]
fn config_missing_fields_fall_back_to_defaults() {
    let c: Config = serde_json::from_str(r#"{"device_name":"box","port":5000}"#).unwrap();
    assert_eq!(c.device_name, "box");
    assert_eq!(c.port, 5000);
    assert_eq!(c.history_limit, 200);
    assert!(c.clipboard_sync);
}

#[test]
fn tailscale_ipv4_range_is_classified() {
    assert_eq!(Via::of(ip("100.64.0.1")), Via::Tailscale);
    assert_eq!(Via::of(ip("100.114.237.34")), Via::Tailscale);
    assert_eq!(Via::of(ip("100.127.255.254")), Via::Tailscale);
}

#[test]
fn addresses_outside_tailscale_are_lan() {
    assert_eq!(Via::of(ip("100.63.255.255")), Via::Lan);
    assert_eq!(Via::of(ip("100.128.0.1")), Via::Lan);
    assert_eq!(Via::of(ip("192.168.98.40")), Via::Lan);
    assert_eq!(Via::of(ip("10.0.0.5")), Via::Lan);
    assert_eq!(Via::of(ip("fe80::1")), Via::Lan);
}

#[test]
fn tailscale_ipv6_range_is_classified() {
    assert_eq!(Via::of(ip("fd7a:115c:a1e0::1")), Via::Tailscale);
    assert_eq!(Via::of(ip("fd7a:115c:a1e0:ab12::42")), Via::Tailscale);
    assert_eq!(Via::of(ip("fd7a:115c:a1e1::1")), Via::Lan);
}

#[test]
fn clip_hash_depends_on_kind_and_content() {
    let a = ClipContent::Text { text: "hi".into() };
    let b = ClipContent::Text { text: "hi".into() };
    let c = ClipContent::Text { text: "ho".into() };
    assert_eq!(a.hash(), b.hash());
    assert_ne!(a.hash(), c.hash());
    let json = serde_json::to_string(&ClipContent::Image { png: vec![1, 2, 3], width: 1, height: 1 }).unwrap();
    assert!(json.contains("\"kind\":\"image\""));
    assert!(json.contains("AQID"), "png bytes are base64: {json}");
}
