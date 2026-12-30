// A fake Rust side for UI tests: answers commands from a table, records every
// call, and lets a test emit events the way Rust does.
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { JobInfo, Settings } from "../lib/api";

export type Answer = unknown | ((args: Record<string, unknown>) => unknown);

export interface FakeBackend {
  calls: { cmd: string; args: Record<string, unknown> }[];
  /** The arguments of the calls to `cmd`. */
  argsOf: (cmd: string) => Record<string, unknown>[];
  emit: (event: string, payload: unknown) => Promise<void>;
}

/** Commands not in `answers` return null (the log plugin, for example). */
export function fakeBackend(answers: Record<string, Answer>): FakeBackend {
  const calls: FakeBackend["calls"] = [];
  mockIPC(
    async (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: a });
      const answer = answers[cmd];
      if (answer instanceof Error) throw answer.message;
      return typeof answer === "function" ? await (answer as (x: Record<string, unknown>) => unknown)(a) : (answer ?? null);
    },
    { shouldMockEvents: true },
  );
  return {
    calls,
    argsOf: (cmd) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    emit: (event, payload) => emit(event, payload),
  };
}

/** A promise the test resolves when it wants (to order a reply after events). */
export function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

let nextRev = 1;

export function job(over: Partial<JobInfo> = {}): JobInfo {
  return {
    id: "j1",
    rev: nextRev++,
    url: "https://site.test/watch/1",
    referer: null,
    formatId: null,
    formatNeedsAudio: null,
    title: "A video",
    thumbnail: null,
    quality: "best",
    status: "downloading",
    progress: 10,
    downloadedBytes: 1024,
    totalBytes: 10240,
    speed: null,
    eta: null,
    part: 1,
    stage: null,
    filePath: null,
    error: null,
    errorDetail: null,
    createdAt: 1_000,
    finishedAt: null,
    live: false,
    recordingSince: null,
    ...over,
  };
}

export const settings: Settings = {
  downloadDir: "/Users/you/Downloads",
  ytdlpPath: "",
  ffmpegPath: "",
  defaultQuality: "best",
  container: "mp4",
  audioFormat: "mp3",
  maxConcurrent: 3,
  blockAds: true,
  blockMalware: true,
  blockPopups: true,
  adAllowlist: [],
  popupAllowlist: [],
  homePage: "https://duckduckgo.com/",
  showOverlay: true,
  cookieSource: "builtin",
  autoUpdateTools: true,
  checkAppUpdates: true,
  browserMode: "embedded",
  embedSubtitles: true,
  watchClipboard: false,
  rememberHistory: true,
  extraLists: [],
  dnsOverHttps: "off",
  safeBrowsing: false,
  scriptlets: false,
  rateLimit: "",
  downloadProxy: "",
  fileNames: "title-id",
  language: "en",
};
