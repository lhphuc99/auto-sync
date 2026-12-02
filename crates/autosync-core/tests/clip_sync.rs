mod common;

use std::sync::Arc;
use std::time::Duration;

use autosync_core::clipboard::{ClipboardBackend, MemoryClipboard};
use autosync_core::node::{Node, NodeOptions};
use autosync_core::{ClipContent, Event};
use common::*;

const T: Duration = Duration::from_secs(5);

fn text(t: &str) -> ClipContent {
    ClipContent::Text { text: t.into() }
}

struct Dev {
    t: TestNode,
    cb: Arc<MemoryClipboard>,
}

fn opts(o: &mut NodeOptions, cb: &Arc<MemoryClipboard>) {
    o.clipboard = cb.clone();
    o.timing.clip_poll = Duration::from_millis(50);
    o.timing.probe_interval = Duration::from_millis(100);
    o.timing.request_timeout = Duration::from_millis(500);
    o.discovery.known_peers = true;
}

async fn dev(name: &str) -> Dev {
    let cb = Arc::new(MemoryClipboard::new());
    let c2 = cb.clone();
    let t = start_with(name, move |o| opts(o, &c2)).await;
    Dev { t, cb }
}

async fn paired_pair() -> (Dev, Dev) {
    let mut a = dev("alpha").await;
    let mut b = dev("beta").await;
    pair(&mut a.t, &mut b.t).await;
    (a, b)
}

fn clip_is(cb: &MemoryClipboard, t: &str) -> bool {
    cb.read().ok().flatten() == Some(text(t))
}

#[tokio::test]
async fn copy_on_one_device_arrives_on_the_other_within_a_second() {
    let (a, b) = paired_pair().await;
    a.cb.write(&text("xin chào")).unwrap();
    assert!(eventually(|| clip_is(&b.cb, "xin chào"), Duration::from_secs(1)).await, "arrives within 1 s");
    let hb = b.t.node.history(10).unwrap();
    assert_eq!(hb.len(), 1);
    assert_eq!(hb[0].origin, a.t.id());
    let ha = a.t.node.history(10).unwrap();
    assert_eq!(ha.len(), 1, "sender records it too");
    assert_eq!(ha[0].id, hb[0].id);
}

#[tokio::test]
async fn received_clip_is_not_sent_back() {
    let (a, b) = paired_pair().await;
    a.cb.write(&text("ping")).unwrap();
    assert!(eventually(|| clip_is(&b.cb, "ping"), T).await);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(a.t.node.history(10).unwrap().len(), 1, "no echo back to a");
    assert_eq!(b.t.node.history(10).unwrap().len(), 1);
}

#[tokio::test]
async fn images_sync_too() {
    let (a, b) = paired_pair().await;
    let img = ClipContent::Image { png: vec![137, 80, 78, 71, 1, 2, 3], width: 4, height: 2 };
    a.cb.write(&img).unwrap();
    assert!(eventually(|| b.cb.read().ok().flatten() == Some(img.clone()), T).await);
}

#[tokio::test]
async fn send_button_resends_current_clipboard() {
    let (mut a, b) = paired_pair().await;
    let mut c = a.t.node.config();
    c.clipboard_sync = false;
    a.t.node.set_config(c).unwrap();
    a.cb.write(&text("manual")).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!clip_is(&b.cb, "manual"), "auto-sync is off");
    let item = a.t.node.send_clipboard_now().await.unwrap();
    assert_eq!(item.content, text("manual"));
    assert!(eventually(|| clip_is(&b.cb, "manual"), T).await, "button sends anyway");
    assert!(a.t.wait_for(|e| matches!(e, Event::ClipSent { .. }), T).await.is_some());
}

#[tokio::test]
async fn copying_from_history_puts_it_back_on_the_clipboard() {
    let (a, b) = paired_pair().await;
    a.cb.write(&text("first")).unwrap();
    assert!(eventually(|| clip_is(&b.cb, "first"), T).await);
    a.cb.write(&text("second")).unwrap();
    assert!(eventually(|| clip_is(&b.cb, "second"), T).await);
    let first = b.t.node.history(10).unwrap().into_iter().find(|c| c.content == text("first")).unwrap();
    b.t.node.copy_from_history(&first.id.to_string()).unwrap();
    assert!(clip_is(&b.cb, "first"));
}

#[tokio::test]
async fn offline_peer_gets_only_the_latest_clip_when_back() {
    let (a, b) = paired_pair().await;
    let b_port = b.t.node.port();
    let Dev { t: TestNode { node, dir, .. }, .. } = b;
    node.shutdown().await;
    let b_id = autosync_core::identity::Identity::load_or_create(dir.path()).unwrap().device_id;
    assert!(eventually(|| a.t.node.peers().iter().any(|p| p.device_id == b_id && !p.online), T).await);

    a.cb.write(&text("old")).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    a.cb.write(&text("newest")).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let cb2 = Arc::new(MemoryClipboard::new());
    let mut o = test_options(dir.path(), "beta");
    opts(&mut o, &cb2);
    o.port = Some(b_port);
    let b2 = Node::start(o).await.unwrap();
    assert!(eventually(|| clip_is(&cb2, "newest"), T).await, "latest item delivered on reconnect");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let hist: Vec<ClipContent> = b2.history(10).unwrap().into_iter().map(|c| c.content).collect();
    assert!(!hist.contains(&text("old")), "older items dropped: {hist:?}");
}

#[tokio::test]
async fn receiver_with_sync_off_ignores_clips() {
    let (a, b) = paired_pair().await;
    let mut c = b.t.node.config();
    c.clipboard_sync = false;
    b.t.node.set_config(c).unwrap();
    a.cb.write(&text("ignored")).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!clip_is(&b.cb, "ignored"));
}

#[tokio::test]
async fn too_large_clip_raises_a_warning() {
    let (mut a, b) = paired_pair().await;
    let mut c = a.t.node.config();
    c.max_clip_bytes = 10;
    a.t.node.set_config(c).unwrap();
    a.cb.write(&text("this text is longer than ten bytes")).unwrap();
    let w = a.t.wait_for(|e| matches!(e, Event::Warning { .. }), T).await.expect("warning");
    let Event::Warning { code, .. } = w else { unreachable!() };
    assert_eq!(code, "clip_too_large");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(b.cb.read().unwrap().is_none());
}
