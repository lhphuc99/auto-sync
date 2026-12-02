import { useState } from "react";
import { ArrowDown, ArrowDownUp, ArrowUp, Check, File, FolderOpen, Image, Pause, RefreshCw, TriangleAlert, X } from "lucide-react";
import { api, errorText, type FileEntry, type TransferView } from "../api";
import { Empty, PageHeader, ProgressBar, SectionLabel, ViaChip, useApp } from "../components/ui";
import { formatBytes, formatEta, formatSpeed, percent } from "../lib/format";
import { isFinished } from "../lib/state";

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|heic|heif|bmp|svg|avif)$/i;
const baseName = (p: string) => p.split("/").pop() ?? p;

/** "a.txt", "project-backup/" (all files in one folder) or "12 file". */
function title(t: TransferView): { name: string; count?: string } {
  if (t.files.length === 1) return { name: baseName(t.files[0].rel_path) };
  const tops = new Set(t.files.map((f) => (f.rel_path.includes("/") ? f.rel_path.split("/")[0] : "")));
  const [top] = tops;
  if (tops.size === 1 && top) return { name: top + "/", count: t.files.length + " file" };
  return { name: t.files.length + " file" };
}

function FileChips({ files }: { files: FileEntry[] }) {
  const shown = files.slice(0, 3);
  return (
    <div className="files">
      {shown.map((f) => (
        <span className="fchip" key={f.file_id}>
          {IMAGE_EXT.test(f.rel_path) ? <Image size={14} /> : <File size={14} />}
          {baseName(f.rel_path)}
        </span>
      ))}
      {files.length > shown.length && <span className="fchip muted">+{files.length - shown.length} file</span>}
    </div>
  );
}

export function Transfers() {
  const { state, go, warn } = useApp();
  const [busy, setBusy] = useState<string | null>(null);

  const run = async (key: string, f: () => Promise<unknown>) => {
    setBusy(key);
    try {
      await f();
    } catch (e) {
      warn(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const downloadDir = state.config?.download_dir ?? "";
  const offers = state.transfers.filter((t) => t.direction === "receive" && t.state.state === "pending");
  const running = state.transfers.filter((t) => !isFinished(t) && !offers.includes(t));
  const finished = state.transfers.filter(isFinished);
  const cancel = (t: TransferView) => void run(t.id, () => api.cancelTransfer(t.id));
  const openFolder = (path: string) => void run("open", () => api.openFolder(path));

  return (
    <>
      <PageHeader title="Truyền file" sub={downloadDir && "Lưu vào " + downloadDir}>
        <button className="btn" disabled={!downloadDir} onClick={() => openFolder(downloadDir)}>
          <FolderOpen size={18} />
          Mở thư mục nhận
        </button>
      </PageHeader>

      <div className="stack">
        {offers.map((t) => {
          const { name, count } = title(t);
          return (
            <div className="card tcard pending" key={t.id}>
              <div className="tline">
                <div className="dir down">
                  <ArrowDown size={22} />
                </div>
                <div className="grow">
                  <b>
                    {t.peer_name} muốn gửi {t.files.length} file
                  </b>
                  <div className="muted small">
                    {count ? "Thư mục " : ""}
                    <b style={{ color: "var(--fg-2)" }}>{name}</b> · <span className="num">{formatBytes(t.bytes_total)}</span>
                  </div>
                </div>
                <button className="btn" disabled={busy === t.id} onClick={() => void run(t.id, () => api.respondTransfer(t.id, false))}>
                  Từ chối
                </button>
                <button className="btn primary" disabled={busy === t.id} onClick={() => void run(t.id, () => api.respondTransfer(t.id, true))}>
                  <Check size={18} />
                  Nhận
                </button>
              </div>
              <FileChips files={t.files} />
            </div>
          );
        })}
      </div>

      {state.transfers.length === 0 && (
        <Empty icon={<ArrowDownUp size={28} />} title="Chưa có lượt truyền file nào">
          Kéo file vào một máy ở màn Thiết bị để gửi.
        </Empty>
      )}

      {running.length > 0 && (
        <>
          <SectionLabel>Đang chạy</SectionLabel>
          <div className="stack">
            {running.map((t) => {
              const { name, count } = title(t);
              const paused = t.state.state === "paused";
              const waiting = t.state.state === "pending";
              const pct = percent(t.bytes_done, t.bytes_total);
              const to = t.direction === "send" ? "tới " : "từ ";
              return (
                <div className="card tcard" key={t.id} style={paused ? { borderColor: "rgba(251,191,36,.3)" } : undefined}>
                  <div className="tline">
                    <div className={"dir " + (t.direction === "send" ? "up" : "down")}>
                      {t.direction === "send" ? <ArrowUp size={22} /> : <ArrowDown size={22} />}
                    </div>
                    <div className="grow">
                      <b className="trunc">{name}</b> {count && <span className="muted small">{count}</span>}
                      <div className="muted small">
                        {to}
                        {t.peer_name}
                        {paused && " · mất kết nối, đang thử lại"}
                        {waiting && " · chờ máy kia đồng ý"}
                      </div>
                    </div>
                    {paused ? (
                      <span className="chip c-warn">
                        <Pause size={12} strokeWidth={2.2} />
                        Đang chờ nối lại
                      </span>
                    ) : (
                      <ViaChip via={t.via} />
                    )}
                    <button className="btn ghost icon" aria-label="Hủy" title="Hủy" disabled={busy === t.id} onClick={() => cancel(t)}>
                      <X size={18} />
                    </button>
                  </div>
                  <ProgressBar value={pct} tone={paused ? "wait" : undefined} />
                  <div className="tstats num">
                    <span>
                      <b>{formatBytes(t.bytes_done)}</b> / {formatBytes(t.bytes_total)} · {pct}%
                    </span>
                    {paused ? (
                      <span>Sẽ gửi tiếp từ byte đã nhận</span>
                    ) : (
                      t.speed > 0 && (
                        <span>
                          <b>{formatSpeed(t.speed)}</b>
                          {formatEta(t.bytes_total - t.bytes_done, t.speed) && " · " + formatEta(t.bytes_total - t.bytes_done, t.speed)}
                        </span>
                      )
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </>
      )}

      {finished.length > 0 && (
        <>
          <SectionLabel>Gần đây</SectionLabel>
          <div className="stack">
            {finished.map((t) => {
              const { name, count } = title(t);
              const ok = t.state.state === "done";
              const to = (t.direction === "send" ? "tới " : "từ ") + t.peer_name;
              let detail: string;
              switch (t.state.state) {
                case "done":
                  detail = to + " · " + formatBytes(t.bytes_total) + " · đã kiểm tra toàn vẹn";
                  break;
                case "failed":
                  detail = to + " · " + t.state.reason;
                  break;
                case "rejected":
                  detail = to + " · đã bị từ chối";
                  break;
                default:
                  detail = to + " · đã hủy";
              }
              return (
                <div className="card lrow" key={t.id}>
                  <div className={"dir " + (ok ? (t.direction === "send" ? "up" : "down") : "fail")}>
                    {ok ? <Check size={18} /> : <TriangleAlert size={18} />}
                  </div>
                  <div className="grow">
                    <b className="trunc">{name}</b> {count && <span className="muted small">{count}</span>}
                    <div className="small" style={{ color: ok ? "var(--fg-3)" : "#fca5a5" }}>
                      {detail}
                    </div>
                  </div>
                  {ok && t.direction === "receive" && (
                    <button className="btn" onClick={() => openFolder(t.saved_to ?? downloadDir)}>
                      <FolderOpen size={18} />
                      Mở thư mục
                    </button>
                  )}
                  {!ok && t.direction === "send" && (
                    <button className="btn" title="Chọn lại file và kéo vào máy nhận ở màn Thiết bị" onClick={() => go("devices")}>
                      <RefreshCw size={18} />
                      Gửi lại
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </>
      )}
    </>
  );
}
