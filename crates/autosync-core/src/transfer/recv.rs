//! Receiving side: HTTP handlers for offers and file data.
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::sync::watch;
use uuid::Uuid;

use super::paths::{check_space, part_path, sanitize_rel_path, unique_path, validate_offer, PathError};
use super::{cancel_local, update, Entry, OfferAnswer, PutAnswer, RecvFile};
use crate::node::Inner;
use crate::server::Caller;
use crate::types::{Direction, TransferOffer, TransferState, TransferView};

type St = Arc<Inner>;

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

fn caller_id(c: &Caller) -> String {
    c.device_id.clone().unwrap_or_default()
}

/// `POST /v1/transfers`
pub async fn offer(State(st): State<St>, Extension(caller): Extension<Caller>, Json(offer): Json<TransferOffer>) -> Response {
    let peer = caller_id(&caller);
    if let Err(e) = validate_offer(&offer.files) {
        return err(StatusCode::BAD_REQUEST, e.to_string());
    }
    let tid = offer.transfer_id;

    let known = st.transfers.with(&tid, |e| (e.view.peer.clone(), e.view.state.clone(), e.decision.as_ref().map(|d| d.subscribe())));
    let decision_rx = match known {
        Some((owner, _, _)) if owner != peer => return err(StatusCode::FORBIDDEN, "not your transfer"),
        Some((_, TransferState::Cancelled, _)) => return answer("cancelled", vec![]),
        Some((_, TransferState::Rejected, _)) => return answer("rejected", vec![]),
        Some((_, _, Some(rx))) => rx,
        Some(_) => return answer("rejected", vec![]),
        None => match register(&st, &peer, offer) {
            Ok(rx) => rx,
            Err(PathError::DiskFull { needed, available }) => {
                return err(
                    StatusCode::INSUFFICIENT_STORAGE,
                    format!("Không đủ dung lượng: cần {needed} byte, còn {available} byte"),
                )
            }
            Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
        },
    };

    let accepted = wait_decision(decision_rx, st.timing.offer_timeout).await;
    if !accepted {
        let cancelled = st.transfers.with(&tid, |e| e.view.state == TransferState::Cancelled).unwrap_or(false);
        if !cancelled {
            update(&st, &tid, |v| v.state = TransferState::Rejected);
        }
        return answer(if cancelled { "cancelled" } else { "rejected" }, vec![]);
    }
    let offsets = st
        .transfers
        .with(&tid, |e| e.recv_files.iter().map(|f| if f.done { f.entry.size } else { f.received }).collect::<Vec<_>>())
        .unwrap_or_default();
    let done: u64 = offsets.iter().sum();
    update(&st, &tid, |v| {
        v.state = TransferState::Running;
        v.bytes_done = done;
    });
    answer("accepted", offsets)
}

fn answer(state: &str, offsets: Vec<u64>) -> Response {
    Json(OfferAnswer { state: state.into(), offsets }).into_response()
}

async fn wait_decision(mut rx: watch::Receiver<Option<bool>>, timeout: std::time::Duration) -> bool {
    match tokio::time::timeout(timeout, rx.wait_for(|d| d.is_some())).await {
        Ok(Ok(v)) => v.unwrap_or(false),
        _ => false,
    }
}

/// New offer: compute targets, pick up `.part` files left by an earlier try.
fn register(st: &Inner, peer: &str, offer: TransferOffer) -> Result<watch::Receiver<Option<bool>>, PathError> {
    let cfg = st.config();
    let root = cfg.download_dir.join("AutoSync");
    let mut files = Vec::new();
    for f in &offer.files {
        let target = root.join(sanitize_rel_path(&f.rel_path)?);
        let part = part_path(&target);
        let on_disk = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let received = if on_disk <= f.size { on_disk } else { 0 };
        files.push(RecvFile { entry: f.clone(), target, part, received, done: false, gen: 0, hash_failures: 0 });
    }
    let total: u64 = offer.files.iter().map(|f| f.size).sum();
    let have: u64 = files.iter().map(|f| f.received).sum();
    check_space(&root, total - have)?;

    let auto = cfg.auto_accept_from_paired;
    let peer_name = st.store.peer(peer).map(|p| p.name).unwrap_or_default();
    let view = TransferView {
        id: offer.transfer_id,
        peer: peer.to_string(),
        peer_name,
        direction: Direction::Receive,
        state: if auto { TransferState::Running } else { TransferState::Pending },
        files: offer.files.clone(),
        bytes_done: have,
        bytes_total: total,
        speed: 0,
        via: st.registry.view(peer).and_then(|p| p.via),
        saved_to: Some(root),
    };
    let (tx, rx) = watch::channel(if auto { Some(true) } else { None });
    let mut e = Entry::new(view.clone());
    e.decision = Some(tx);
    e.recv_files = files;
    st.transfers.insert(e);
    st.emit(super::event_for(&view));
    Ok(rx)
}

/// User answered an offer.
pub fn respond(st: &Inner, id: &Uuid, accept: bool) {
    st.transfers.with(id, |e| {
        if let Some(d) = &e.decision {
            let _ = d.send(Some(accept));
        }
    });
}

#[derive(Deserialize)]
pub struct OffsetQuery {
    #[serde(default)]
    offset: u64,
}

/// `GET /v1/transfers/{tid}/{fid}`
pub async fn status(
    State(st): State<St>,
    Extension(caller): Extension<Caller>,
    UrlPath((tid, fid)): UrlPath<(String, u32)>,
) -> Response {
    let Ok(tid) = Uuid::parse_str(&tid) else { return err(StatusCode::NOT_FOUND, "unknown transfer") };
    let peer = caller_id(&caller);
    let r = st.transfers.with(&tid, |e| {
        if e.view.peer != peer {
            return None;
        }
        e.recv_files.get(fid as usize).map(|f| PutAnswer {
            status: if f.done { "done".into() } else { "partial".into() },
            received: if f.done { f.entry.size } else { f.received },
        })
    });
    match r.flatten() {
        Some(a) => Json(a).into_response(),
        None => err(StatusCode::NOT_FOUND, "unknown transfer"),
    }
}

/// `DELETE /v1/transfers/{tid}` — the other side cancelled (either direction).
pub async fn delete(State(st): State<St>, Extension(caller): Extension<Caller>, UrlPath(tid): UrlPath<String>) -> Response {
    let Ok(tid) = Uuid::parse_str(&tid) else { return StatusCode::NOT_FOUND.into_response() };
    let owner = st.transfers.with(&tid, |e| e.view.peer.clone());
    match owner {
        Some(p) if p == caller_id(&caller) => {
            cancel_local(&st, &tid);
            StatusCode::OK.into_response()
        }
        Some(_) => StatusCode::FORBIDDEN.into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `PUT /v1/transfers/{tid}/{fid}?offset=N` — file bytes from offset N.
pub async fn put(
    State(st): State<St>,
    Extension(caller): Extension<Caller>,
    UrlPath((tid, fid)): UrlPath<(String, u32)>,
    Query(q): Query<OffsetQuery>,
    body: Body,
) -> Response {
    let Ok(tid) = Uuid::parse_str(&tid) else { return err(StatusCode::NOT_FOUND, "unknown transfer") };
    let peer = caller_id(&caller);
    let fid = fid as usize;

    // Claim the file for this writer.
    enum Start {
        Go { gen: u64, part: std::path::PathBuf, size: u64 },
        Reply(Response),
    }
    let start = st.transfers.with(&tid, |e| {
        if e.view.peer != peer {
            return Start::Reply(err(StatusCode::FORBIDDEN, "not your transfer"));
        }
        match &e.view.state {
            TransferState::Cancelled => return Start::Reply(err(StatusCode::GONE, "cancelled")),
            TransferState::Running => {}
            TransferState::Paused => e.view.state = TransferState::Running,
            _ => return Start::Reply(err(StatusCode::CONFLICT, "not accepted")),
        }
        let Some(f) = e.recv_files.get_mut(fid) else { return Start::Reply(err(StatusCode::NOT_FOUND, "unknown file")) };
        if f.done {
            return Start::Reply(Json(PutAnswer { status: "done".into(), received: f.entry.size }).into_response());
        }
        if q.offset == 0 {
            f.received = 0;
        } else if q.offset != f.received {
            return Start::Reply(
                (StatusCode::CONFLICT, Json(PutAnswer { status: "partial".into(), received: f.received })).into_response(),
            );
        }
        f.gen += 1;
        Start::Go { gen: f.gen, part: f.part.clone(), size: f.entry.size }
    });
    let (gen, part, size) = match start {
        None => return err(StatusCode::NOT_FOUND, "unknown transfer"),
        Some(Start::Reply(r)) => return r,
        Some(Start::Go { gen, part, size }) => (gen, part, size),
    };

    let mut file = match open_part(&part, q.offset) {
        Ok(f) => f,
        Err(e) => {
            fail(&st, &tid, format!("Không ghi được file: {e}"));
            return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
    };
    let cancel = st.transfers.cancel_token(&tid).unwrap_or_default();
    let mut stream = body.into_data_stream();
    loop {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => return err(StatusCode::GONE, "cancelled"),
            c = stream.next() => c,
        };
        let Some(Ok(bytes)) = chunk else { break };
        // Write under the registry lock so a newer writer can never interleave.
        let ok = st.transfers.with(&tid, |e| {
            let f = &mut e.recv_files[fid];
            if f.gen != gen || f.received + bytes.len() as u64 > size {
                return Err("superseded or too long");
            }
            file.write_all(&bytes).map_err(|_| "write failed")?;
            f.received += bytes.len() as u64;
            Ok(())
        });
        match ok {
            Some(Ok(())) => {}
            Some(Err(why)) if why == "write failed" => {
                fail(&st, &tid, "Lỗi ghi file (đầy ổ đĩa?)".into());
                return err(StatusCode::INSUFFICIENT_STORAGE, why);
            }
            _ => return err(StatusCode::CONFLICT, "superseded"),
        }
        let done = total_received(&st, &tid);
        update(&st, &tid, |v| v.bytes_done = done);
    }
    let _ = file.flush();
    drop(file);

    let received = st.transfers.with(&tid, |e| e.recv_files[fid].received).unwrap_or(0);
    if received < size {
        return Json(PutAnswer { status: "partial".into(), received }).into_response();
    }
    finish_file(&st, &tid, fid, &part).await
}

fn open_part(part: &Path, offset: u64) -> std::io::Result<std::fs::File> {
    if let Some(dir) = part.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(part)?;
    f.set_len(offset)?;
    f.seek(SeekFrom::Start(offset))?;
    Ok(f)
}

fn total_received(st: &Inner, tid: &Uuid) -> u64 {
    st.transfers
        .with(tid, |e| e.recv_files.iter().map(|f| if f.done { f.entry.size } else { f.received }).sum())
        .unwrap_or(0)
}

fn fail(st: &Inner, tid: &Uuid, reason: String) {
    update(st, tid, |v| v.state = TransferState::Failed(reason));
}

/// Verifies BLAKE3, then moves the `.part` to a free final name.
async fn finish_file(st: &St, tid: &Uuid, fid: usize, part: &Path) -> Response {
    let expected = st.transfers.with(tid, |e| e.recv_files[fid].entry.blake3.clone()).unwrap_or_default();
    let p = part.to_path_buf();
    let actual = tokio::task::spawn_blocking(move || hash_file(&p)).await.ok().and_then(|r| r.ok());
    if actual.as_deref() != Some(expected.as_str()) {
        let _ = std::fs::remove_file(part);
        let failures = st
            .transfers
            .with(tid, |e| {
                let f = &mut e.recv_files[fid];
                f.received = 0;
                f.hash_failures += 1;
                f.hash_failures
            })
            .unwrap_or(2);
        if failures >= 2 {
            fail(st, tid, "File nhận được không khớp mã kiểm tra (đã thử lại 1 lần)".into());
        }
        let done = total_received(st, tid);
        update(st, tid, |v| v.bytes_done = done);
        return Json(PutAnswer { status: "hash_mismatch".into(), received: 0 }).into_response();
    }

    let target = st.transfers.with(tid, |e| e.recv_files[fid].target.clone()).unwrap_or_default();
    let final_path = unique_path(&target);
    if let Err(e) = std::fs::rename(part, &final_path) {
        fail(st, tid, format!("Không đổi tên file: {e}"));
        return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let all_done = st
        .transfers
        .with(tid, |e| {
            e.recv_files[fid].done = true;
            e.recv_files.iter().all(|f| f.done)
        })
        .unwrap_or(false);
    let done = total_received(st, tid);
    update(st, tid, |v| {
        v.bytes_done = done;
        if all_done {
            v.state = TransferState::Done;
        }
    });
    let size = st.transfers.with(tid, |e| e.recv_files[fid].entry.size).unwrap_or(0);
    Json(PutAnswer { status: "done".into(), received: size }).into_response()
}

pub fn hash_file(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = blake3::Hasher::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}
