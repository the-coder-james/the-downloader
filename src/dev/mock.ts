// Browser-only preview: when the UI runs in a normal browser (`npm run dev`,
// no Tauri), answer the backend commands with sample data so every screen can
// be looked at and styled. Never included in the Tauri app.
import { mockIPC } from "@tauri-apps/api/mocks";
import type { BlockerStatus, Bookmark, DetectedMedia, JobInfo, ProbeResult, Settings, ToolInfo, Visit } from "../lib/api";

const now = Date.now();
const settings: Settings = {
  downloadDir: "/Users/you/Downloads",
  ytdlpPath: "",
  ffmpegPath: "",
  defaultQuality: "best",
  container: "mp4",
  audioFormat: "mp3",
  cookieSource: "builtin",
  blockAds: true,
  blockMalware: true,
  blockPopups: true,
  adAllowlist: [],
  popupAllowlist: [],
  maxConcurrent: 3,
  homePage: "https://duckduckgo.com/",
  showOverlay: true,
  autoUpdateTools: true,
  checkAppUpdates: true,
  browserMode: "embedded",
  rememberHistory: true,
  watchClipboard: false,
  embedSubtitles: true,
  extraLists: ["ubo-filters"],
  dnsOverHttps: "off",
  safeBrowsing: false,
  scriptlets: false,
  rateLimit: "",
  downloadProxy: "",
  fileNames: "title-id",
  // ?lang=ja shows the preview in Japanese.
  language: (new URLSearchParams(location.search).get("lang") as Settings["language"] | null) ?? "system",
};

const page = "https://videos.example.com/watch/sunset-timelapse";
const detected: DetectedMedia[] = [
  { id: "d1", url: "https://cdn.example.net/v/8f2c/master.m3u8?sig=abc", kind: "hls", mime: "application/vnd.apple.mpegurl", pageUrl: page, pageTitle: "Sunset timelapse over the bay", frameUrl: page, detectedAt: now - 40_000 },
  { id: "d2", url: "https://cdn.example.net/v/8f2c/manifest.mpd", kind: "dash", mime: "application/dash+xml", pageUrl: page, pageTitle: "Sunset timelapse over the bay", frameUrl: page, detectedAt: now - 35_000 },
  { id: "d3", url: "https://cdn.example.net/promo/teaser-720.mp4", kind: "video", mime: null, pageUrl: page, pageTitle: "Sunset timelapse over the bay", frameUrl: page, detectedAt: now - 20_000 },
];

const jobs: JobInfo[] = [
  { rev: 0, id: "j1", url: page, referer: null, formatId: "hls-1080", formatNeedsAudio: false, errorDetail: null, title: "Sunset timelapse over the bay", thumbnail: null, quality: "1080", status: "downloading", progress: 42.5, downloadedBytes: 98_000_000, totalBytes: 230_000_000, speed: 6_400_000, eta: 21, part: 1, stage: null, filePath: null, error: null, createdAt: now - 10_000, finishedAt: null, live: false, recordingSince: null },
  { rev: 0, id: "j0", url: "https://live.example.com/stream", referer: null, formatId: null, formatNeedsAudio: null, errorDetail: null, title: "City webcam (live)", thumbnail: null, quality: "best", status: "downloading", progress: 0, downloadedBytes: 48_300_000, totalBytes: null, speed: null, eta: null, part: 1, stage: "Recording", filePath: null, error: null, createdAt: now - 400_000, finishedAt: null, live: true, recordingSince: now - 395_000 },
  { rev: 0, id: "j5", url: "https://example.org/concert", referer: null, formatId: null, formatNeedsAudio: null, errorDetail: null, title: "Live concert replay", thumbnail: null, quality: "1080", status: "queued", progress: 0, downloadedBytes: null, totalBytes: null, speed: null, eta: null, part: 0, stage: null, filePath: null, error: null, createdAt: now - 1000, finishedAt: null, live: false, recordingSince: null, startAt: now + 2 * 3600_000 },
  { rev: 0, id: "j2", url: "https://example.org/talk", referer: null, formatId: null, formatNeedsAudio: null, errorDetail: null, title: "Conference talk: building fast desktop apps", thumbnail: null, quality: "best", status: "processing", progress: 100, downloadedBytes: null, totalBytes: null, speed: null, eta: null, part: 2, stage: "Joining video and audio", filePath: null, error: null, createdAt: now - 60_000, finishedAt: null , live: false, recordingSince: null },
  { rev: 0, id: "j3", url: "https://example.org/clip", referer: null, formatId: null, formatNeedsAudio: null, errorDetail: null, title: "Short clip", thumbnail: null, quality: "720", status: "done", progress: 100, downloadedBytes: null, totalBytes: null, speed: null, eta: null, part: 1, stage: null, filePath: "/Users/you/Downloads/Short clip [abc].mp4", error: null, createdAt: now - 120_000, finishedAt: now - 90_000 , live: false, recordingSince: null },
  { rev: 0, id: "j4", url: "https://example.org/private", referer: null, formatId: null, formatNeedsAudio: null, errorDetail: "[generic] private: Unable to download webpage: HTTP Error 403: Forbidden", title: "Members-only stream", thumbnail: null, quality: "best", status: "error", progress: 3, downloadedBytes: null, totalBytes: null, speed: null, eta: null, part: 1, stage: null, filePath: null, error: "The site refused the download (403). The link may have expired or may need a sign-in: open the page again, play the video, and retry.", createdAt: now - 200_000, finishedAt: now - 190_000 , live: false, recordingSince: null },
];

const probe: ProbeResult = {
  sourceUrl: page, referer: null, title: "Sunset timelapse over the bay", thumbnail: null, duration: 754,
  extractor: "Generic", webpageUrl: page, uploader: "Example Studio", isLive: false, liveFromStart: false, playlist: null, drmRemoved: false,
  formats: [
    { id: "hls-1080", ext: "mp4", width: 1920, height: 1080, fps: 30, vcodec: "avc1.640028", acodec: "mp4a.40.2", filesize: 231_000_000, tbr: 5000, abr: null, protocol: "m3u8_native", note: null, kind: "av", language: null },
    { id: "hls-720", ext: "mp4", width: 1280, height: 720, fps: 30, vcodec: "avc1.64001f", acodec: "mp4a.40.2", filesize: 120_000_000, tbr: 2800, abr: null, protocol: "m3u8_native", note: null, kind: "av", language: null },
    { id: "hls-480", ext: "mp4", width: 854, height: 480, fps: 30, vcodec: "avc1.64001e", acodec: "mp4a.40.2", filesize: 61_000_000, tbr: 1400, abr: null, protocol: "m3u8_native", note: null, kind: "av", language: null },
    { id: "audio-128", ext: "m4a", width: null, height: null, fps: null, vcodec: null, acodec: "mp4a.40.2", filesize: 12_000_000, tbr: 128, abr: 128, protocol: "m3u8_native", note: null, kind: "audio", language: "en" },
    { id: "audio-128-de", ext: "m4a", width: null, height: null, fps: null, vcodec: null, acodec: "mp4a.40.2", filesize: 12_000_000, tbr: 128, abr: 128, protocol: "m3u8_native", note: null, kind: "audio", language: "de" },
  ],
  subtitles: [
    { lang: "en", name: "English", auto: false },
    { lang: "es", name: null, auto: false },
    { lang: "fr", name: null, auto: true },
    { lang: "ja", name: null, auto: true },
  ],
  audioLanguages: ["en", "de"],
};

const playlistProbe: ProbeResult = {
  ...probe,
  sourceUrl: "https://videos.example.com/playlist/nature",
  title: "Nature timelapses",
  duration: null,
  extractor: "ExampleTab",
  formats: [],
  subtitles: [],
  audioLanguages: [],
  playlist: {
    total: 640,
    truncated: true,
    entries: ["Sunset over the bay", "Morning fog in the valley", "Storm clouds rolling in", "Night sky over the desert", "Tide coming in", "Autumn forest, one month", "City lights at night", "Snow falling on the lake"].map((title, i) => ({
      url: `https://videos.example.com/watch/clip-${i + 1}`,
      title,
      duration: 120 + i * 47,
      thumbnail: null,
    })),
  },
};

const blocker: BlockerStatus = {
  adsEnabled: true, malwareEnabled: true, blockedAds: 1284, blockedMalware: 2, updating: false, ready: true,
  lists: [
    { id: "easylist", name: "EasyList", category: "ads", downloaded: true, updatedAt: now - 3_600_000, optional: false, enabled: true, group: "Ads" },
    { id: "easyprivacy", name: "EasyPrivacy", category: "ads", downloaded: true, updatedAt: now - 3_600_000, optional: false, enabled: true, group: "Ads" },
    { id: "urlhaus", name: "URLhaus malware domains", category: "malware", downloaded: true, updatedAt: now - 3_600_000, optional: false, enabled: true, group: "Malware" },
    { id: "ubo-filters", name: "uBlock filters", category: "ads", downloaded: true, updatedAt: now - 7_200_000, optional: true, enabled: true, group: "More" },
    { id: "hagezi-pro", name: "HaGeZi Multi PRO (large: ads, trackers, more)", category: "ads", downloaded: false, updatedAt: null, optional: true, enabled: false, group: "More" },
    { id: "easylist-de", name: "EasyList Germany", category: "ads", downloaded: false, updatedAt: null, optional: true, enabled: false, group: "Regional" },
    { id: "liste-fr", name: "Liste FR (French)", category: "ads", downloaded: false, updatedAt: null, optional: true, enabled: false, group: "Regional" },
  ],
  recent: [],
  fullUrlRules: 120065,
  scriptlets: "off",
};

const setupMode = new URLSearchParams(location.search).has("setup");
// ?oldytdlp: a system yt-dlp too old to be used.
const oldYtdlp = new URLSearchParams(location.search).has("oldytdlp");
const tools: ToolInfo[] = [
  oldYtdlp
    ? { name: "yt-dlp", path: "/opt/homebrew/bin/yt-dlp", version: "2026.03.17", required: true, purpose: "Finds and downloads the video", source: "system", canManage: true, managed: false, updateAvailable: false, checkedAt: null, installing: false, tooOld: true }
    : { name: "yt-dlp", path: setupMode ? null : "/Users/you/Library/Application Support/dev.thedownloader.desktop/bin/yt-dlp", version: setupMode ? null : "2026.12.12", required: true, purpose: "Finds and downloads the video", source: setupMode ? null : "managed", canManage: true, managed: !setupMode, updateAvailable: false, checkedAt: now - 86_400_000, installing: false, tooOld: false },
  { name: "ffmpeg", path: setupMode ? null : "/opt/homebrew/bin/ffmpeg", version: setupMode ? null : "8.1.1", required: true, purpose: "Joins video and audio, converts formats", source: setupMode ? null : "system", canManage: true, managed: false, updateAvailable: false, checkedAt: null, installing: false, tooOld: false },
  { name: "N_m3u8DL-RE", path: null, version: null, required: false, purpose: "Optional second engine for HLS and DASH streams yt-dlp can't read", source: null, canManage: true, managed: false, updateAvailable: false, checkedAt: null, installing: false, tooOld: false },
  { name: "deno", path: null, version: null, required: false, purpose: "JavaScript runtime yt-dlp needs for YouTube", source: null, canManage: true, managed: false, updateAvailable: false, checkedAt: null, installing: false, tooOld: false },
];

const browserSnap = {
  mode: "embedded" as const,
  tabs: new URLSearchParams(location.search).has("empty") ? [] : [
    { id: "tab-1", url: page, title: "Sunset timelapse over the bay", loading: false, zoom: 1 },
    { id: "tab-2", url: "https://example.org/news/today", title: "Today's news", loading: true, zoom: 1.25 },
  ],
  active: new URLSearchParams(location.search).has("empty") ? null : "tab-1",
};

let bookmarks: Bookmark[] = [
  { url: page, title: "Sunset timelapse over the bay", addedAt: now - 86_400_000 },
  { url: "https://videos.example.com/channel/nature", title: "Nature channel", addedAt: now - 3 * 86_400_000 },
];
let history: Visit[] = [
  { url: page, title: "Sunset timelapse over the bay", lastVisit: now - 60_000, visits: 4 },
  { url: "https://example.org/news/today", title: "Today's news", lastVisit: now - 600_000, visits: 1 },
  { url: "https://videos.example.com/watch/city-lights", title: "City lights at night", lastVisit: now - 7_200_000, visits: 2 },
  { url: "https://duckduckgo.com/?q=timelapse", title: "timelapse at DuckDuckGo", lastVisit: now - 7_300_000, visits: 1 },
];
const hit = (q: string, url: string, title: string) =>
  q.toLowerCase().split(/\s+/).filter(Boolean).every((w) => url.toLowerCase().includes(w) || title.toLowerCase().includes(w));

export function installMock() {
  // Let the real event API register listeners without a backend.
  (window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };
  mockIPC(async (cmd, args) => {
    switch (cmd) {
      case "get_settings": return settings;
      case "save_settings": return (args as { settings: Settings }).settings;
      case "tool_status": return { tools };
      case "install_tool": {
        await new Promise((r) => setTimeout(r, 1200));
        const t = tools.find((x) => x.name === (args as { name: string }).name)!;
        Object.assign(t, { path: `/app/bin/${t.name}`, version: "latest", source: "managed", managed: true });
        return t.version;
      }
      case "check_tool_updates": return [];
      case "diagnostics": return { text: "The Downloader 0.1.0 (preview)" };
      case "crash_reports": return new URLSearchParams(location.search).has("crashes") ? { count: 2, latest: Date.now() - 3 * 3600_000 } : { count: 0, latest: null };
      case "report_ui_crash": case "open_crash_folder": case "set_ui_language": case "open_app_update": return null;
      case "app_update_status": case "check_app_update":
        // ?update shows a newer version on the Settings screen.
        return new URLSearchParams(location.search).has("update")
          ? { current: "0.1.0", latest: { version: "0.2.0", url: "https://github.com/the-coder-james/the-downloader/releases/tag/v0.2.0" }, checkedAt: Date.now() - 600_000, error: null }
          : { current: "0.1.0", latest: null, checkedAt: Date.now() - 600_000, error: null };
      // The preview has no proxy: the address itself.
      case "thumbnail": return (args as { url: string }).url;
      case "list_jobs": return jobs;
      case "list_detected": return detected;
      case "blocker_status": return blocker;
      case "probe": {
        await new Promise((r) => setTimeout(r, 600));
        const u = (args as { request: { url: string } }).request.url;
        if (u.includes("/fail/")) throw "ERROR: [generic] Unable to download webpage: HTTP Error 403: Forbidden";
        if (u.includes("/live/")) return { ...probe, title: "Harbour webcam (live)", isLive: true, liveFromStart: true, duration: null, subtitles: [], audioLanguages: [] };
        return u.includes("/playlist/") ? playlistProbe : probe;
      }
      case "companion_status": case "companion_connect": case "companion_disconnect":
        return [
          { id: "chrome", name: "Google Chrome", firefox: false, present: true, connected: true },
          { id: "brave", name: "Brave", firefox: false, present: true, connected: false },
          { id: "firefox", name: "Firefox", firefox: true, present: true, connected: false },
          { id: "edge", name: "Microsoft Edge", firefox: false, present: false, connected: false },
        ];
      case "safe_browsing_status": return { keySaved: new URLSearchParams(location.search).has("sbkey"), lastError: null };
      case "safe_browsing_set_key": return { keySaved: true, lastError: null };
      case "safe_browsing_clear_key": return { keySaved: false, lastError: null };
      case "mse_record_start": return { ...jobs[0], id: "rec-1", player: true, live: false, recordingSince: Date.now(), title: (args as { title: string }).title };
      case "blob_save": return { ...jobs[0], id: "blob-1", blob: true, title: (args as { title: string }).title };
      case "start_downloads": return (args as { requests: unknown[] }).requests.map((_, i) => ({ ...jobs[0], id: `new-${i}` }));
      case "browser_state": return browserSnap;
      case "browser_open": case "browser_navigate": case "browser_new_tab": return page;
      case "places_list": {
        const q = (args as { query: string | null }).query ?? "";
        return { bookmarks: bookmarks.filter((b) => hit(q, b.url, b.title)), history: history.filter((v) => hit(q, v.url, v.title)) };
      }
      case "places_suggest": {
        const q = (args as { query: string }).query;
        return [
          ...bookmarks.filter((b) => hit(q, b.url, b.title)).map((b) => ({ url: b.url, title: b.title, bookmarked: true })),
          ...history.filter((v) => hit(q, v.url, v.title) && !bookmarks.some((b) => b.url === v.url)).map((v) => ({ url: v.url, title: v.title, bookmarked: false })),
        ].slice(0, 8);
      }
      case "bookmark_add": {
        const { url, title } = args as { url: string; title: string };
        bookmarks = [{ url, title, addedAt: Date.now() }, ...bookmarks.filter((b) => b.url !== url)];
        return null;
      }
      case "bookmark_remove": bookmarks = bookmarks.filter((b) => b.url !== (args as { url: string }).url); return null;
      case "history_remove": history = history.filter((v) => v.url !== (args as { url: string }).url); return null;
      case "history_clear": history = []; return null;
      case "plugin:event|listen": return Math.floor(Math.random() * 1e6);
      default: return null;
    }
  });
}

/** ?view=browser|queue|settings and ?pick=1 open a screen directly in the preview. */
export async function applyPreviewParams() {
  const { useApp } = await import("../store");
  const q = new URLSearchParams(location.search);
  const view = q.get("view");
  if (view === "browser" || view === "queue" || view === "settings" || view === "download") {
    useApp.setState({ view });
  }
  const probeKind = q.get("probe");
  if (probeKind) {
    const url =
      probeKind === "playlist" ? playlistProbe.sourceUrl
      : probeKind === "live" ? "https://videos.example.com/live/harbour"
      : probeKind === "stream-error" ? "https://cdn.example.net/fail/master.m3u8"
      : page;
    void useApp.getState().runProbe(url);
  }
  if (q.get("pick")) {
    useApp.setState({
      picked: {
        pageUrl: page, pageTitle: "Sunset timelapse over the bay", frameUrl: page, directUrl: null,
        isBlob: true, width: 1920, height: 1080, duration: 754, candidates: detected,
        ...(q.get("pick") === "blob" ? { blobUrl: "blob:https://videos.example.com/7d1e0c55-8d2b-4c1a-9f3e-2a6b8c0d1e2f", tab: "tab-1" } : {}),
        ...(q.get("pick") === "mse" ? { mseUrl: "blob:https://videos.example.com/0b9e6f1a-3c2d-4e5f-8a7b-9c0d1e2f3a4b", tab: "tab-1" } : {}),
      },
    });
  }
}
