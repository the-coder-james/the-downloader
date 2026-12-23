import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  type BlockedNavigation,
  type BlockerStatus,
  type BrowserState,
  type DetectedMedia,
  type JobInfo,
  type PickedVideo,
  type ProbeResult,
  type Settings,
  type ToolInfo,
  type ToolName,
  type ToolProgress,
} from "./lib/api";
import { host } from "./lib/format";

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
  browser: BrowserState & { open: boolean };
  drmPages: string[];
  picked: PickedVideo | null;
  probe: ProbeState;
  toasts: Toast[];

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
}

let toastId = 0;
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
  browser: { url: "", title: "", loading: false, open: false },
  drmPages: [],
  picked: null,
  probe: { url: "", referer: null, loading: false, result: null, error: null },
  toasts: [],

  init: async () => {
    if (initialized) return;
    initialized = true;

    await listen<JobInfo>("job-updated", (e) => {
      const prev = get().jobs[e.payload.id];
      set((s) => ({ jobs: { ...s.jobs, [e.payload.id]: e.payload } }));
      if (prev && prev.status !== e.payload.status) {
        if (e.payload.status === "done") get().notify({ kind: "success", text: `Downloaded: ${e.payload.title}` });
        if (e.payload.status === "error") get().notify({ kind: "error", text: `Failed: ${e.payload.title}` });
      }
    });
    await listen<DetectedMedia>("media-detected", (e) => {
      set((s) => ({ detected: [...s.detected.slice(-299), e.payload] }));
    });
    await listen<PickedVideo>("media-picked", (e) => set({ picked: e.payload }));
    await listen<BrowserState>("browser-state", (e) => set({ browser: { ...e.payload, open: true } }));
    await listen("browser-closed", () => set({ browser: { url: "", title: "", loading: false, open: false } }));
    await listen<BlockerStatus>("blocker-status", (e) => set({ blocker: e.payload }));
    await listen<ToolProgress>("tool-progress", (e) => {
      const p = e.payload;
      set((s) => ({ toolProgress: { ...s.toolProgress, [p.tool]: p } }));
      if (p.stage === "done" || p.stage === "error") void get().refreshTools();
    });
    await listen<{ name: ToolName; version: string | null }>("tool-updated", (e) => {
      get().notify({ kind: "success", text: `${e.payload.name} was updated${e.payload.version ? ` to ${e.payload.version}` : ""}` });
      void get().refreshTools();
    });
    await listen<{ pageUrl: string; keySystem: string | null }>("drm-detected", (e) => {
      set((s) => ({ drmPages: [...new Set([...s.drmPages, e.payload.pageUrl])] }));
    });
    await listen<BlockedNavigation>("navigation-blocked", (e) => {
      const { url, reason } = e.payload;
      const notify = get().notify;
      if (reason === "malware") {
        notify({ kind: "error", text: `Blocked a dangerous site: ${host(url)}` });
      } else if (reason === "popup") {
        notify({
          kind: "info",
          text: `Blocked a pop-up to ${host(url)}`,
          action: { label: "Open it", run: () => void api.browserNavigate(url) },
        });
      } else if (reason === "download") {
        notify({ kind: "warn", text: `Blocked a file download from ${host(url)}. Only videos are downloaded.` });
      }
    });

    try {
      const [settings, jobs, detected, blocker] = await Promise.all([
        api.getSettings(),
        api.listJobs(),
        api.listDetected(),
        api.blockerStatus(),
      ]);
      set({
        settings,
        jobs: Object.fromEntries(jobs.map((j) => [j.id, j])),
        detected,
        blocker,
        ready: true,
      });
    } catch (e) {
      get().notify({ kind: "error", text: errorText(e) });
      set({ ready: true });
    }
    void get().refreshTools();
  },

  setView: (view) => set({ view }),

  // Toasts dismiss themselves (see Toasts.tsx), pausing while hovered or focused.
  notify: (t) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-4), { ...t, id }] }));
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  saveSettings: async (s) => {
    try {
      const saved = await api.saveSettings(s);
      set({ settings: saved });
      get().notify({ kind: "success", text: "Settings saved" });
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
        get().notify({ kind: "success", text: `Installed ${name}${version ? ` ${version}` : ""}` });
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
      const target = await api.browserOpen(url);
      set((s) => ({ browser: { ...s.browser, url: target, open: true, loading: true } }));
    } catch (e) {
      get().notify({ kind: "error", text: errorText(e) });
    }
  },
}));
