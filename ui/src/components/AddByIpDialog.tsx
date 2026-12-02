// Add a device by IP when automatic discovery cannot see it (Req 2.5).
import { useState, type FormEvent } from "react";
import { Keyboard } from "lucide-react";
import { api, errorText, type PeerView } from "../api";
import { Modal } from "./PairDialog";

export function AddByIpDialog({ onClose, onAdded }: { onClose: () => void; onAdded: (p: PeerView) => void }) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!input.trim()) return;
    setBusy(true);
    setErr(null);
    try {
      const peer = await api.addManualAddress(input.trim());
      onAdded(peer);
    } catch (e) {
      setErr(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal label="Thêm thiết bị bằng IP" onClose={onClose}>
      <form onSubmit={submit}>
        <div className="pairs">
          <span className="dev-ic">
            <Keyboard size={22} />
          </span>
        </div>
        <div style={{ fontSize: 17, fontWeight: 600 }}>Thêm bằng IP</div>
        <div className="muted small">Địa chỉ LAN hoặc Tailscale của máy kia, ví dụ 192.168.1.20 hoặc 100.74.55.81:47820</div>
        <input
          className="input mono"
          style={{ width: "100%", marginTop: 16, textAlign: "center" }}
          placeholder="IP hoặc IP:cổng"
          autoFocus
          value={input}
          onChange={(e) => setInput(e.target.value)}
          aria-label="Địa chỉ IP"
          spellCheck={false}
        />
        {err && (
          <div className="small" role="alert" style={{ color: "var(--err)", marginTop: 8 }}>
            {err}
          </div>
        )}
        <div className="act">
          <button type="button" className="btn" onClick={onClose}>
            Hủy
          </button>
          <button type="submit" className="btn primary" disabled={busy || !input.trim()}>
            {busy ? "Đang kết nối…" : "Kết nối"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
