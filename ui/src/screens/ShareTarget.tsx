// Android share sheet target (Req 9.2): pick a device for the files or text
// another app shared into AutoSync.
import { useState } from "react";
import { ClipboardList, FileText, Send, X } from "lucide-react";
import { api, errorText, type SharedItems } from "../api";
import { DeviceIcon, useApp } from "../components/ui";
import { sortPeers } from "../lib/state";

export function ShareTarget({ share, onClose }: { share: SharedItems; onClose: () => void }) {
  const { state, go, warn } = useApp();
  const peers = sortPeers(state.peers).filter((p) => p.paired);
  const [to, setTo] = useState<string | null>(() => {
    const online = peers.filter((p) => p.online);
    return online.length === 1 ? online[0].device_id : null;
  });
  const [busy, setBusy] = useState(false);
  const names = share.paths.map((p) => p.split("/").pop() ?? p);

  const sendFiles = async () => {
    if (!to) return;
    setBusy(true);
    try {
      await api.sendFiles(to, share.paths);
      onClose();
      go("transfers");
    } catch (e) {
      warn("Không gửi được: " + errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const sendText = async () => {
    setBusy(true);
    try {
      await api.shareText(share.text ?? "");
      onClose();
      go("clipboard");
    } catch (e) {
      warn("Không gửi được: " + errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="scrim share-scrim" role="dialog" aria-modal="true" aria-label="Gửi bằng AutoSync">
      <div className="sheet">
        <div className="handle" />
        <div className="row">
          <b className="grow" style={{ fontSize: 17 }}>
            Gửi bằng AutoSync
          </b>
          <button className="btn ghost icon" aria-label="Đóng" onClick={onClose}>
            <X size={18} />
          </button>
        </div>

        {share.paths.length > 0 ? (
          <>
            <div className="files" style={{ margin: "12px 0 16px" }}>
              {names.slice(0, 4).map((n) => (
                <span className="fchip trunc" key={n} style={{ maxWidth: "100%" }}>
                  <FileText size={14} />
                  {n}
                </span>
              ))}
              {names.length > 4 && <span className="fchip">+{names.length - 4} file</span>}
            </div>
            {peers.length === 0 ? (
              <p className="muted small">Chưa ghép đôi máy nào. Mở AutoSync và ghép đôi trước.</p>
            ) : (
              <div className="targets">
                {peers.map((p) => (
                  <button
                    key={p.device_id}
                    className={"target" + (to === p.device_id ? " sel" : "") + (p.online ? "" : " off")}
                    disabled={!p.online}
                    onClick={() => setTo(p.device_id)}
                  >
                    <DeviceIcon platform={p.platform} />
                    <span className="trunc" style={{ maxWidth: "100%" }}>
                      {p.name}
                    </span>
                    <span className="muted" style={{ fontSize: 11 }}>
                      {p.online ? (p.via === "tailscale" ? "Tailscale" : "LAN") : "Offline"}
                    </span>
                  </button>
                ))}
              </div>
            )}
            <button className="btn primary lg" style={{ width: "100%", justifyContent: "center", marginTop: 16 }} disabled={!to || busy} onClick={() => void sendFiles()}>
              <Send size={18} />
              {busy ? "Đang gửi…" : "Gửi"}
            </button>
          </>
        ) : (
          <>
            <p className="selectable" style={{ margin: "12px 0 16px", padding: 12, borderRadius: 12, background: "var(--bg)", maxHeight: 160, overflow: "auto", wordBreak: "break-word" }}>
              {share.text}
            </p>
            <button className="btn primary lg" style={{ width: "100%", justifyContent: "center" }} disabled={busy} onClick={() => void sendText()}>
              <ClipboardList size={18} />
              Gửi vào clipboard mọi máy
            </button>
          </>
        )}
      </div>
    </div>
  );
}
