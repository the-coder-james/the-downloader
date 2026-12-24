import type { FormatInfo, MediaKind, Quality } from "./api";
import { locale, t, type Key } from "../i18n";

/** Quality choices offered for a download. */
export const PRESETS: { value: Quality }[] = [{ value: "best" }, { value: "1080" }, { value: "720" }, { value: "480" }, { value: "audio" }];

/** "Best", "1080p", "Audio only". */
export function presetLabel(q: Quality): string {
  return q === "best" ? t("Best") : q === "audio" ? t("Audio only") : `${q}p`;
}

export function bytes(n: number | null | undefined): string {
  if (n == null || !isFinite(n) || n < 0) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function speed(n: number | null | undefined): string {
  const b = bytes(n);
  return b ? `${b}/s` : "";
}

export function duration(sec: number | null | undefined): string {
  if (sec == null || !isFinite(sec) || sec < 0) return "";
  const s = Math.round(sec);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  const mm = h ? String(m).padStart(2, "0") : String(m);
  return `${h ? `${h}:` : ""}${mm}:${String(r).padStart(2, "0")}`;
}

export function host(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Last path segment, for showing a long stream URL compactly. */
export function fileName(url: string): string {
  try {
    const u = new URL(url);
    const last = u.pathname.split("/").filter(Boolean).pop() ?? u.host;
    return decodeURIComponent(last);
  } catch {
    return url;
  }
}

const KIND_LABEL: Record<MediaKind, Key> = {
  hls: "HLS stream",
  dash: "DASH stream",
  mss: "Smooth stream",
  video: "Video file",
  audio: "Audio file",
};

/** "HLS stream", "Video file"… */
export function kindLabel(kind: MediaKind): string {
  return t(KIND_LABEL[kind]);
}

function shortCodec(c: string | null): string {
  if (!c) return "";
  const base = c.split(".")[0].toLowerCase();
  const map: Record<string, string> = {
    avc1: "H.264", avc3: "H.264", h264: "H.264", hev1: "H.265", hvc1: "H.265", hevc: "H.265",
    vp9: "VP9", vp09: "VP9", av01: "AV1", mp4a: "AAC", opus: "Opus", vorbis: "Vorbis",
    "ec-3": "E-AC-3", "ac-3": "AC-3", mp3: "MP3", flac: "FLAC",
  };
  return map[base] ?? base;
}

export function formatLabel(f: FormatInfo): { main: string; detail: string } {
  if (f.kind === "audio") {
    const kbps = f.abr ?? f.tbr;
    return {
      main: `${t("Audio")}${f.language ? ` · ${languageName(f.language)}` : ""}${kbps ? ` · ${Math.round(kbps)} kbps` : ""}`,
      detail: [f.ext, shortCodec(f.acodec), f.note].filter(Boolean).join(" · "),
    };
  }
  const res = f.height ? `${f.height}p` : f.note ?? f.id;
  const fps = f.fps && f.fps > 30 ? ` ${Math.round(f.fps)}fps` : "";
  return {
    main: `${res}${fps}`,
    detail: [
      f.ext,
      shortCodec(f.vcodec),
      f.kind === "video" ? t("+ best audio") : shortCodec(f.acodec),
      f.protocol?.startsWith("m3u8") ? "HLS" : f.protocol?.includes("dash") ? "DASH" : "",
    ]
      .filter(Boolean)
      .join(" · "),
  };
}

export function timeAgo(ms: number | null | undefined): string {
  if (!ms) return t("never");
  const s = Math.round((Date.now() - ms) / 1000);
  if (s < 60) return t("just now");
  if (s < 3600) return t("{n} min ago", { n: Math.floor(s / 60) });
  if (s < 86400) return t("{n} h ago", { n: Math.floor(s / 3600) });
  return t("{n} d ago", { n: Math.floor(s / 86400) });
}

let names: { locale: string; names: Intl.DisplayNames } | null = null;

/** "de" → "German", "pt-BR" → "Brazilian Portuguese", "en-orig" → "English (original)". Unknown codes stay as they are. */
export function languageName(code: string): string {
  const original = code.endsWith("-orig");
  const base = original ? code.slice(0, -5) : code;
  let name = base;
  try {
    if (names?.locale !== locale()) names = { locale: locale(), names: new Intl.DisplayNames(locale(), { type: "language" }) };
    name = names.names.of(base) ?? base;
  } catch {
    /* not a language tag the browser knows */
  }
  return original ? t("{name} (original)", { name }) : name;
}

/** "1:30" → 90, "1:02:03" → 3723, "45" → 45, "" → null; NaN for nonsense.
 *  With colons, minutes and seconds must be below 60 ("1:75" is NaN). */
export function parseTime(text: string): number | null {
  const t = text.trim();
  if (!t) return null;
  if (!/^\d+(:\d{1,2}){0,2}(\.\d+)?$/.test(t)) return NaN;
  const parts = t.split(":").map(Number);
  if (parts.length > 1 && parts.slice(1).some((p) => p >= 60)) return NaN;
  return parts.reduce((acc, part) => acc * 60 + part, 0);
}
