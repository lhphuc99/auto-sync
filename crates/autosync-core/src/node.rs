//! `Node`: one running AutoSync device. The only entry point the app shell uses.
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures_util::future::select_ok;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::client::{Client, ClientError};
use crate::clipboard::{ClipboardBackend, MemoryClipboard};
use crate::events::Event;
use crate::identity::Identity;
use crate::pairing::{decode_qr, encode_qr, pair_code, PairQr, PairRequestBody, PairResponseBody, PairSession, PendingPairs};
use crate::peers::PeerRegistry;
use crate::store::Store;
use crate::types::{
    now_millis, Config, Hello, KnownAddr, PairedPeer, PeerInfo, PeerView, Platform, Via, DEFAULT_PORT, PROTOCOL_VERSION,
};

/// Delays; tests shorten them.
#[derive(Debug, Clone)]
pub struct Timing {
    /// How long an incoming pairing request waits for the user (Req 3.3).
    pub pair_timeout: Duration,
    /// Connect/TLS/small-request timeout.
    pub request_timeout: Duration,
    pub probe_interval: Duration,
    pub broadcast_interval: Duration,
    pub tailscale_interval: Duration,
    /// Clipboard polling period on desktop.
    pub clip_poll: Duration,
    /// File transfer reconnect: first wait, max wait, give up after.
    pub retry_base: Duration,
    pub retry_max: Duration,
    pub retry_total: Duration,
    /// How long an incoming file offer waits for the user.
    pub offer_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            pair_timeout: Duration::from_secs(60),
            request_timeout: Duration::from_secs(5),
            probe_interval: Duration::from_secs(10),
            broadcast_interval: Duration::from_secs(5),
            tailscale_interval: Duration::from_secs(15),
            clip_poll: Duration::from_millis(500),
            retry_base: Duration::from_secs(1),
            retry_max: Duration::from_secs(30),
            retry_total: Duration::from_secs(600),
            offer_timeout: Duration::from_secs(300),
        }
    }
}

/// Which discovery sources run (tests switch them individually).
#[derive(Debug, Clone, Default)]
pub struct DiscoveryOptions {
    pub mdns: bool,
    pub broadcast: bool,
    pub known_peers: bool,
    pub tailscale: bool,
    /// UDP port for broadcast; `None` = same number as the TCP port.
    pub udp_port: Option<u16>,
    /// Overrides where broadcasts are sent (tests).
    pub broadcast_targets: Option<Vec<SocketAddr>>,
    /// Overrides the `tailscale status` lookup (tests).
    pub tailscale_targets: Option<Vec<SocketAddr>>,
}

pub struct NodeOptions {
    pub data_dir: PathBuf,
    /// Overrides the configured device name (and saves it).
    pub device_name: Option<String>,
    /// Listen address; `::` = dual-stack (IPv4 + IPv6).
    pub bind: IpAddr,
    /// Overrides the configured port; `Some(0)` = any free port.
    pub port: Option<u16>,
    /// Overrides the addresses advertised in hello (tests).
    pub advertise: Option<Vec<IpAddr>>,
    pub clipboard: Arc<dyn ClipboardBackend>,
    /// Poll the clipboard (desktop). Android reads it only in the foreground.
    pub watch_clipboard: bool,
    /// Upload limit in bytes/s (None = unlimited).
    pub max_upload_rate: Option<u64>,
    pub timing: Timing,
    pub discovery: DiscoveryOptions,
}

impl NodeOptions {
    pub fn new(data_dir: PathBuf, clipboard: Arc<dyn ClipboardBackend>) -> Self {
        NodeOptions {
            data_dir,
            device_name: None,
            bind: IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            port: None,
            advertise: None,
            clipboard,
            watch_clipboard: true,
            max_upload_rate: None,
            timing: Timing::default(),
            discovery: DiscoveryOptions::default(),
        }
    }

    /// Loopback only, random port, in-memory clipboard.
    pub fn for_tests(data_dir: PathBuf) -> Self {
        let mut o = NodeOptions::new(data_dir, Arc::new(MemoryClipboard::new()));
        o.bind = IpAddr::V4(Ipv4Addr::LOCALHOST);
        o.port = Some(0);
        o.advertise = Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
        o
    }
}

/// Shared state of a running node (used by the server handlers too).
pub struct Inner {
    pub identity: Identity,
    pub store: Store,
    pub registry: PeerRegistry,
    pub client: Client,
    pub pending: PendingPairs,
    pub port: u16,
    pub advertise: Option<Vec<IpAddr>>,
    pub timing: Timing,
    pub clipboard: Arc<dyn ClipboardBackend>,
    pub clip: Mutex<crate::clipboard::logic::ClipSync>,
    pub transfers: crate::transfer::Transfers,
    pub max_upload_rate: Option<u64>,
    pub cancel: CancellationToken,
    pub discovery: crate::discovery::DiscoveryState,
    /// Wakes loops that read the config when settings change.
    pub config_changed: tokio::sync::Notify,
    events: broadcast::Sender<Event>,
    warned: Mutex<HashSet<(String, SocketAddr)>>,
}

impl Inner {
    pub fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    pub fn config(&self) -> Config {
        self.store.config()
    }

    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        match &self.advertise {
            Some(ips) => ips.iter().map(|ip| SocketAddr::new(*ip, self.port)).collect(),
            None => crate::addresses::advertised(self.port),
        }
    }

    pub fn hello(&self) -> Hello {
        Hello {
            device_id: self.identity.device_id.clone(),
            name: self.config().device_name,
            platform: Platform::current(),
            version: format!("{}/{}", PROTOCOL_VERSION, env!("CARGO_PKG_VERSION")),
            port: self.port,
            addresses: self.local_addrs(),
        }
    }

    pub fn is_paired(&self, id: &str) -> bool {
        self.store.peer(id).is_some()
    }

    /// Stores (or refreshes) a paired device and registers it as paired.
    pub fn save_paired(&self, hello: &Hello, cert_der: Vec<u8>, route: Option<SocketAddr>) -> Result<()> {
        let mut addrs: Vec<KnownAddr> = route
            .into_iter()
            .map(|a| KnownAddr { addr: a, via: Via::of(a.ip()), last_ok: Some(now_millis()) })
            .collect();
        addrs.extend(hello.addresses.iter().map(|a| KnownAddr { addr: *a, via: Via::of(a.ip()), last_ok: None }));
        let existing = self.store.peer(&hello.device_id);
        let peer = PairedPeer {
            device_id: hello.device_id.clone(),
            name: hello.name.clone(),
            platform: hello.platform,
            cert_der,
            known_addrs: crate::store::merge_addrs(&addrs, existing.as_ref().map(|p| &p.known_addrs[..]).unwrap_or(&[])),
            paired_at: existing.map(|p| p.paired_at).unwrap_or_else(now_millis),
        };
        self.store.upsert_peer(peer)?;
        self.registry.set_paired(
            PeerInfo { device_id: hello.device_id.clone(), name: hello.name.clone(), platform: hello.platform },
            true,
        );
        Ok(())
    }

    /// Pinned hello to a known device at `addr`; updates registry and stored addresses.
    pub async fn probe(&self, id: &str, addr: SocketAddr, source: &str) -> Result<Hello, ClientError> {
        match self.client.hello(addr, Some(id)).await {
            Ok((hello, _)) => {
                if self.registry.on_hello(addr, &hello, source) {
                    self.emit(Event::PeersChanged);
                }
                if let Some(mut p) = self.store.peer(id) {
                    let mut fresh = vec![KnownAddr { addr, via: Via::of(addr.ip()), last_ok: Some(now_millis()) }];
                    fresh.extend(hello.addresses.iter().map(|a| KnownAddr { addr: *a, via: Via::of(a.ip()), last_ok: None }));
                    let merged = crate::store::merge_addrs(&fresh, &p.known_addrs);
                    if merged != p.known_addrs || p.name != hello.name {
                        p.known_addrs = merged;
                        p.name = hello.name.clone();
                        if let Err(e) = self.store.upsert_peer(p) {
                            log::warn!("save addresses: {e}");
                        }
                    }
                }
                self.warned.lock().unwrap().retain(|(w, _)| w != id);
                crate::clipboard::net::flush_pending(self, id, addr).await;
                Ok(hello)
            }
            Err(e) => {
                if self.registry.on_probe_failed(id, addr) {
                    self.emit(Event::PeersChanged);
                }
                if matches!(e, ClientError::CertMismatch) && self.warned.lock().unwrap().insert((id.to_string(), addr)) {
                    let name = self.store.peer(id).map(|p| p.name).unwrap_or_else(|| id[..8.min(id.len())].to_string());
                    self.emit(Event::Warning {
                        code: "cert_mismatch".into(),
                        message: format!(
                            "Thiết bị ở {addr} xưng là \"{name}\" nhưng chứng chỉ không khớp — có thể bị giả mạo hoặc máy đó đã cài lại app. Hãy ghép đôi lại nếu cần."
                        ),
                    });
                }
                Err(e)
            }
        }
    }
}

pub struct Node {
    inner: Arc<Inner>,
}

impl Node {
    pub async fn start(opts: NodeOptions) -> Result<Node> {
        let store = Store::open(&opts.data_dir)?;
        let identity = Identity::load_or_create(&opts.data_dir)?;
        if let Some(name) = &opts.device_name {
            let mut c = store.config();
            if &c.device_name != name {
                c.device_name = name.clone();
                store.save_config(&c)?;
            }
        }
        let wanted = opts.port.unwrap_or_else(|| store.config().port);
        let listener = match bind(opts.bind, wanted) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("port {wanted} unavailable ({e}), using a free port");
                bind(opts.bind, 0).context("bind any port")?
            }
        };
        let port = listener.local_addr()?.port();

        let registry = PeerRegistry::new();
        for p in store.peers() {
            registry.set_paired(PeerInfo { device_id: p.device_id.clone(), name: p.name.clone(), platform: p.platform }, true);
        }
        let (events, _) = broadcast::channel(512);
        let inner = Arc::new(Inner {
            client: Client::new(identity.clone(), opts.timing.request_timeout),
            identity: identity.clone(),
            store,
            registry,
            pending: PendingPairs::default(),
            port,
            advertise: opts.advertise,
            timing: opts.timing,
            clip: Mutex::new(crate::clipboard::logic::ClipSync::new(identity.device_id.clone())),
            clipboard: opts.clipboard,
            transfers: crate::transfer::Transfers::default(),
            max_upload_rate: opts.max_upload_rate,
            cancel: CancellationToken::new(),
            discovery: crate::discovery::DiscoveryState::default(),
            config_changed: tokio::sync::Notify::new(),
            events,
            warned: Mutex::new(HashSet::new()),
        });
        tokio::spawn(crate::server::serve(listener, inner.clone(), inner.cancel.clone()));
        crate::discovery::start(inner.clone(), opts.discovery);
        if opts.watch_clipboard {
            crate::clipboard::net::start_watcher(inner.clone());
        }
        Ok(Node { inner })
    }

    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.inner.events.subscribe()
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }

    pub fn device_id(&self) -> String {
        self.inner.identity.device_id.clone()
    }

    pub fn hello(&self) -> Hello {
        self.inner.hello()
    }

    pub fn config(&self) -> Config {
        self.inner.config()
    }

    pub async fn shutdown(self) {
        self.inner.cancel.cancel();
        // Let the accept loop drop the listener.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    /// Paired devices plus strangers currently online.
    pub fn peers(&self) -> Vec<PeerView> {
        self.inner.registry.snapshot()
    }

    pub fn paired_peers(&self) -> Vec<PairedPeer> {
        self.inner.store.peers()
    }

    /// "Thêm bằng IP": `ip`, `ip:port`, `host`, `host:port` (MagicDNS names work).
    pub async fn add_manual_address(&self, input: &str) -> Result<PeerView> {
        let candidates = resolve(input).await?;
        let client = &self.inner.client;
        let tries = candidates.into_iter().map(|a| Box::pin(async move { client.hello(a, None).await.map(|h| (a, h)) }));
        let ((addr, (hello, _)), _) = select_ok(tries).await.map_err(|e| anyhow!("không kết nối được tới {input}: {e}"))?;
        if hello.device_id == self.device_id() {
            bail!("đây là chính máy này");
        }
        let source = "manual";
        if self.inner.is_paired(&hello.device_id) {
            let _ = self.inner.probe(&hello.device_id, addr, source).await;
        } else if self.inner.registry.on_hello(addr, &hello, source) {
            self.inner.emit(Event::PeersChanged);
        }
        self.inner.registry.view(&hello.device_id).ok_or_else(|| anyhow!("peer vanished"))
    }

    /// Starts pairing with the device at `addr`. Show `code`; the outcome
    /// arrives as [`Event::PairResult`].
    pub async fn request_pair(&self, addr: SocketAddr) -> Result<PairSession> {
        self.request_pair_inner(addr, None).await
    }

    /// Pairs with the device described by a scanned QR code (pinned fingerprint).
    pub async fn pair_from_qr(&self, qr: &str) -> Result<PairSession> {
        let q: PairQr = decode_qr(qr)?;
        let client = &self.inner.client;
        let id = q.device_id.clone();
        let tries = q.addresses.iter().map(|a| {
            let id = id.clone();
            Box::pin(async move { client.hello(*a, Some(&id)).await.map(|_| *a) })
        });
        let (addr, _) = select_ok(tries).await.map_err(|e| anyhow!("không kết nối được tới máy trong mã QR: {e}"))?;
        self.request_pair_inner(addr, Some(id)).await
    }

    async fn request_pair_inner(&self, addr: SocketAddr, expected: Option<String>) -> Result<PairSession> {
        let inner = self.inner.clone();
        let (hello, cert) = inner.client.hello(addr, expected.as_deref()).await?;
        if hello.device_id == inner.identity.device_id {
            bail!("đây là chính máy này");
        }
        if inner.registry.on_hello(addr, &hello, "manual") {
            inner.emit(Event::PeersChanged);
        }
        let peer = PeerInfo { device_id: hello.device_id.clone(), name: hello.name.clone(), platform: hello.platform };
        let code = pair_code(&inner.identity.device_id, &hello.device_id);
        let body = serde_json::to_vec(&PairRequestBody { hello: inner.hello() })?;
        let wait = inner.timing.pair_timeout + Duration::from_secs(70);
        tokio::spawn(async move {
            let id = hello.device_id.clone();
            let res = inner.client.request_with_timeout(addr, Some(&id), "POST", "/v1/pair", Some(body), Some(wait)).await;
            let accepted = match res {
                Ok(r) if r.status == 200 => match r.json::<PairResponseBody>() {
                    Ok(PairResponseBody { accepted: true, hello: Some(h) }) if h.device_id == id => {
                        inner.save_paired(&h, cert, Some(addr)).is_ok()
                    }
                    _ => false,
                },
                _ => false,
            };
            inner.emit(Event::PairResult { peer: id, ok: accepted });
            inner.emit(Event::PeersChanged);
        });
        Ok(PairSession { peer, code })
    }

    pub fn respond_pair(&self, session: &str, accept: bool) {
        self.inner.pending.answer(session, accept);
    }

    pub fn unpair(&self, id: &str) -> Result<()> {
        if let Some(p) = self.inner.store.peer(id) {
            self.inner.store.remove_peer(id)?;
            self.inner.registry.set_paired(PeerInfo { device_id: p.device_id, name: p.name, platform: p.platform }, false);
            self.inner.emit(Event::PeersChanged);
        }
        Ok(())
    }

    /// Pinned hello to a paired device at `addr` (also used by discovery).
    pub async fn probe_peer(&self, id: &str, addr: SocketAddr) -> Result<(), ClientError> {
        self.inner.probe(id, addr, "known").await.map(|_| ())
    }

    /// Port of the broadcast socket, when that source runs.
    pub fn udp_port(&self) -> Option<u16> {
        self.inner.discovery.udp_port()
    }

    pub fn discovery_status(&self) -> Vec<crate::discovery::SourceStatus> {
        self.inner.discovery.snapshot()
    }

    /// Saves settings and applies them right away (a new port needs a restart).
    pub fn set_config(&self, c: Config) -> Result<()> {
        self.inner.store.save_config(&c)?;
        self.inner.config_changed.notify_waiters();
        self.inner.emit(Event::ConfigChanged);
        Ok(())
    }

    /// "Gửi clipboard": sends the current clipboard to every paired device.
    pub async fn send_clipboard_now(&self) -> Result<crate::types::ClipItem> {
        crate::clipboard::net::send_now(&self.inner).await
    }

    /// Reads the clipboard once and syncs it if it changed (Android foreground).
    pub async fn poll_clipboard(&self) {
        crate::clipboard::net::poll_once(&self.inner).await
    }

    /// Puts a history item back on this device's clipboard.
    pub fn copy_from_history(&self, id: &str) -> Result<()> {
        let Some(item) = self.inner.store.clip(id)? else { bail!("không tìm thấy mục này trong lịch sử") };
        self.inner.clipboard.write(&item.content)
    }

    /// Newest first.
    pub fn history(&self, limit: usize) -> Result<Vec<crate::types::ClipItem>> {
        self.inner.store.history(limit)
    }

    pub fn clear_history(&self) -> Result<()> {
        self.inner.store.clear_history()
    }

    /// Sends files and folders to a paired device. Progress arrives as events.
    pub async fn send_files(&self, to: &str, paths: Vec<PathBuf>) -> Result<uuid::Uuid> {
        crate::transfer::send::start(self.inner.clone(), to, paths).await
    }

    /// Answer to an incoming offer (when auto-accept is off).
    pub fn respond_transfer(&self, id: &str, accept: bool) {
        if let Ok(id) = uuid::Uuid::parse_str(id) {
            crate::transfer::recv::respond(&self.inner, &id, accept);
        }
    }

    /// Cancels on this side and tells the other side.
    pub fn cancel_transfer(&self, id: &str) {
        let Ok(tid) = uuid::Uuid::parse_str(id) else { return };
        let Some(peer) = crate::transfer::cancel_local(&self.inner, &tid) else { return };
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let mut addrs: Vec<SocketAddr> = inner.registry.best_addr(&peer).into_iter().collect();
            addrs.extend(inner.registry.routes(&peer));
            for a in addrs {
                let path = format!("/v1/transfers/{tid}");
                if inner.client.request(a, Some(&peer), "DELETE", &path, None).await.is_ok() {
                    break;
                }
            }
        });
    }

    /// Newest first.
    pub fn transfers(&self) -> Vec<crate::types::TransferView> {
        self.inner.transfers.list()
    }

    pub fn qr_payload(&self) -> String {
        encode_qr(&PairQr {
            device_id: self.device_id(),
            name: self.config().device_name,
            addresses: self.inner.local_addrs(),
        })
    }
}

fn bind(ip: IpAddr, port: u16) -> std::io::Result<TcpListener> {
    let addr = SocketAddr::new(ip, port);
    let domain = if ip.is_ipv6() { socket2::Domain::IPV6 } else { socket2::Domain::IPV4 };
    let s = socket2::Socket::new(domain, socket2::Type::STREAM, Some(socket2::Protocol::TCP))?;
    if ip.is_ipv6() {
        // Dual-stack: also accept IPv4 (mapped) connections.
        let _ = s.set_only_v6(false);
    }
    #[cfg(unix)]
    s.set_reuse_address(true)?;
    s.set_nonblocking(true)?;
    s.bind(&addr.into())?;
    s.listen(128)?;
    TcpListener::from_std(s.into())
}

/// Parses user input into candidate socket addresses.
async fn resolve(input: &str) -> Result<Vec<SocketAddr>> {
    let s = input.trim();
    if s.is_empty() {
        bail!("chưa nhập địa chỉ");
    }
    if let Ok(a) = s.parse::<SocketAddr>() {
        return Ok(vec![a]);
    }
    if let Ok(ip) = s.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, DEFAULT_PORT)]);
    }
    let with_port = if s.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
        s.to_string()
    } else {
        format!("{s}:{DEFAULT_PORT}")
    };
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host(with_port).await.with_context(|| format!("không tìm thấy {s}"))?.collect();
    if addrs.is_empty() {
        bail!("không tìm thấy {s}");
    }
    Ok(addrs)
}
