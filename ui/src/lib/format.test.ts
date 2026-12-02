import { describe, expect, test } from "bun:test";
import { formatAgo, formatBytes, formatEta, formatSpeed, percent } from "./format";

describe("formatBytes", () => {
  test("bytes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
  });
  test("one decimal below 10, none above", () => {
    expect(formatBytes(1024)).toBe("1 KB");
    expect(formatBytes(240 * 1024)).toBe("240 KB");
    expect(formatBytes(8.4 * 1024 ** 2)).toBe("8.4 MB");
    expect(formatBytes(34 * 1024 ** 2)).toBe("34 MB");
    expect(formatBytes(1.2 * 1024 ** 3)).toBe("1.2 GB");
    expect(formatBytes(212 * 1024 ** 3)).toBe("212 GB");
  });
  test("rounding never shows 1024 of a unit", () => {
    expect(formatBytes(1024 * 1024 - 1)).toBe("1 MB");
  });
});

describe("formatSpeed", () => {
  test("per second", () => {
    expect(formatSpeed(84 * 1024 ** 2)).toBe("84 MB/s");
    expect(formatSpeed(0)).toBe("0 B/s");
  });
});

describe("formatEta", () => {
  test("seconds, minutes, hours", () => {
    expect(formatEta(43 * 100, 100)).toBe("còn ~43 giây");
    expect(formatEta(150 * 100, 100)).toBe("còn ~3 phút");
    expect(formatEta(2 * 3600 * 100, 100)).toBe("còn ~2 giờ");
  });
  test("unknown when there is no speed or nothing left", () => {
    expect(formatEta(1000, 0)).toBe("");
    expect(formatEta(0, 100)).toBe("");
  });
});

describe("formatAgo", () => {
  const now = 1_700_000_000_000;
  test("relative Vietnamese wording", () => {
    expect(formatAgo(now - 5_000, now)).toBe("vừa xong");
    expect(formatAgo(now - 2 * 60_000, now)).toBe("2 phút trước");
    expect(formatAgo(now - 3 * 3_600_000, now)).toBe("3 giờ trước");
    expect(formatAgo(now - 4 * 86_400_000, now)).toBe("4 ngày trước");
  });
  test("clock skew in the future counts as just now", () => {
    expect(formatAgo(now + 10_000, now)).toBe("vừa xong");
  });
});

describe("percent", () => {
  test("clamped integer percent", () => {
    expect(percent(50, 200)).toBe(25);
    expect(percent(0, 0)).toBe(0);
    expect(percent(300, 200)).toBe(100);
  });
});
