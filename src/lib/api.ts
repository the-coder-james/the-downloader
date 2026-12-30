// Typed wrappers around the Rust commands (src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";
import { tr } from "../i18n/backend";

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
  /** Sites whose pages may open pop-ups while pop-ups are blocked. */
  popupAllowlist: string[];
  maxConcurrent: number;
  homePage: string;
  showOverlay: boolean;
  autoUpdateTools: boolean;
  /** Check GitHub once a day for a newer version of the app (a notice only). */
  checkAppUpdates: boolean;
  /** Tabs inside the main window, or a separate browser window. */
  browserMode: "embedded" | "window";
  /** Record pages visited in the built-in browser. */
  rememberHistory: boolean;
  /** Offer to download a copied video link when the app gets focus. */
  watchClipboard: boolean;
  /** Subtitles inside the video file, or .srt files next to it. */
  embedSubtitles: boolean;
  /** Optional filter lists switched on (ids). */
  extraLists: string[];
  /** DNS-over-HTTPS for the built-in browser: "off" or a provider. */
  dnsOverHttps: "off" | "cloudflare" | "quad9" | "mullvad";
  /** Check page addresses with Google Safe Browsing (key kept in the system's credential store). */
  safeBrowsing: boolean;
  /** Run uBlock-style scriptlets from the ad lists. */
  scriptlets: boolean;
  /** yt-dlp --limit-rate ("2M"); empty for none. */
  rateLimit: string;
  /** Proxy for downloads; empty for none. */
  downloadProxy: string;
  fileNames: "title-id" | "title" | "uploader-title" | "date-title";
  /** Interface language; "system" follows the OS. */
  language: "system" | "en" | "ja";
}

export interface BrowserTarget {
  id: string;
  name: string;
  firefox: boolean;
  /** The browser seems installed. */
  present: boolean;
  /** The app is registered with it. */
  connected: boolean;
}

/** The app's version and what the last check for a newer one found. */
export interface AppUpdateStatus {
  current: string;
  /** A newer published version; the UI opens it with openAppUpdate (no address is passed back). */
  latest: { version: string; url: string } | null;
  checkedAt: number | null;
  error: string | null;
}

export interface SafeBrowsingStatus {
  /** A key is saved. The key itself never comes back to the UI. */
  keySaved: boolean;
  lastError: string | null;
}

export type ToolName = "yt-dlp" | "ffmpeg" | "deno" | "N_m3u8DL-RE";

export interface ToolInfo {
  name: ToolName;
  path: string | null;
  version: string | null;
  required: boolean;
  purpose: string;
  /** Which copy is in use; null when not found. */
  source: "custom" | "managed" | "system" | null;
  /** The app can download this tool on this system. */
  canManage: boolean;
  /** The app has its own copy. */
  managed: boolean;
  updateAvailable: boolean;
  checkedAt: number | null;
  installing: boolean;
  /** Too old to be used (a yt-dlp with a known security problem). */
  tooOld: boolean;
}

export interface ToolProgress {
  tool: ToolName;
  stage: "downloading" | "verifying" | "extracting" | "done" | "error";
  downloaded: number;
  total: number | null;
  part: number;
  parts: number;
  message: string | null;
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
  language: string | null;
}

export interface PlaylistEntry {
  url: string;
  title: string;
  duration: number | null;
  thumbnail: string | null;
}

export interface Playlist {
  /** How many the site says there are (can be more than listed). */
  total: number | null;
  entries: PlaylistEntry[];
  /** Only the first 500 are listed. */
  truncated: boolean;
}

export interface SubtitleTrack {
  lang: string;
  name: string | null;
  /** Automatic captions (speech recognition or machine translation). */
  auto: boolean;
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
  /** A live stream that can be recorded from its beginning (YouTube, Twitch, TVer). */
  liveFromStart: boolean;
  /** Set for playlists and channels; `formats` is then empty. */
  playlist: Playlist | null;
  drmRemoved: boolean;
  formats: FormatInfo[];
  subtitles: SubtitleTrack[];
  /** The site's preferred language first. */
  audioLanguages: string[];
}

export type JobStatus = "queued" | "downloading" | "processing" | "done" | "error" | "cancelled";

export interface JobInfo {
  id: string;
  /** Goes up with every change; the store keeps the highest (updates can arrive out of order). */
  rev: number;
  url: string;
  referer: string | null;
  formatId: string | null;
  formatNeedsAudio: boolean | null;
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
  /** Plain advice when the error is a known one, otherwise yt-dlp's text. */
  error: string | null;
  /** yt-dlp's own text, when `error` is advice. */
  errorDetail: string | null;
  createdAt: number;
  finishedAt: number | null;
  /** A live stream, recorded until stopped. */
  live: boolean;
  recordingSince: number | null;
  /** Saved from the page's own copy: can't be retried. */
  blob?: boolean;
  /** Recorded from the player: can't be retried. */
  player?: boolean;
  /** Waiting to start at this time (ms). */
  startAt?: number | null;
}

export interface DownloadRequest {
  url: string;
  /** Cut the part to keep exactly (slower) instead of at keyframes. */
  exactCut?: boolean;
  title?: string | null;
  thumbnail?: string | null;
  referer?: string | null;
  formatId?: string | null;
  formatNeedsAudio?: boolean;
  quality?: Quality;
  subtitles?: string[];
  audioLanguage?: string | null;
  /** A folder inside the download folder, e.g. the playlist's title. */
  subfolder?: string | null;
  /** Record a live stream from its beginning. */
  liveFromStart?: boolean;
  /** "nre" to use the optional N_m3u8DL-RE engine instead of yt-dlp. */
  engine?: "nre";
  /** Keep only this part, in seconds. */
  trimStart?: number | null;
  trimEnd?: number | null;
  compat?: "prefer-h264" | "convert-h264" | null;
  /** Start at this time (ms since 1970). */
  startAt?: number | null;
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
  /** The page holds the video as one file: it can be saved from the page. */
  blobUrl?: string | null;
  /** The video plays from a MediaSource: it can be recorded from the player. */
  mseUrl?: string | null;
  /** The tab it was picked in. */
  tab?: string | null;
}

export interface Tab {
  id: string;
  url: string;
  title: string;
  loading: boolean;
  zoom: number;
}

export interface BrowserSnapshot {
  mode: "embedded" | "window";
  tabs: Tab[];
  active: string | null;
}

/** The page slot, in CSS pixels of the UI. */
export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Bookmark {
  url: string;
  title: string;
  addedAt: number;
}

export interface Visit {
  url: string;
  title: string;
  lastVisit: number;
  visits: number;
}

export interface PlacesList {
  bookmarks: Bookmark[];
  /** Newest first, at most 300. */
  history: Visit[];
}

export interface Suggestion {
  url: string;
  title: string;
  bookmarked: boolean;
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
  /** Off unless chosen in Settings. */
  optional: boolean;
  enabled: boolean;
  group: "Ads" | "Malware" | "Regional" | "More";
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
  /** Rules the web engine applies to full addresses (macOS, Linux); null on Windows, which checks each request with the ad engine. */
  fullUrlRules: number | null;
  /** "off", "setting up", "ready (N scriptlets)" or "error: ...". */
  scriptlets: string;
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  toolStatus: () => invoke<{ tools: ToolInfo[] }>("tool_status"),
  probe: (url: string, referer?: string | null) =>
    invoke<ProbeResult>("probe", { request: { url, referer: referer ?? null } }),
  startDownload: (request: DownloadRequest) => invoke<JobInfo>("start_download", { request }),
  startDownloads: (requests: DownloadRequest[]) => invoke<JobInfo[]>("start_downloads", { requests }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  blobSave: (tab: string, blobUrl: string, title: string, pageUrl: string) =>
    invoke<JobInfo>("blob_save", { tab, blobUrl, title, pageUrl }),
  mseRecordStart: (tab: string, mseUrl: string, title: string, pageUrl: string) =>
    invoke<JobInfo>("mse_record_start", { tab, mseUrl, title, pageUrl }),
  companionStatus: () => invoke<BrowserTarget[]>("companion_status"),
  companionConnect: (id?: string) => invoke<BrowserTarget[]>("companion_connect", { id: id ?? null }),
  companionDisconnect: (id?: string) => invoke<BrowserTarget[]>("companion_disconnect", { id: id ?? null }),
  companionShowExtension: () => invoke<void>("companion_show_extension"),
  safeBrowsingSetKey: (key: string) => invoke<SafeBrowsingStatus>("safe_browsing_set_key", { key }),
  safeBrowsingClearKey: () => invoke<SafeBrowsingStatus>("safe_browsing_clear_key"),
  safeBrowsingStatus: () => invoke<SafeBrowsingStatus>("safe_browsing_status"),
  stopRecording: (id: string) => invoke<void>("stop_recording", { id }),
  retryDownload: (id: string) => invoke<JobInfo>("retry_download", { id }),
  removeJob: (id: string) => invoke<void>("remove_job", { id }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  clearFinished: () => invoke<void>("clear_finished"),
  openFile: (id: string) => invoke<void>("open_file", { id }),
  revealFile: (id: string) => invoke<void>("reveal_file", { id }),
  installTool: (name: ToolName) => invoke<string | null>("install_tool", { name }),
  checkToolUpdates: () => invoke<ToolName[]>("check_tool_updates"),
  removeTool: (name: ToolName) => invoke<void>("remove_tool", { name }),
  diagnostics: () => invoke<{ text: string }>("diagnostics"),
  openLogs: () => invoke<void>("open_logs"),
  thumbnail: (url: string) => invoke<string>("thumbnail", { url }),
  setUiLanguage: (language: "en" | "ja") => invoke<void>("set_ui_language", { language }),
  crashReports: () => invoke<{ count: number; latest: number | null }>("crash_reports"),
  reportUiCrash: (message: string, stack: string) => invoke<void>("report_ui_crash", { message, stack }),
  openCrashFolder: () => invoke<void>("open_crash_folder"),
  appUpdateStatus: () => invoke<AppUpdateStatus>("app_update_status"),
  checkAppUpdate: () => invoke<AppUpdateStatus>("check_app_update"),
  openAppUpdate: () => invoke<void>("open_app_update"),
  browserState: () => invoke<BrowserSnapshot>("browser_state"),
  browserOpen: (url?: string) => invoke<string>("browser_open", { url: url ?? null }),
  browserNavigate: (url: string) => invoke<string>("browser_navigate", { url }),
  browserNewTab: (url?: string) => invoke<string>("browser_new_tab", { url: url ?? null }),
  browserSelectTab: (id: string) => invoke<void>("browser_select_tab", { id }),
  browserCloseTab: (id: string) => invoke<void>("browser_close_tab", { id }),
  browserHistory: (direction: "back" | "forward") => invoke<void>("browser_history", { direction }),
  browserReload: () => invoke<void>("browser_reload"),
  browserClose: () => invoke<void>("browser_close"),
  browserSetLayout: (bounds: Bounds | null, viewportWidth: number | null, visible: boolean) =>
    invoke<void>("browser_set_layout", { bounds, viewportWidth, visible }),
  browserZoom: (step: "in" | "out" | "reset") => invoke<number>("browser_zoom", { step }),
  browserOpenExternal: () => invoke<void>("browser_open_external"),
  placesList: (query?: string) => invoke<PlacesList>("places_list", { query: query ?? null }),
  placesSuggest: (query: string) => invoke<Suggestion[]>("places_suggest", { query }),
  bookmarkAdd: (url: string, title: string) => invoke<void>("bookmark_add", { url, title }),
  bookmarkRemove: (url: string) => invoke<void>("bookmark_remove", { url }),
  historyRemove: (url: string) => invoke<void>("history_remove", { url }),
  historyClear: () => invoke<void>("history_clear"),
  listDetected: () => invoke<DetectedMedia[]>("list_detected"),
  clearDetected: () => invoke<void>("clear_detected"),
  blockerStatus: () => invoke<BlockerStatus>("blocker_status"),
  updateFilterLists: () => invoke<string[]>("update_filter_lists"),
};

/** An error for people to read, in the interface language when it is a known message. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return tr(e);
  if (e instanceof Error) return tr(e.message);
  return JSON.stringify(e);
}
