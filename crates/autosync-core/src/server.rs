//! HTTPS API every device serves on its port (see design.md → HTTPS API).
//!
//! Each device is both a server (this file) and a client of the others:
//! there is no central server. TLS gives us the caller's certificate, so every
//! handler knows which device is calling; data endpoints require pairing.
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::events::Event;
use crate::identity::fingerprint;
use crate::node::Inner;
use crate::pairing::{pair_code, PairRequestBody, PairResponseBody};
use crate::types::{DeviceId, PeerInfo};

pub type AppState = Arc<Inner>;

/// Who is calling (from the TLS client certificate).
#[derive(Clone, Debug)]
pub struct Caller {
    pub device_id: Option<DeviceId>,
    pub cert_der: Option<Vec<u8>>,
    pub remote: SocketAddr,
}

pub fn router(state: AppState) -> Router {
    let open = Router::new()
        .route("/v1/hello", get(hello))
        .route("/v1/pair", post(pair))
        .layer(DefaultBodyLimit::max(256 * 1024));
    let paired = Router::new()
        .route("/v1/clip", post(clip))
        .route("/v1/transfers", post(crate::transfer::recv::offer))
        .route("/v1/transfers/{tid}", axum::routing::delete(crate::transfer::recv::delete))
        .route(
            "/v1/transfers/{tid}/{fid}",
            get(crate::transfer::recv::status).put(crate::transfer::recv::put),
        )
        .layer(DefaultBodyLimit::disable())
        .layer(middleware::from_fn_with_state(state.clone(), require_paired));
    open.merge(paired).with_state(state)
}

/// Accepts TLS connections until `cancel` fires.
pub async fn serve(listener: TcpListener, state: AppState, cancel: CancellationToken) {
    let acceptor = match crate::tls::server_config(&state.identity) {
        Ok(cfg) => TlsAcceptor::from(cfg),
        Err(e) => {
            log::error!("tls config: {e}");
            return;
        }
    };
    let app = router(state);
    loop {
        let (tcp, remote) = tokio::select! {
            _ = cancel.cancelled() => break,
            r = listener.accept() => match r {
                Ok(x) => x,
                Err(e) => {
                    log::warn!("accept: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        let _ = tcp.set_nodelay(true);
        let acceptor = acceptor.clone();
        let app = app.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let tls = match tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await {
                Ok(Ok(t)) => t,
                _ => return,
            };
            let cert = tls.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.as_ref().to_vec());
            let caller = Caller { device_id: cert.as_deref().map(fingerprint), cert_der: cert, remote };
            let svc = TowerToHyperService::new(app.layer(Extension(caller)));
            let conn = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(tls), svc);
            tokio::select! {
                _ = conn => {}
                _ = cancel.cancelled() => {}
            }
        });
    }
}

async fn require_paired(
    State(st): State<AppState>,
    Extension(caller): Extension<Caller>,
    req: Request,
    next: Next,
) -> Response {
    match caller.device_id.as_deref() {
        Some(id) if st.store.peer(id).is_some() => next.run(req).await,
        _ => (StatusCode::FORBIDDEN, "not paired").into_response(),
    }
}

/// A clipboard item from a paired device.
async fn clip(State(st): State<AppState>, Json(item): Json<crate::types::ClipItem>) -> Response {
    if item.hash != item.content.hash() {
        return (StatusCode::BAD_REQUEST, "hash mismatch").into_response();
    }
    let status = crate::clipboard::net::on_remote(&st, item);
    Json(serde_json::json!({ "status": status })).into_response()
}

async fn hello(State(st): State<AppState>) -> Json<crate::types::Hello> {
    Json(st.hello())
}

/// Incoming pairing request: show the code, wait for the user (or timeout).
async fn pair(
    State(st): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(body): Json<PairRequestBody>,
) -> Response {
    let (Some(fp), Some(cert)) = (caller.device_id.clone(), caller.cert_der.clone()) else {
        return (StatusCode::FORBIDDEN, "client certificate required").into_response();
    };
    let hello = body.hello;
    if hello.device_id != fp {
        return (StatusCode::BAD_REQUEST, "hello does not match certificate").into_response();
    }
    if fp == st.identity.device_id {
        return (StatusCode::BAD_REQUEST, "cannot pair with itself").into_response();
    }
    let route = SocketAddr::new(caller.remote.ip(), hello.port);

    let accepted = if st.store.peer(&fp).is_some() {
        // Already paired (e.g. the other side reinstalled its pairing list).
        true
    } else {
        let (session, rx) = st.pending.open();
        let code = pair_code(&fp, &st.identity.device_id);
        let peer = PeerInfo { device_id: fp.clone(), name: hello.name.clone(), platform: hello.platform };
        st.emit(Event::PairRequest { session: session.clone(), peer, code });
        let answer = tokio::time::timeout(st.timing.pair_timeout, rx).await;
        st.pending.close(&session);
        matches!(answer, Ok(Ok(true)))
    };

    if accepted {
        if let Err(e) = st.save_paired(&hello, cert, Some(route)) {
            log::error!("save paired peer: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "storage error").into_response();
        }
        st.registry.on_hello(route, &hello, "pair");
    }
    st.emit(Event::PairResult { peer: fp, ok: accepted });
    st.emit(Event::PeersChanged);
    Json(PairResponseBody { accepted, hello: accepted.then(|| st.hello()) }).into_response()
}
