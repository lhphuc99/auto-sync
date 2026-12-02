//! Sending side: offer, stream each file, resume after errors.
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use bytes::Bytes;
use futures_util::future::select_ok;
use http_body_util::StreamBody;
use hyper::body::Frame;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::recv::hash_file;
use super::{update, Entry, OfferAnswer, PutAnswer};
use crate::node::Inner;
use crate::types::{Direction, FileEntry, TransferOffer, TransferState, TransferView, Via};

const CHUNK: usize = 64 * 1024;

/// Files to send with their relative path on the receiver (`dir/sub/file`).
pub fn collect(paths: &[PathBuf]) -> Result<Vec<(PathBuf, String)>> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let ft = e.file_type()?;
            let child = format!("{rel}/{name}");
            if ft.is_dir() {
                walk(&e.path(), &child, out)?;
            } else if ft.is_file() {
                out.push((e.path(), child));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for p in paths {
        let meta = std::fs::metadata(p)?;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        if meta.is_dir() {
            walk(p, &name, &mut out)?;
        } else if meta.is_file() {
            out.push((p.clone(), name));
        }
    }
    if out.is_empty() {
        bail!("không có file nào để gửi");
    }
    Ok(out)
}

pub async fn start(inner: Arc<Inner>, to: &str, paths: Vec<PathBuf>) -> Result<Uuid> {
    let Some(peer) = inner.store.peer(to) else { bail!("máy này chưa được ghép đôi") };
    let list = tokio::task::spawn_blocking(move || collect(&paths)).await??;
    let files: Vec<FileEntry> = list
        .iter()
        .enumerate()
        .map(|(i, (src, rel))| FileEntry {
            file_id: i as u32,
            rel_path: rel.clone(),
            size: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0),
            blake3: String::new(),
        })
        .collect();
    let id = Uuid::new_v4();
    let view = TransferView {
        id,
        peer: peer.device_id.clone(),
        peer_name: peer.name.clone(),
        direction: Direction::Send,
        state: TransferState::Pending,
        bytes_total: files.iter().map(|f| f.size).sum(),
        files,
        bytes_done: 0,
        speed: 0,
        via: None,
        saved_to: None,
    };
    let mut e = Entry::new(view.clone());
    e.sources = list.into_iter().map(|(s, _)| s).collect();
    inner.transfers.insert(e);
    inner.emit(super::event_for(&view));
    tokio::spawn(run(inner, id));
    Ok(id)
}

enum Outcome {
    Done,
    Rejected,
    Cancelled,
    Failed(String),
}

async fn run(inner: Arc<Inner>, id: Uuid) {
    let Some((peer, sources, cancel, mut files)) =
        inner.transfers.with(&id, |e| (e.view.peer.clone(), e.sources.clone(), e.cancel.clone(), e.view.files.clone()))
    else {
        return;
    };

    // Integrity: BLAKE3 of every file, sent with the offer.
    for (f, src) in files.iter_mut().zip(&sources) {
        let p = src.clone();
        match tokio::task::spawn_blocking(move || hash_file(&p)).await {
            Ok(Ok(h)) => f.blake3 = h,
            _ => {
                update(&inner, &id, |v| v.state = TransferState::Failed(format!("Không đọc được {}", src.display())));
                return;
            }
        }
        if cancel.is_cancelled() {
            return;
        }
    }
    update(&inner, &id, |v| v.files = files.clone());

    let mut retried = vec![false; files.len()];
    let mut streak: Option<Instant> = None;
    let mut backoff = inner.timing.retry_base;
    loop {
        if cancel.is_cancelled() {
            return;
        }
        let before = inner.transfers.view(&id).map(|v| v.bytes_done).unwrap_or(0);
        let res = attempt(&inner, id, &peer, &files, &sources, &mut retried, &cancel).await;
        if cancel.is_cancelled() {
            return; // cancelled locally: state already set by cancel_local
        }
        let state = match res {
            Ok(Outcome::Done) => TransferState::Done,
            Ok(Outcome::Rejected) => TransferState::Rejected,
            Ok(Outcome::Cancelled) => TransferState::Cancelled,
            Ok(Outcome::Failed(why)) => TransferState::Failed(why),
            Err(why) => {
                let after = inner.transfers.view(&id).map(|v| v.bytes_done).unwrap_or(0);
                if after > before {
                    streak = None;
                    backoff = inner.timing.retry_base;
                }
                let since = *streak.get_or_insert_with(Instant::now);
                if since.elapsed() >= inner.timing.retry_total {
                    let mins = inner.timing.retry_total.as_secs().div_ceil(60);
                    update(&inner, &id, |v| {
                        v.state = TransferState::Failed(format!("Không nối lại được sau {mins} phút ({why})"))
                    });
                    return;
                }
                log::info!("transfer {id}: {why}; retry in {backoff:?}");
                update(&inner, &id, |v| v.state = TransferState::Paused);
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(backoff) => {}
                }
                backoff = (backoff * 2).min(inner.timing.retry_max);
                continue;
            }
        };
        update(&inner, &id, |v| {
            if state == TransferState::Done {
                v.bytes_done = v.bytes_total;
            }
            v.state = state;
        });
        return;
    }
}

/// First address of `peer` that answers a pinned hello (LAN, Tailscale, stored…).
async fn pick_addr(inner: &Arc<Inner>, peer: &str) -> Option<SocketAddr> {
    let mut cands: Vec<SocketAddr> = Vec::new();
    let stored: Vec<SocketAddr> = inner.store.peer(peer).map(|p| p.known_addrs.into_iter().map(|k| k.addr).collect()).unwrap_or_default();
    for a in inner.registry.best_addr(peer).into_iter().chain(inner.registry.routes(peer)).chain(stored) {
        if !cands.contains(&a) {
            cands.push(a);
        }
    }
    if cands.is_empty() {
        return None;
    }
    let tries = cands.into_iter().map(|a| {
        let inner = inner.clone();
        let peer = peer.to_string();
        Box::pin(async move { inner.probe(&peer, a, "known").await.map(|_| a) })
    });
    select_ok(tries).await.ok().map(|(a, _)| a)
}

async fn attempt(
    inner: &Arc<Inner>,
    id: Uuid,
    peer: &str,
    files: &[FileEntry],
    sources: &[PathBuf],
    retried: &mut [bool],
    cancel: &CancellationToken,
) -> Result<Outcome, String> {
    let addr = pick_addr(inner, peer).await.ok_or_else(|| "không kết nối được tới máy nhận".to_string())?;
    update(inner, &id, |v| v.via = Some(Via::of(addr.ip())));

    let offer = serde_json::to_vec(&TransferOffer { transfer_id: id, files: files.to_vec() }).map_err(|e| e.to_string())?;
    let wait = inner.timing.offer_timeout + Duration::from_secs(30);
    let r = inner
        .client
        .request_with_timeout(addr, Some(peer), "POST", "/v1/transfers", Some(offer), Some(wait))
        .await
        .map_err(|e| e.to_string())?;
    match r.status {
        200 => {}
        400 | 403 | 507 => {
            let msg = serde_json::from_slice::<serde_json::Value>(&r.body)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
                .unwrap_or_else(|| format!("máy nhận từ chối ({})", r.status));
            return Ok(Outcome::Failed(msg));
        }
        s => return Err(format!("máy nhận trả lỗi {s}")),
    }
    let ans: OfferAnswer = r.json().map_err(|e| e.to_string())?;
    match ans.state.as_str() {
        "accepted" => {}
        "rejected" => return Ok(Outcome::Rejected),
        "cancelled" => return Ok(Outcome::Cancelled),
        other => return Err(format!("unexpected answer {other}")),
    }
    let mut offsets = ans.offsets;
    offsets.resize(files.len(), 0);
    let sum: u64 = offsets.iter().sum();
    update(inner, &id, |v| {
        v.state = TransferState::Running;
        v.bytes_done = sum;
    });

    for (fid, f) in files.iter().enumerate() {
        loop {
            let off = offsets[fid].min(f.size);
            let base: u64 = offsets.iter().enumerate().filter(|(i, _)| *i != fid).map(|(_, o)| *o).sum::<u64>() + off;
            match put_file(inner, id, peer, addr, fid, &sources[fid], f.size, off, base, cancel).await {
                Put::Answer(a) if a.status == "done" => {
                    offsets[fid] = f.size;
                    break;
                }
                Put::Answer(a) if a.status == "hash_mismatch" => {
                    if retried[fid] {
                        return Ok(Outcome::Failed(format!(
                            "\"{}\" không khớp mã kiểm tra sau khi gửi lại (file nguồn bị thay đổi?)",
                            f.rel_path
                        )));
                    }
                    retried[fid] = true;
                    offsets[fid] = 0;
                }
                Put::Answer(a) | Put::Conflict(a) => {
                    let src_len = std::fs::metadata(&sources[fid]).map(|m| m.len()).unwrap_or(0);
                    if src_len != f.size {
                        return Ok(Outcome::Failed(format!("\"{}\" đã bị thay đổi trong lúc gửi", f.rel_path)));
                    }
                    offsets[fid] = a.received;
                }
                Put::Gone => return Ok(Outcome::Cancelled),
                Put::Error(e) => return Err(e),
            }
        }
    }
    Ok(Outcome::Done)
}

enum Put {
    Answer(PutAnswer),
    Conflict(PutAnswer),
    Gone,
    Error(String),
}

struct Source {
    file: tokio::fs::File,
    remaining: u64,
    sent: u64,
    started: Instant,
    rate: Option<u64>,
    inner: Arc<Inner>,
    id: Uuid,
    base: u64,
    cancel: CancellationToken,
}

#[allow(clippy::too_many_arguments)]
async fn put_file(
    inner: &Arc<Inner>,
    id: Uuid,
    peer: &str,
    addr: SocketAddr,
    fid: usize,
    src: &Path,
    size: u64,
    offset: u64,
    base: u64,
    cancel: &CancellationToken,
) -> Put {
    let mut file = match tokio::fs::File::open(src).await {
        Ok(f) => f,
        Err(e) => return Put::Error(format!("không mở được {}: {e}", src.display())),
    };
    if let Err(e) = file.seek(io::SeekFrom::Start(offset)).await {
        return Put::Error(e.to_string());
    }
    let state = Source {
        file,
        remaining: size - offset,
        sent: 0,
        started: Instant::now(),
        rate: inner.max_upload_rate,
        inner: inner.clone(),
        id,
        base,
        cancel: cancel.clone(),
    };
    let stream = futures_util::stream::unfold(Some(state), |st| async move {
        let mut st = st?;
        if st.remaining == 0 {
            return None;
        }
        if st.cancel.is_cancelled() {
            return Some((Err(io::Error::other("cancelled")), None));
        }
        let mut buf = vec![0u8; CHUNK.min(st.remaining as usize)];
        match st.file.read(&mut buf).await {
            Ok(0) => Some((Err(io::Error::new(io::ErrorKind::UnexpectedEof, "file shrank")), None)),
            Ok(n) => {
                buf.truncate(n);
                st.remaining -= n as u64;
                st.sent += n as u64;
                if let Some(rate) = st.rate.filter(|r| *r > 0) {
                    let want = Duration::from_secs_f64(st.sent as f64 / rate as f64);
                    let el = st.started.elapsed();
                    if want > el {
                        tokio::time::sleep(want - el).await;
                    }
                }
                let done = st.base + st.sent;
                update(&st.inner, &st.id, |v| v.bytes_done = done);
                Some((Ok(Frame::data(Bytes::from(buf))), Some(st)))
            }
            Err(e) => Some((Err(e), None)),
        }
    });
    let path = format!("/v1/transfers/{id}/{fid}?offset={offset}");
    let r = match inner.client.send(addr, Some(peer), "PUT", &path, StreamBody::new(stream)).await {
        Ok(r) => r,
        Err(e) => return Put::Error(e.to_string()),
    };
    match r.status {
        200 => r.json().map(Put::Answer).unwrap_or_else(|e| Put::Error(e.to_string())),
        409 => match r.json::<PutAnswer>() {
            Ok(a) => Put::Conflict(a),
            Err(_) => Put::Error("conflict".into()),
        },
        410 => Put::Gone,
        404 => Put::Error("máy nhận không còn giữ lượt gửi này".into()),
        s => Put::Error(format!("máy nhận trả lỗi {s}: {}", String::from_utf8_lossy(&r.body))),
    }
}
