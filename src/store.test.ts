// The store's handling of Rust events and start-up (QA plan T-22).
import { describe, expect, it, vi } from "vitest";
import { deferred, fakeBackend, job, settings, type Answer } from "./test/backend";
import type { DetectedMedia, JobInfo, ProbeResult } from "./lib/api";

const base: Record<string, Answer> = {
  get_settings: settings,
  list_jobs: [],
  list_detected: [],
  blocker_status: null,
  browser_state: { mode: "embedded", tabs: [], active: null },
  tool_status: { tools: [] },
  places_list: { bookmarks: [], history: [] },
};

/** A fresh store module (it keeps flags at module level), started against `answers`. */
async function started(answers: Record<string, Answer> = {}) {
  const backend = fakeBackend({ ...base, ...answers });
  vi.resetModules();
  const { useApp } = await import("./store");
  await useApp.getState().init();
  return { backend, useApp };
}

const media = (i: number): DetectedMedia => ({
  id: `m${i}`,
  url: `https://cdn.test/${i}.m3u8`,
  kind: "hls",
  mime: null,
  pageUrl: "https://site.test/",
  pageTitle: "Site",
  frameUrl: "https://site.test/",
  detectedAt: i,
});

describe("job events", () => {
  it("say when a download finishes, once", async () => {
    const { backend, useApp } = await started({ list_jobs: [job({ id: "a", rev: 1, status: "downloading" })] });
    await backend.emit("job-updated", job({ id: "a", rev: 2, status: "done", title: "Clip" }));
    await vi.waitFor(() => expect(useApp.getState().jobs.a.status).toBe("done"));
    await backend.emit("job-updated", job({ id: "a", rev: 3, status: "done", title: "Clip" }));
    await backend.emit("job-updated", job({ id: "new", rev: 4, status: "done" }));
    await vi.waitFor(() => expect(useApp.getState().jobs.new).toBeDefined());
    expect(useApp.getState().toasts.map((t) => t.text)).toEqual(["Downloaded: Clip"]);
  });

  it("ignore an older update that arrives late", async () => {
    const { backend, useApp } = await started();
    await backend.emit("job-updated", job({ id: "a", rev: 10, status: "done" }));
    await backend.emit("job-updated", job({ id: "a", rev: 9, status: "downloading" }));
    await new Promise((r) => setTimeout(r, 20));
    expect(useApp.getState().jobs.a).toMatchObject({ rev: 10, status: "done" });
  });

  it("are not lost while start-up is still loading the list", async () => {
    const list = deferred<JobInfo[]>();
    const backend = fakeBackend({ ...base, list_jobs: () => list.promise });
    vi.resetModules();
    const { useApp } = await import("./store");
    const init = useApp.getState().init();
    await vi.waitFor(() => expect(backend.calls.some((c) => c.cmd === "list_jobs")).toBe(true));
    // The job finishes while the list (taken earlier) is on its way.
    await backend.emit("job-updated", job({ id: "a", rev: 5, status: "done" }));
    list.resolve([job({ id: "a", rev: 4, status: "downloading" }), job({ id: "b", rev: 1, status: "queued" })]);
    await init;
    expect(useApp.getState().jobs.a.status).toBe("done");
    expect(useApp.getState().jobs.b.status).toBe("queued");
  });
});

describe("start-up", () => {
  it("keeps what loaded when one call fails", async () => {
    const { useApp } = await started({
      browser_state: new Error("The main window is missing"),
      list_jobs: [job({ id: "a" })],
    });
    const s = useApp.getState();
    expect(s.ready).toBe(true);
    expect(s.settings).not.toBeNull();
    expect(Object.keys(s.jobs)).toEqual(["a"]);
    expect(s.toasts.map((t) => [t.kind, t.text])).toEqual([["error", "The main window is missing"]]);
  });

  it("registers its listeners once", async () => {
    const { backend, useApp } = await started({ list_jobs: [job({ id: "a", rev: 1 })] });
    const listens = backend.calls.filter((c) => c.cmd === "plugin:event|listen").length;
    await useApp.getState().init();
    expect(backend.calls.filter((c) => c.cmd === "plugin:event|listen").length).toBe(listens);
    await backend.emit("job-updated", job({ id: "a", rev: 2, status: "error" }));
    await vi.waitFor(() => expect(useApp.getState().toasts).toHaveLength(1));
  });

  it("shows the interface in the chosen language and tells Rust", async () => {
    const { backend } = await started({ get_settings: { ...settings, language: "ja" } });
    expect(document.documentElement.lang).toBe("ja");
    expect(backend.argsOf("set_ui_language")).toEqual([{ language: "ja" }]);
  });
});

describe("found media and notifications", () => {
  it("keep the newest 300 media and 5 notifications", async () => {
    const { backend, useApp } = await started();
    for (let i = 0; i < 301; i++) await backend.emit("media-detected", media(i));
    await vi.waitFor(() => expect(useApp.getState().detected).toHaveLength(300));
    expect(useApp.getState().detected[0].id).toBe("m1");
    for (let i = 0; i < 7; i++) useApp.getState().notify({ kind: "info", text: `n${i}` });
    expect(useApp.getState().toasts.map((t) => t.text)).toEqual(["n2", "n3", "n4", "n5", "n6"]);
  });

  it("offer to open a blocked pop-up", async () => {
    const { backend, useApp } = await started();
    await backend.emit("navigation-blocked", { url: "https://pop.test/offer", reason: "popup" });
    await vi.waitFor(() => expect(useApp.getState().toasts).toHaveLength(1));
    const toast = useApp.getState().toasts[0];
    expect(toast.text).toBe("Blocked a pop-up to pop.test");
    toast.action!.run();
    await vi.waitFor(() => expect(backend.argsOf("browser_navigate")).toEqual([{ url: "https://pop.test/offer" }]));
  });

  it("offer to download a copied link", async () => {
    const { backend, useApp } = await started({ probe: () => new Promise(() => {}) });
    useApp.setState({ view: "settings" });
    await backend.emit("clipboard-link", { url: "https://www.site.test/watch?v=1" });
    await vi.waitFor(() => expect(useApp.getState().toasts).toHaveLength(1));
    expect(useApp.getState().toasts[0].text).toBe("You copied a video link: site.test/watch?v=1");
    useApp.getState().toasts[0].action!.run();
    expect(useApp.getState().view).toBe("download");
    await vi.waitFor(() => expect(backend.argsOf("probe")[0]).toEqual({ request: { url: "https://www.site.test/watch?v=1", referer: null } }));
  });
});

describe("probing a link", () => {
  it("ignores the answer to an earlier link", async () => {
    const a = deferred<ProbeResult>();
    const b = deferred<ProbeResult>();
    const { useApp } = await started({
      probe: (args: Record<string, unknown>) => ((args.request as { url: string }).url.endsWith("/a") ? a.promise : b.promise),
    });
    const first = useApp.getState().runProbe("https://site.test/a");
    const second = useApp.getState().runProbe("https://site.test/b");
    b.resolve({ title: "B" } as ProbeResult);
    await second;
    a.resolve({ title: "A" } as ProbeResult);
    await first;
    expect(useApp.getState().probe).toMatchObject({ url: "https://site.test/b", loading: false, result: { title: "B" } });
  });
});

describe("new versions of the app", () => {
  it("are read at start-up and announced when a check finds one", async () => {
    const { backend, useApp } = await started({ app_update_status: { current: "0.1.0", latest: null, checkedAt: null, error: null } });
    await vi.waitFor(() => expect(useApp.getState().appUpdate?.current).toBe("0.1.0"));
    expect(useApp.getState().toasts).toHaveLength(0);
    await backend.emit("app-update", {
      current: "0.1.0",
      latest: { version: "0.2.0", url: "https://github.com/the-coder-james/the-downloader/releases/tag/v0.2.0" },
      checkedAt: 1,
      error: null,
    });
    await vi.waitFor(() => expect(useApp.getState().toasts.map((t) => t.text)).toContain("The Downloader 0.2.0 is available"));
  });
});
