// Typed wrappers around the Rust commands (src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";

export type Quality = "best" | "2160" | "1440" | "1080" | "720" | "480" | "360" | "audio";
export type CookieSource =
  | "none" | "builtin" | "chrome" | "firefox" | "safari" | "edge" | "brave" | "chromium" | "opera" | "vivaldi";

export interface Settings {
  downloadDir: string;
  ytdlpPath: string;
  ffmpegPath: string;
  defaultQuality: Quality;
  container: "mp4" | "mkv" | "webm";
  audioFormat: "best" | "mp3" | "m4a" | "opus";
  cookieSource: CookieSource;
  blockAds: boolean;
  blockMalware: boolean;
  blockPopups: boolean;
  adAllowlist: string[];
  maxConcurrent: number;
  homePage: string;
  showOverlay: boolean;
}

export interface ToolInfo {
  name: string;
  path: string | null;
  version: string | null;
  required: boolean;
  purpose: string;
}

export interface FormatInfo {
  id: string;
  ext: string;
  width: number | null;
  height: number | null;
  fps: number | null;
  vcodec: string | null;
  acodec: string | null;
  filesize: number | null;
  tbr: number | null;
  abr: number | null;
  protocol: string | null;
  note: string | null;
  kind: "av" | "video" | "audio";
}

export interface ProbeResult {
  sourceUrl: string;
  referer: string | null;
  title: string;
  thumbnail: string | null;
  duration: number | null;
  extractor: string;
  webpageUrl: string | null;
  uploader: string | null;
  isLive: boolean;
  playlistCount: number | null;
  drmRemoved: boolean;
  formats: FormatInfo[];
}

export type JobStatus = "queued" | "downloading" | "processing" | "done" | "error" | "cancelled";

export interface JobInfo {
  id: string;
  url: string;
  title: string;
  thumbnail: string | null;
  quality: string;
  status: JobStatus;
  progress: number;
  downloadedBytes: number | null;
  totalBytes: number | null;
  speed: number | null;
  eta: number | null;
  part: number;
  stage: string | null;
  filePath: string | null;
  error: string | null;
  createdAt: number;
  finishedAt: number | null;
}

export interface DownloadRequest {
  url: string;
  title?: string | null;
  thumbnail?: string | null;
  referer?: string | null;
  formatId?: string | null;
  formatNeedsAudio?: boolean;
  quality?: Quality;
}

export type MediaKind = "hls" | "dash" | "mss" | "video" | "audio";

export interface DetectedMedia {
  id: string;
  url: string;
  kind: MediaKind;
  mime: string | null;
  pageUrl: string;
  pageTitle: string;
  frameUrl: string;
  detectedAt: number;
}

export interface PickedVideo {
  pageUrl: string;
  pageTitle: string;
  frameUrl: string;
  directUrl: string | null;
  isBlob: boolean;
  width: number | null;
  height: number | null;
  duration: number | null;
  candidates: DetectedMedia[];
}

export interface BrowserState {
  url: string;
  title: string;
  loading: boolean;
}

export interface BlockedNavigation {
  url: string;
  reason: "malware" | "scheme" | "popup" | "download";
}

export interface BlockedEntry {
  host: string;
  category: "ads" | "malware";
  at: number;
}

export interface ListInfo {
  id: string;
  name: string;
  category: "ads" | "malware";
  downloaded: boolean;
  updatedAt: number | null;
}

export interface BlockerStatus {
  adsEnabled: boolean;
  malwareEnabled: boolean;
  blockedAds: number;
  blockedMalware: number;
  updating: boolean;
  ready: boolean;
  lists: ListInfo[];
  recent: BlockedEntry[];
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  toolStatus: () => invoke<{ tools: ToolInfo[] }>("tool_status"),
  probe: (url: string, referer?: string | null) =>
    invoke<ProbeResult>("probe", { request: { url, referer: referer ?? null } }),
  startDownload: (request: DownloadRequest) => invoke<JobInfo>("start_download", { request }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  clearFinished: () => invoke<void>("clear_finished"),
  browserOpen: (url?: string) => invoke<string>("browser_open", { url: url ?? null }),
  browserNavigate: (url: string) => invoke<string>("browser_navigate", { url }),
  browserHistory: (direction: "back" | "forward") => invoke<void>("browser_history", { direction }),
  browserReload: () => invoke<void>("browser_reload"),
  browserClose: () => invoke<void>("browser_close"),
  listDetected: () => invoke<DetectedMedia[]>("list_detected"),
  clearDetected: () => invoke<void>("clear_detected"),
  blockerStatus: () => invoke<BlockerStatus>("blocker_status"),
  updateFilterLists: () => invoke<string[]>("update_filter_lists"),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}
