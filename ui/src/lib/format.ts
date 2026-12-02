// Human-readable sizes, speeds and times (Vietnamese wording, as in the drawing).
const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** 1024-based; one decimal below 10 ("8.4 MB"), none above ("34 MB"). */
export function formatBytes(n: number): string {
  let v = Math.max(0, n);
  let u = 0;
  while (v >= 1024 && u < UNITS.length - 1) {
    v /= 1024;
    u++;
  }
  if (u === 0) return Math.round(v) + " B";
  let text = v < 10 ? (Math.round(v * 10) / 10).toString() : Math.round(v).toString();
  // 1023.9 KB rounds to "1024 KB": show it as the next unit.
  if (Number(text) >= 1024 && u < UNITS.length - 1) {
    u++;
    text = "1";
  }
  return text + " " + UNITS[u];
}

export function formatSpeed(bytesPerSec: number): string {
  return formatBytes(bytesPerSec) + "/s";
}

/** Time left for a transfer; "" when it cannot be estimated. */
export function formatEta(bytesLeft: number, bytesPerSec: number): string {
  if (bytesLeft <= 0 || bytesPerSec <= 0) return "";
  const s = Math.ceil(bytesLeft / bytesPerSec);
  if (s < 60) return "còn ~" + s + " giây";
  if (s < 3600) return "còn ~" + Math.round(s / 60) + " phút";
  return "còn ~" + Math.round(s / 3600) + " giờ";
}

export function formatAgo(t: number, now: number = Date.now()): string {
  const s = Math.floor((now - t) / 1000);
  if (s < 60) return "vừa xong";
  if (s < 3600) return Math.floor(s / 60) + " phút trước";
  if (s < 86400) return Math.floor(s / 3600) + " giờ trước";
  return Math.floor(s / 86400) + " ngày trước";
}

/** Integer 0..100. */
export function percent(done: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((done / total) * 100)));
}
