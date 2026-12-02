import { ArrowDownUp, ClipboardList, MonitorSmartphone, RefreshCw, SlidersHorizontal } from "lucide-react";
import { activeTransfers } from "../lib/state";
import { platformLabel, useApp, type Screen } from "./ui";

export const NAV: { id: Screen; label: string; Icon: typeof RefreshCw }[] = [
  { id: "devices", label: "Thiết bị", Icon: MonitorSmartphone },
  { id: "clipboard", label: "Clipboard", Icon: ClipboardList },
  { id: "transfers", label: "Truyền file", Icon: ArrowDownUp },
  { id: "settings", label: "Cài đặt", Icon: SlidersHorizontal },
];

export function Sidebar({ screen }: { screen: Screen }) {
  const { state, go } = useApp();
  const online = state.peers.filter((p) => p.paired && p.online).length;
  const active = activeTransfers(state).length;
  return (
    <aside className="side">
      <div className="brand">
        <span className="logo">
          <RefreshCw size={16} strokeWidth={2.2} />
        </span>
        AutoSync
      </div>
      <nav aria-label="Màn hình">
        {NAV.map(({ id, label, Icon }) => (
          <button key={id} className={"nav" + (screen === id ? " on" : "")} aria-current={screen === id ? "page" : undefined} onClick={() => go(id)}>
            <Icon size={18} strokeWidth={1.8} />
            {label}
            {id === "devices" && online > 0 && <span className="count">{online}</span>}
            {id === "transfers" && active > 0 && <span className="count hot">{active}</span>}
          </button>
        ))}
      </nav>
      {state.me && (
        <div className="me">
          <span className="dot" />
          <div className="grow">
            <b className="trunc">{state.me.name}</b>
            <span>
              {platformLabel(state.me.platform)} · đang chạy · :{state.me.port}
            </span>
          </div>
        </div>
      )}
    </aside>
  );
}
