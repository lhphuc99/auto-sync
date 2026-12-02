use std::time::{Duration, Instant};

use autosync_core::clipboard::logic::{ClipSync, LocalChange, RemoteAction, ERROR_REPORT_AFTER};
use autosync_core::clipboard::{ClipboardBackend, MemoryClipboard};
use autosync_core::{ClipContent, ClipItem};

const MAX: u64 = 20 * 1024 * 1024;

fn text(t: &str) -> ClipContent {
    ClipContent::Text { text: t.into() }
}

fn sent(c: LocalChange) -> ClipItem {
    match c {
        LocalChange::Send(item) => item,
        other => panic!("expected Send, got {other:?}"),
    }
}

#[test]
fn memory_clipboard_roundtrip_and_failure_switch() {
    let cb = MemoryClipboard::new();
    assert_eq!(cb.read().unwrap(), None);
    cb.write(&text("a")).unwrap();
    assert_eq!(cb.read().unwrap(), Some(text("a")));
    cb.set_failing(true);
    assert!(cb.read().is_err());
    assert!(cb.write(&text("b")).is_err());
    cb.set_failing(false);
    assert_eq!(cb.read().unwrap(), Some(text("a")));
}

#[test]
fn a_new_local_copy_is_sent_once() {
    let mut s = ClipSync::new("me".into());
    let item = sent(s.on_local_read(Some(text("hello")), true, MAX));
    assert_eq!(item.origin, "me");
    assert_eq!(item.content, text("hello"));
    assert!(matches!(s.on_local_read(Some(text("hello")), true, MAX), LocalChange::Ignore), "unchanged clipboard");
    assert!(matches!(s.on_local_read(None, true, MAX), LocalChange::Ignore));
    sent(s.on_local_read(Some(text("world")), true, MAX));
}

#[test]
fn writing_a_received_clip_does_not_echo_back() {
    let mut s = ClipSync::new("me".into());
    let remote = ClipItem::new("peer".into(), text("from peer"));
    assert_eq!(s.on_remote(&remote, true), RemoteAction::Apply);
    // The poller now sees the value we just wrote: must not be sent back.
    assert!(matches!(s.on_local_read(Some(text("from peer")), true, MAX), LocalChange::Ignore));
    // But a genuinely new local copy afterwards is sent.
    sent(s.on_local_read(Some(text("mine")), true, MAX));
}

#[test]
fn received_clip_is_not_resent_even_if_platform_rereads_it_later() {
    let mut s = ClipSync::new("me".into());
    sent(s.on_local_read(Some(text("old")), true, MAX));
    let remote = ClipItem::new("peer".into(), text("from peer"));
    s.on_remote(&remote, true);
    // Clipboard briefly reads back the old value (some platforms do), then ours.
    sent(s.on_local_read(Some(text("old2")), true, MAX));
    let _ = s.on_local_read(Some(text("from peer")), true, MAX);
    assert!(
        matches!(s.on_local_read(Some(text("from peer")), true, MAX), LocalChange::Ignore),
        "second read of same content never sends"
    );
}

#[test]
fn duplicate_ids_are_ignored() {
    let mut s = ClipSync::new("me".into());
    let remote = ClipItem::new("peer".into(), text("x"));
    assert_eq!(s.on_remote(&remote, true), RemoteAction::Apply);
    assert_eq!(s.on_remote(&remote, true), RemoteAction::Duplicate);
    // Our own item coming back through another device is a duplicate too.
    let mine = sent(s.on_local_read(Some(text("own")), true, MAX));
    assert_eq!(s.on_remote(&mine, true), RemoteAction::Duplicate);
}

#[test]
fn too_large_clips_are_not_sent() {
    let mut s = ClipSync::new("me".into());
    let big = ClipContent::Image { png: vec![0; 2048], width: 10, height: 10 };
    match s.on_local_read(Some(big.clone()), true, 1024) {
        LocalChange::TooLarge { bytes } => assert_eq!(bytes, 2048),
        other => panic!("expected TooLarge, got {other:?}"),
    }
    assert!(matches!(s.on_local_read(Some(big.clone()), true, 1024), LocalChange::Ignore), "reported once");
    assert!(matches!(s.on_manual(big, 1024), LocalChange::TooLarge { .. }));
}

#[test]
fn disabled_sync_neither_sends_nor_applies() {
    let mut s = ClipSync::new("me".into());
    assert!(matches!(s.on_local_read(Some(text("a")), false, MAX), LocalChange::Ignore));
    let remote = ClipItem::new("peer".into(), text("b"));
    assert_eq!(s.on_remote(&remote, false), RemoteAction::Disabled);
    // Manual "send clipboard" still works when auto-sync is off.
    sent(s.on_manual(text("a"), MAX));
}

#[test]
fn manual_send_resends_unchanged_content() {
    let mut s = ClipSync::new("me".into());
    let a = sent(s.on_local_read(Some(text("same")), true, MAX));
    let b = sent(s.on_manual(text("same"), MAX));
    assert_ne!(a.id, b.id, "manual send creates a new item");
}

#[test]
fn offline_peer_keeps_only_the_latest_item() {
    let mut s = ClipSync::new("me".into());
    let a = sent(s.on_local_read(Some(text("1")), true, MAX));
    let b = sent(s.on_local_read(Some(text("2")), true, MAX));
    s.queue_for("p1", a.clone());
    s.queue_for("p1", b.clone());
    s.queue_for("p2", a.clone());
    assert_eq!(s.take_pending("p1"), Some(b));
    assert_eq!(s.take_pending("p1"), None);
    assert_eq!(s.take_pending("p2"), Some(a));
}

#[test]
fn backend_errors_reported_once_after_30_seconds() {
    let mut s = ClipSync::new("me".into());
    assert_eq!(ERROR_REPORT_AFTER, Duration::from_secs(30));
    let t0 = Instant::now();
    assert!(!s.on_backend_error(t0));
    assert!(!s.on_backend_error(t0 + Duration::from_secs(10)));
    assert!(s.on_backend_error(t0 + Duration::from_secs(31)), "report after 30s of errors");
    assert!(!s.on_backend_error(t0 + Duration::from_secs(40)), "only once");
    s.on_backend_ok();
    let t1 = t0 + Duration::from_secs(50);
    assert!(!s.on_backend_error(t1));
    assert!(s.on_backend_error(t1 + Duration::from_secs(30)), "new streak reports again");
}
