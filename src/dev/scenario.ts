// Debug builds only: TDL_DEV_OPEN=<url> TDL_DEV_SCENARIO=tabs npm run tauri dev
// drives the real browser tabs through a fixed script and writes each step to
// the app log, so the embedded browser can be checked without clicking.
import { api } from "../lib/api";
import { debugLog } from "../lib/log";
import { useApp } from "../store";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function runTabScenario(firstUrl: string) {
  const step = (s: string) => debugLog(`scenario: ${s}`);
  const tabs = () => useApp.getState().browser;
  try {
    step("open first page");
    await useApp.getState().openBrowser(firstUrl);
    await wait(4000);
    step(`tabs=${tabs().tabs.length} active=${tabs().active}`);

    step("new tab");
    await api.browserNewTab("https://example.com/");
    await useApp.getState().refreshBrowser();
    await wait(3000);
    step(`tabs=${tabs().tabs.length} active=${tabs().active}`);

    step("select first tab");
    await api.browserSelectTab(tabs().tabs[0].id);
    await useApp.getState().refreshBrowser();
    await wait(1500);

    step("open the pick dialog (page must hide)");
    useApp.setState({
      picked: {
        pageUrl: firstUrl, pageTitle: "", frameUrl: firstUrl, directUrl: null, isBlob: true,
        width: null, height: null, duration: null, candidates: [],
      },
    });
    await wait(1500);
    step("close the dialog (page must show again)");
    useApp.setState({ picked: null });
    await wait(1500);

    step("zoom in");
    const z = await api.browserZoom("in");
    step(`zoom=${z}`);
    await api.browserZoom("reset");

    step("switch to Downloads view (page must hide)");
    useApp.setState({ view: "queue" });
    await wait(1500);
    step("back to Browser view (page must show)");
    useApp.setState({ view: "browser" });
    await wait(1500);

    step("close second tab");
    await api.browserCloseTab(tabs().tabs[1].id);
    await useApp.getState().refreshBrowser();
    await wait(1000);
    step(`tabs=${tabs().tabs.length} active=${tabs().active}`);
    step("done");
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/** TDL_DEV_SCENARIO=places: history, bookmarks and suggestions in the real app. */
export async function runPlacesScenario(firstUrl: string) {
  const step = (s: string) => debugLog(`places: ${s}`);
  const tab = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active);
  const show = async (what: string) => {
    const l = await api.placesList();
    step(`${what}: history=[${l.history.map((v) => `${v.url} "${v.title}" x${v.visits}`).join(", ")}] bookmarks=[${l.bookmarks.map((b) => b.url).join(", ")}]`);
  };
  try {
    step("open first page");
    await useApp.getState().openBrowser(firstUrl);
    await wait(5000);
    await show("after first load");

    step("navigate to example.com, then back to the first page");
    await api.browserNavigate("https://example.com/");
    await wait(3000);
    await api.browserNavigate(firstUrl);
    await wait(4000);
    await show("after two more loads");

    step("bookmark the page");
    const t = tab();
    if (!t) throw new Error("no active tab");
    await useApp.getState().toggleBookmark(t.url, t.title);
    step(`store bookmarks=${useApp.getState().places.bookmarks.length}`);

    const s = await api.placesSuggest("exa");
    step(`suggest "exa": ${s.map((x) => `${x.url}${x.bookmarked ? " (bookmarked)" : ""}`).join(", ")}`);

    step("remove the bookmark and example.com from history");
    await useApp.getState().toggleBookmark(t.url, t.title);
    await api.historyRemove("https://example.com/");
    await show("at the end");
    step("done");
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/**
 * TDL_DEV_SCENARIO=live TDL_DEV_DIR=<folder>: records a live stream for a
 * while, then "Stop and save". Saves into <folder>, and puts the download
 * folder setting back afterwards.
 */
export async function runLiveScenario(liveUrl: string, dir: string) {
  const step = (s: string) => debugLog(`live: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const job = (id: string) => useApp.getState().jobs[id];
  const until = async (ok: () => boolean, ms: number) => {
    for (let t = 0; t < ms && !ok(); t += 250) await wait(250);
    return ok();
  };
  try {
    useApp.setState({ view: "queue" });
    await api.saveSettings({ ...before, downloadDir: dir });
    step(`start recording ${liveUrl}`);
    const started = await api.startDownload({ url: liveUrl, quality: "480" });
    useApp.setState((s) => ({ jobs: { ...s.jobs, [started.id]: started } }));
    const live = await until(() => !!job(started.id)?.live, 40_000);
    step(`live=${live} status=${job(started.id)?.status} stage=${job(started.id)?.stage}`);
    if (!live) throw new Error(`not recognised as live: ${job(started.id)?.error ?? ""}`);
    await wait(15_000);
    step(`recorded so far: ${job(started.id)?.downloadedBytes ?? 0} bytes`);
    step("stop and save");
    await api.stopRecording(started.id);
    await until(() => ["done", "error"].includes(job(started.id)?.status ?? ""), 60_000);
    const j = job(started.id);
    step(`status=${j?.status} file=${j?.filePath ?? ""} error=${j?.error ?? ""}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=blob TDL_DEV_DIR=<folder>: opens a page that plays a video
 * from a whole-file Blob and picks it itself, then saves it from the page.
 */
export async function runBlobScenario(pageUrl: string, dir: string) {
  const step = (s: string) => debugLog(`blob: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const until = async (ok: () => boolean, ms: number) => {
    for (let t = 0; t < ms && !ok(); t += 250) await wait(250);
    return ok();
  };
  try {
    await api.saveSettings({ ...before, downloadDir: dir });
    step(`open ${pageUrl}`);
    await useApp.getState().openBrowser(pageUrl);
    const got = await until(() => !!useApp.getState().picked?.blobUrl, 30_000);
    const picked = useApp.getState().picked;
    step(`picked=${got} blobUrl=${picked?.blobUrl ?? ""} tab=${picked?.tab ?? ""}`);
    if (!picked?.blobUrl || !picked.tab) throw new Error("no blob pick");
    const job = await api.blobSave(picked.tab, picked.blobUrl, picked.pageTitle, picked.pageUrl);
    useApp.setState((s) => ({ jobs: { ...s.jobs, [job.id]: job }, picked: null }));
    await until(() => ["done", "error"].includes(useApp.getState().jobs[job.id]?.status ?? ""), 30_000);
    const j = useApp.getState().jobs[job.id];
    step(`status=${j?.status} bytes=${j?.downloadedBytes ?? 0} file=${j?.filePath ?? ""} error=${j?.error ?? ""}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=mse TDL_DEV_DIR=<folder>: opens a page whose player feeds
 * a MediaSource and picks the video itself, then records from the player
 * until the player ends the stream.
 */
export async function runMseScenario(pageUrl: string, dir: string) {
  const step = (s: string) => debugLog(`mse: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const until = async (ok: () => boolean, ms: number) => {
    for (let t = 0; t < ms && !ok(); t += 250) await wait(250);
    return ok();
  };
  try {
    await api.saveSettings({ ...before, downloadDir: dir });
    step(`open ${pageUrl}`);
    await useApp.getState().openBrowser(pageUrl);
    const got = await until(() => !!useApp.getState().picked?.mseUrl, 30_000);
    const picked = useApp.getState().picked;
    step(`picked=${got} mseUrl=${picked?.mseUrl ?? ""} tab=${picked?.tab ?? ""}`);
    if (!picked?.mseUrl || !picked.tab) throw new Error("no MediaSource pick");
    const job = await api.mseRecordStart(picked.tab, picked.mseUrl, picked.pageTitle, picked.pageUrl);
    useApp.setState((s) => ({ jobs: { ...s.jobs, [job.id]: job }, picked: null }));
    await until(() => ["done", "error"].includes(useApp.getState().jobs[job.id]?.status ?? ""), 60_000);
    const j = useApp.getState().jobs[job.id];
    step(`status=${j?.status} bytes=${j?.downloadedBytes ?? 0} file=${j?.filePath ?? ""} error=${j?.error ?? ""}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=nre TDL_DEV_DIR=<folder>, with TDL_DEV_OPEN=<base URL of a
 * local site with clear/master.m3u8 and drm/master.m3u8>: downloads the clear
 * stream with N_m3u8DL-RE and checks the protected one is refused.
 */
export async function runNreScenario(base: string, dir: string) {
  const step = (s: string) => debugLog(`nre: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const until = async (ok: () => boolean, ms: number) => {
    for (let t = 0; t < ms && !ok(); t += 250) await wait(250);
    return ok();
  };
  const finished = (id: string) => ["done", "error", "cancelled"].includes(useApp.getState().jobs[id]?.status ?? "");
  try {
    await api.saveSettings({ ...before, downloadDir: dir });
    const tools = (await api.toolStatus()).tools;
    step(`engine: ${JSON.stringify(tools.find((t) => t.name === "N_m3u8DL-RE")?.path ?? null)}`);
    const root = base.replace(/\/$/, "");
    const clear = await api.startDownload({ url: `${root}/clear/master.m3u8`, title: "Local HLS", quality: "best", engine: "nre" });
    const drm = await api.startDownload({ url: `${root}/drm/master.m3u8`, title: "Protected HLS", quality: "best", engine: "nre" });
    useApp.setState((s) => ({ jobs: { ...s.jobs, [clear.id]: clear, [drm.id]: drm } }));
    await until(() => finished(clear.id) && finished(drm.id), 90_000);
    for (const [name, id] of [["clear", clear.id], ["drm", drm.id]] as const) {
      const j = useApp.getState().jobs[id];
      step(`${name}: status=${j?.status} file=${j?.filePath ?? ""} error=${j?.error ?? ""}`);
    }
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}
