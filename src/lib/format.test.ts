import { afterEach, describe, expect, it, vi } from "vitest";
import { bytes, duration, fileName, formatLabel, host, kindLabel, languageName, parseTime, presetLabel, speed, timeAgo } from "./format";
import { setLang } from "../i18n";
import type { FormatInfo } from "./api";

afterEach(() => {
  setLang("en");
  vi.useRealTimers();
});

describe("bytes and speed", () => {
  it("formats sizes", () => {
    expect(bytes(0)).toBe("0 B");
    expect(bytes(1023)).toBe("1023 B");
    expect(bytes(1024)).toBe("1.0 KB");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(150 * 1024 * 1024)).toBe("150 MB");
    expect(bytes(1024 ** 4)).toBe("1.0 TB");
    expect(bytes(1024 ** 5)).toBe("1024 TB");
  });
  it("shows nothing for missing or bad values", () => {
    for (const v of [null, undefined, -1, NaN, Infinity]) expect(bytes(v)).toBe("");
    expect(speed(null)).toBe("");
    expect(speed(1024 * 1024)).toBe("1.0 MB/s");
  });
});

describe("duration and parseTime", () => {
  it("formats durations", () => {
    expect(duration(59.6)).toBe("1:00");
    expect(duration(5)).toBe("0:05");
    expect(duration(3600)).toBe("1:00:00");
    expect(duration(3661)).toBe("1:01:01");
    expect(duration(-1)).toBe("");
    expect(duration(null)).toBe("");
  });
  it("reads times people type", () => {
    expect(parseTime("")).toBeNull();
    expect(parseTime("  ")).toBeNull();
    expect(parseTime("45")).toBe(45);
    expect(parseTime("90")).toBe(90);
    expect(parseTime("1:30")).toBe(90);
    expect(parseTime("1:02:03")).toBe(3723);
    expect(parseTime("1:30.5")).toBe(90.5);
  });
  it("refuses nonsense", () => {
    for (const t of ["1:2:3:4", "abc", "1:75", "1:99:00", "-5", "1::2"]) expect(parseTime(t)).toBeNaN();
  });
});

describe("addresses", () => {
  it("never throws on odd input", () => {
    expect(host("not a url")).toBe("not a url");
    expect(host("https://cdn.example.com:8443/x")).toBe("cdn.example.com:8443");
    expect(fileName("https://cdn.test/show/master.m3u8?token=1")).toBe("master.m3u8");
    expect(fileName("https://cdn.test/")).toBe("cdn.test");
    expect(fileName("https://cdn.test/a%20b.mp4")).toBe("a b.mp4");
    // A broken percent-escape is shown as it is.
    expect(fileName("https://cdn.test/x/%E0%A4%A")).toBe("https://cdn.test/x/%E0%A4%A");
    expect(fileName("plain text")).toBe("plain text");
  });
});

describe("timeAgo", () => {
  it("counts back from now", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-24T12:00:00Z"));
    const now = Date.now();
    expect(timeAgo(null)).toBe("never");
    expect(timeAgo(now - 10_000)).toBe("just now");
    expect(timeAgo(now - 5 * 60_000)).toBe("5 min ago");
    expect(timeAgo(now - 3 * 3600_000)).toBe("3 h ago");
    expect(timeAgo(now - 2 * 86_400_000)).toBe("2 d ago");
    setLang("ja");
    expect(timeAgo(now - 5 * 60_000)).toBe("5 分前");
    expect(timeAgo(now - 10_000)).toBe("たった今");
  });
});

describe("labels", () => {
  it("names languages in the interface language", () => {
    expect(languageName("en-orig")).toBe("English (original)");
    expect(languageName("de")).toBe("German");
    expect(languageName("not a tag")).toBe("not a tag");
    setLang("ja");
    expect(languageName("de")).toBe("ドイツ語");
    expect(languageName("en-orig")).toBe("英語（オリジナル）");
  });
  it("names presets and stream kinds", () => {
    expect(presetLabel("best")).toBe("Best");
    expect(presetLabel("720")).toBe("720p");
    expect(kindLabel("hls")).toBe("HLS stream");
    setLang("ja");
    expect(presetLabel("audio")).toBe("音声のみ");
    expect(kindLabel("video")).toBe("動画ファイル");
  });
  it("describes formats", () => {
    const base: FormatInfo = { id: "1", ext: "mp4", width: null, height: null, fps: null, vcodec: null, acodec: null, filesize: null, tbr: null, abr: null, protocol: null, note: null, kind: "av", language: null };
    expect(formatLabel({ ...base, kind: "audio", ext: "m4a", acodec: "mp4a.40.2", abr: 128, language: "de" })).toEqual({ main: "Audio · German · 128 kbps", detail: "m4a · AAC" });
    expect(formatLabel({ ...base, kind: "video", height: 1080, fps: 60, vcodec: "avc1.640028", protocol: "m3u8_native" })).toEqual({ main: "1080p 60fps", detail: "mp4 · H.264 · + best audio · HLS" });
    expect(formatLabel({ ...base, height: 720, vcodec: "vp09.00", acodec: "opus", ext: "webm", protocol: "http_dash_segments" })).toEqual({ main: "720p", detail: "webm · VP9 · Opus · DASH" });
    expect(formatLabel({ ...base, id: "hls-x" }).main).toBe("hls-x");
  });
});
