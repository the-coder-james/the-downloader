import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  type AppUpdateStatus,
  type BlockedNavigation,
  type BlockerStatus,
  type BrowserSnapshot,
  type Tab,
  type DetectedMedia,
  type JobInfo,
  type PickedVideo,
  type PlacesList,
  type ProbeResult,
  type Settings,
  type ToolInfo,
  type ToolName,
  type ToolProgress,
} from "./lib/api";
import { host } from "./lib/format";
import { debugLog } from "./lib/log";
import { resolveLang, setLang, t } from "./i18n";

/** Shows the interface in the language the settings ask for, and tells the Rust side. */
function applyLanguage(settings: Settings | null) {
  const lang = resolveLang(settings?.language);
  setLang(lang);
  void api.setUiLanguage(lang).catch(() => {});
}

export type View = "download" | "browser" | "queue" | "settings";

export interface Toast {
  id: number;
  kind: "info" | "success" | "warn" | "error";
  text: string;
  action?: { label: string; run: () => void };
}

interface ProbeState {
  url: string;
  referer: string | null;
  loading: boolean;
  result: ProbeResult | null;
  error: string | null;
}

interface AppStore {
  ready: boolean;
  view: View;
  settings: Settings | null;
  tools: ToolInfo[];
  /** Live install progress per tool (cleared when it finishes). */
  toolProgress: Partial<Record<ToolName, ToolProgress>>;
  jobs: Record<string, JobInfo>;
  detected: DetectedMedia[];
  blocker: BlockerStatus | null;
  browser: BrowserSnapshot;
  /** All bookmarks and the latest history (unfiltered). */
  places: PlacesList;
  /** Goes up whenever bookmarks or history change, so filtered lists re-read. */
  placesRev: number;
  drmPages: string[];
  picked: PickedVideo | null;
  probe: ProbeState;
  toasts: Toast[];
  /** The app's version and whether a newer one is published. */
  appUpdate: AppUpdateStatus | null;

  init: () => Promise<void>;
  setView: (v: View) => void;
  notify: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
  saveSettings: (s: Settings) => Promise<void>;
  refreshTools: () => Promise<void>;
  /** Installs the tools one after another. Returns true if all worked. */
  installTools: (names: ToolName[]) => Promise<boolean>;
  runProbe: (url: string, referer?: string | null) => Promise<void>;
  resetProbe: () => void;
  closePicked: () => void;
  openBrowser: (url?: string) => Promise<void>;
  /** Re-reads the tabs from Rust (events can arrive late or be missed). */
  refreshBrowser: () => Promise<void>;
  refreshPlaces: () => Promise<void>;
  /** Adds or removes a bookmark for a page. */
  toggleBookmark: (url: string, title: string) => Promise<void>;
  /** Shows a link on the Download view and asks yt-dlp about it. */
  downloadLink: (url: string) => void;
  /** Adds or updates a job, unless a newer version of it is already known. */
  upsertJob: (job: JobInfo) => void;
  /** Keeps a check's result; a newer version is announced once (unless `quiet`). */
  setAppUpdate: (status: AppUpdateStatus, quiet?: boolean) => void;
}

/** `jobs` with `job` in it, unless a newer revision of it is already there. */
export function withJob(jobs: Record<string, JobInfo>, job: JobInfo): Record<string, JobInfo> {
  const known = jobs[job.id];
  if (known && (known.rev ?? 0) > (job.rev ?? 0)) return jobs;
  return { ...jobs, [job.id]: job };
}

/** Set when a browser-state event arrives, so start-up doesn't replace it with an older answer. */
let browserFromEvent = false;

let toastId = 0;
/** The last version announced in a notification, so each is announced once. */
const UPDATE_NOTICE_KEY = "tdl.updateNotice";
let initialized = false;

export const useApp = create<AppStore>((set, get) => ({
  ready: false,
  view: "download",
  settings: null,
  tools: [],
  toolProgress: {},
  jobs: {},
  detected: [],
  blocker: null,
  browser: { mode: "embedded", tabs: [], active: null },
  places: { bookmarks: [], history: [] },
  placesRev: 0,
  drmPages: [],
  picked: null,
  probe: { url: "", referer: null, loading: false, result: null, error: null },
  toasts: [],
  appUpdate: null,

  init: async () => {
    if (initialized) return;
    initialized = true;
    debugLog("init: registering event listeners");

    // Registered together: one round trip instead of twelve before start-up.
    await Promise.all([
      listen<JobInfo>("job-updated", (e) => {
        const prev = get().jobs[e.payload.id];
        if (prev && (prev.rev ?? 0) > (e.payload.rev ?? 0)) return; // an older update arriving late
        set((s) => ({ jobs: withJob(s.jobs, e.payload) }));
        if (prev && prev.status !== e.payload.status) {
          if (e.payload.status === "done") get().notify({ kind: "success", text: t("Downloaded: {title}", { title: e.payload.title }) });
          if (e.payload.status === "error") get().notify({ kind: "error", text: t("Failed: {title}", { title: e.payload.title }) });
        }
      }),
      listen<DetectedMedia>("media-detected", (e) => {
        set((s) => ({ detected: [...s.detected.slice(-299), e.payload] }));
      }),
      listen<PickedVideo>("media-picked", (e) => set({ picked: e.payload })),
      listen<BrowserSnapshot>("browser-state", (e) => {
        debugLog(`browser-state: ${e.payload.tabs.length} tab(s), active ${e.payload.active}`);
        browserFromEvent = true;
        set({ browser: e.payload });
      }),
      listen("places-changed", () => void get().refreshPlaces()),
      listen<{ url: string }>("clipboard-link", (e) => {
        const url = e.payload.url;
        get().notify({
          kind: "info",
          text: t("You copied a video link: {url}", { url: shortUrl(url) }),
          action: { label: t("Download it"), run: () => get().downloadLink(url) },
        });
      }),
      listen<BlockerStatus>("blocker-status", (e) => set({ blocker: e.payload })),
      listen<ToolProgress>("tool-progress", (e) => {
        const p = e.payload;
        set((s) => ({ toolProgress: { ...s.toolProgress, [p.tool]: p } }));
        if (p.stage === "done" || p.stage === "error") void get().refreshTools();
      }),
      listen<AppUpdateStatus>("app-update", (e) => get().setAppUpdate(e.payload)),
      listen<{ name: ToolName; version: string | null }>("tool-updated", (e) => {
        const { name, version } = e.payload;
        get().notify({ kind: "success", text: version ? t("{name} was updated to {version}", { name, version }) : t("{name} was updated", { name }) });
        void get().refreshTools();
      }),
      listen<{ pageUrl: string; keySystem: string | null }>("drm-detected", (e) => {
        set((s) => ({ drmPages: [...new Set([...s.drmPages, e.payload.pageUrl])] }));
      }),
      listen<BlockedNavigation>("navigation-blocked", (e) => {
        const { url, reason } = e.payload;
        const notify = get().notify;
        if (reason === "malware") {
          notify({ kind: "error", text: t("Blocked a dangerous site: {host}", { host: host(url) }) });
        } else if (reason === "popup") {
          notify({
            kind: "info",
            text: t("Blocked a pop-up to {host}", { host: host(url) }),
            action: { label: t("Open it"), run: () => void api.browserNavigate(url) },
          });
        } else if (reason === "download") {
          notify({ kind: "warn", text: t("Blocked a file download from {host}. Only videos are downloaded.", { host: host(url) }) });
        }
      }),
    ]);

    // Each answer is used on its own: one failing call doesn't lose the rest.
    // Events that arrived while waiting are newer than these lists, so they win.
    const [settings, jobs, detected, blocker, browser] = await Promise.allSettled([
      api.getSettings(),
      api.listJobs(),
      api.listDetected(),
      api.blockerStatus(),
      api.browserState(),
    ]);
    const failed = [settings, jobs, detected, blocker, browser].find((r) => r.status === "rejected");
    if (failed?.status === "rejected") get().notify({ kind: "error", text: errorText(failed.reason) });
    if (settings.status === "fulfilled") applyLanguage(settings.value);
    set((s) => ({
      settings: settings.status === "fulfilled" ? settings.value : s.settings,
      blocker: blocker.status === "fulfilled" ? (s.blocker ?? blocker.value) : s.blocker,
      browser: browser.status === "fulfilled" && !browserFromEvent ? browser.value : s.browser,
      jobs: jobs.status === "fulfilled" ? jobs.value.reduce((all, j) => withJob(all, j), s.jobs) : s.jobs,
      detected:
        detected.status === "fulfilled"
          ? [...detected.value.filter((d) => !s.detected.some((x) => x.id === d.id)), ...s.detected]
          : s.detected,
      ready: true,
    }));
    void get().refreshTools();
    void get().refreshPlaces();
    void api.appUpdateStatus().then((s) => s && get().setAppUpdate(s)).catch(() => {});
  },

  setView: (view) => set({ view }),

  setAppUpdate: (status, quiet) => {
    // A start-up answer can arrive after the event of a newer check.
    const known = get().appUpdate;
    if (known && (known.checkedAt ?? 0) > (status.checkedAt ?? 0)) return;
    set({ appUpdate: status });
    const version = status.latest?.version;
    if (!version) return;
    let announced: string | null = null;
    try {
      announced = localStorage.getItem(UPDATE_NOTICE_KEY);
      localStorage.setItem(UPDATE_NOTICE_KEY, version);
    } catch {
      // No storage: announce it this time.
    }
    if (quiet || announced === version) return;
    get().notify({
      kind: "info",
      text: t("The Downloader {version} is available", { version }),
      action: {
        label: t("Open the release page"),
        run: () => void api.openAppUpdate().catch((e) => get().notify({ kind: "error", text: errorText(e) })),
      },
    });
  },

  // Toasts dismiss themselves (see Toasts.tsx), pausing while hovered or focused.
  notify: (toast) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-4), { ...toast, id }] }));
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  saveSettings: async (s) => {
    try {
      const saved = await api.saveSettings(s);
      applyLanguage(saved);
      set({ settings: saved });
      get().notify({ kind: "success", text: t("Settings saved") });
      void get().refreshTools();
    } catch (e) {
      get().notify({ kind: "error", text: errorText(e) });
    }
  },

  refreshTools: async () => {
    try {
      const { tools } = await api.toolStatus();
      set({ tools });
    } catch {
      /* shown as missing */
    }
  },

  installTools: async (names) => {
    let ok = true;
    for (const name of names) {
      try {
        const version = await api.installTool(name);
        get().notify({ kind: "success", text: version ? t("Installed {name} {version}", { name, version }) : t("Installed {name}", { name }) });
      } catch (e) {
        ok = false;
        get().notify({ kind: "error", text: `${name}: ${errorText(e)}` });
      }
      set((s) => {
        const next = { ...s.toolProgress };
        delete next[name];
        return { toolProgress: next };
      });
    }
    await get().refreshTools();
    return ok;
  },

  runProbe: async (url, referer = null) => {
    set({ probe: { url, referer, loading: true, result: null, error: null } });
    try {
      const result = await api.probe(url, referer);
      if (get().probe.url === url) set({ probe: { url, referer, loading: false, result, error: null } });
    } catch (e) {
      if (get().probe.url === url) set({ probe: { url, referer, loading: false, result: null, error: errorText(e) } });
    }
  },
  resetProbe: () => set({ probe: { url: "", referer: null, loading: false, result: null, error: null } }),

  closePicked: () => set({ picked: null }),

  openBrowser: async (url) => {
    try {
      await api.browserOpen(url);
    } catch (e) {
      get().notify({ kind: "error", text: errorText(e) });
    }
    await get().refreshBrowser();
  },

  refreshBrowser: async () => {
    try {
      set({ browser: await api.browserState() });
    } catch {
      /* keep the last known state */
    }
  },

  refreshPlaces: async () => {
    try {
      const places = await api.placesList();
      set((s) => ({ places, placesRev: s.placesRev + 1 }));
    } catch {
      /* keep the last known list */
    }
  },

  toggleBookmark: async (url, title) => {
    const on = get().places.bookmarks.some((b) => b.url === url);
    try {
      await (on ? api.bookmarkRemove(url) : api.bookmarkAdd(url, title));
      get().notify({ kind: "success", text: on ? t("Bookmark removed") : t("Bookmarked") });
    } catch (e) {
      get().notify({ kind: "error", text: errorText(e) });
    }
    await get().refreshPlaces();
  },

  downloadLink: (url) => {
    set({ view: "download", picked: null });
    void get().runProbe(url);
  },

  upsertJob: (job) => set((s) => ({ jobs: withJob(s.jobs, job) })),
}));

/** "example.com/watch?v=…" for notifications: host and the start of the path. */
function shortUrl(url: string): string {
  try {
    const u = new URL(url);
    const rest = `${u.pathname}${u.search}`;
    return `${u.host.replace(/^www\./, "")}${rest.length > 32 ? `${rest.slice(0, 31)}…` : rest}`;
  } catch {
    return url.slice(0, 48);
  }
}

/** The tab whose page is shown (or the browser window's page). */
export function activeTab(s: { browser: BrowserSnapshot }): Tab | undefined {
  return s.browser.tabs.find((t) => t.id === s.browser.active);
}
