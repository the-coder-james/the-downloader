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
    useApp.getState().upsertJob(job);
    useApp.setState({ picked: null });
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

/**
 * TDL_DEV_SCENARIO=cblock, with TDL_DEV_OPEN=<a local page that loads
 * /js/flyad.js and /js/normal.js and writes the result in its title>: checks
 * the full-address content blocker blocks the ad script but not the other,
 * and that "Allow ads on" the site lifts it.
 */
export async function runContentBlockerScenario(pageUrl: string) {
  const step = (s: string) => debugLog(`cblock: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const until = async (ok: () => boolean | Promise<boolean>, ms: number) => {
    for (let t = 0; t < ms; t += 250) {
      if (await ok()) return true;
      await wait(250);
    }
    return false;
  };
  const title = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active)?.title ?? "";
  try {
    const ready = await until(async () => ((await api.blockerStatus()).fullUrlRules ?? 0) > 0, 90_000);
    step(`rules ready=${ready} count=${(await api.blockerStatus()).fullUrlRules}`);
    await useApp.getState().openBrowser(pageUrl);
    await until(() => title().startsWith("flyad:"), 15_000);
    step(`blocking on: ${title()}`);

    const host = new URL(pageUrl).hostname;
    await api.saveSettings({ ...before, adAllowlist: [...before.adAllowlist, host] });
    await api.browserReload();
    await wait(500);
    await until(() => title().startsWith("flyad:"), 15_000);
    step(`allowed on ${host}: ${title()}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=danger TDL_DEV_ARG=<an address on a malware list>: opens
 * TDL_DEV_OPEN, then navigates to the listed address; the tab must show the
 * "Dangerous site blocked" page with the blocked address in the bar.
 */
export async function runDangerScenario(safeUrl: string, badUrl: string) {
  const step = (s: string) => debugLog(`danger: ${s}`);
  const tab = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active);
  try {
    await wait(3000); // lists load
    await useApp.getState().openBrowser(safeUrl);
    await wait(2000);
    step(`before: ${tab()?.url} "${tab()?.title}"`);
    await api.browserNavigate(badUrl);
    for (let t = 0; t < 40 && tab()?.title !== "Dangerous site blocked"; t++) await wait(250);
    step(`after: ${tab()?.url} "${tab()?.title}"`);
    await api.browserHistory("back");
    await wait(2000);
    step(`back: ${tab()?.url} "${tab()?.title}"`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    step("done");
  }
}

/**
 * TDL_DEV_SCENARIO=lists: switches two optional filter lists on, waits for
 * them to download and reach the content blocker, then switches them off.
 */
export async function runListsScenario() {
  const step = (s: string) => debugLog(`lists: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const status = () => api.blockerStatus();
  const until = async (ok: () => Promise<boolean>, ms: number) => {
    for (let t = 0; t < ms; t += 500) {
      if (await ok()) return true;
      await wait(500);
    }
    return false;
  };
  try {
    await until(async () => ((await status()).fullUrlRules ?? 0) > 0, 90_000);
    const base = (await status()).fullUrlRules ?? 0;
    step(`rules before: ${base}`);
    await api.saveSettings({ ...before, extraLists: ["ubo-filters", "easylist-de"] });
    const grew = await until(async () => {
      const st = await status();
      const ready = ["ubo-filters", "easylist-de"].every((id) => st.lists.find((l) => l.id === id)?.downloaded);
      return ready && (st.fullUrlRules ?? 0) > base;
    }, 120_000);
    const st = await status();
    step(`with two more lists: grew=${grew} rules=${st.fullUrlRules} enabled=${st.lists.filter((l) => l.enabled).map((l) => l.id).join(",")}`);
    await api.saveSettings({ ...before, extraLists: [] });
    const back = await until(async () => ((await status()).fullUrlRules ?? 0) === base, 60_000);
    step(`after switching them off: back=${back} rules=${(await status()).fullUrlRules}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=doh TDL_DEV_OPEN=https://example.com/: switches
 * DNS-over-HTTPS on (Cloudflare), loads the page, then switches it off.
 */
export async function runDohScenario(pageUrl: string) {
  const step = (s: string) => debugLog(`doh: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const tab = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active);
  try {
    await api.saveSettings({ ...before, dnsOverHttps: "cloudflare" });
    await useApp.getState().openBrowser(pageUrl);
    for (let t = 0; t < 60 && !tab()?.title; t++) await wait(250);
    step(`with Cloudflare: ${tab()?.url} "${tab()?.title}"`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/**
 * TDL_DEV_SCENARIO=scriptlets, with TDL_DEV_RULES='127.0.0.1##+js(set-constant, tdlFlag, true)'
 * and TDL_DEV_OPEN=<a local page whose head script writes "flag:<window.tdlFlag>"
 * in its title and fetches a .m3u8>: the scriptlet runs before the page's own
 * scripts, the media detector still works, and switching off removes it.
 */
export async function runScriptletScenario(pageUrl: string) {
  const step = (s: string) => debugLog(`scriptlets: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  const tab = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active);
  const until = async (ok: () => boolean | Promise<boolean>, ms: number) => {
    for (let t = 0; t < ms; t += 250) {
      if (await ok()) return true;
      await wait(250);
    }
    return false;
  };
  try {
    await api.saveSettings({ ...before, scriptlets: true });
    await until(async () => !/setting up|^off/.test((await api.blockerStatus()).scriptlets), 120_000);
    step(`status: ${(await api.blockerStatus()).scriptlets}`);
    await useApp.getState().openBrowser(pageUrl);
    await until(() => (tab()?.title ?? "").startsWith("flag:"), 15_000);
    await wait(1000);
    const found = useApp.getState().detected.filter((d) => d.pageUrl.startsWith(pageUrl)).length;
    step(`on: title "${tab()?.title}", media found by the detector: ${found}`);
    await api.browserNavigate(pageUrl + "?second");
    await wait(500);
    await until(() => (tab()?.title ?? "").startsWith("flag:"), 15_000);
    step(`on, next page in the same tab: title "${tab()?.title}"`);
    await api.saveSettings({ ...before, scriptlets: false });
    await api.browserNavigate(pageUrl + "?again");
    await wait(500);
    await until(() => (tab()?.title ?? "").startsWith("flag:"), 15_000);
    step(`off: title "${tab()?.title}"`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("settings restored; done");
  }
}

/** TDL_DEV_SCENARIO=safebrowsing: a made-up key is refused and nothing is saved. */
export async function runSafeBrowsingScenario() {
  const step = (s: string) => debugLog(`safebrowsing: ${s}`);
  try {
    step(`before: ${JSON.stringify(await api.safeBrowsingStatus())}`);
    try {
      await api.safeBrowsingSetKey("AIzaSyD-not-a-real-key-0000000000000000");
      step("UNEXPECTED: a made-up key was accepted");
    } catch (e) {
      step(`refused: ${e instanceof Error ? e.message : String(e)}`);
    }
    step(`after: ${JSON.stringify(await api.safeBrowsingStatus())}`);
  } finally {
    step("done");
  }
}

/**
 * TDL_DEV_SCENARIO=schedule TDL_DEV_DIR=<folder> TDL_DEV_OPEN=<a small video
 * file's address>: schedules one download in 8 s (trimmed, prefer H.264) and
 * one in 75 s, waits for the first. The second is left scheduled, to check
 * it survives a restart. The download folder setting is left on <folder>:
 * the test restores the settings file itself.
 */
export async function runScheduleScenario(fileUrl: string, dir: string) {
  const step = (s: string) => debugLog(`schedule: ${s}`);
  try {
    const before = useApp.getState().settings ?? (await api.getSettings());
    await api.saveSettings({ ...before, downloadDir: dir });
    const a = await api.startDownload({ url: fileUrl, title: "Scheduled soon", quality: "best", startAt: Date.now() + 8000, trimStart: 1, trimEnd: 3, compat: "prefer-h264" });
    const b = await api.startDownload({ url: fileUrl, title: "Scheduled later", quality: "best", startAt: Date.now() + 75_000 });
    step(`A ${a.id} status=${a.status} startsIn=${Math.round(((a.startAt ?? 0) - Date.now()) / 1000)}s; B ${b.id} startsIn=${Math.round(((b.startAt ?? 0) - Date.now()) / 1000)}s`);
    useApp.getState().upsertJob(a);
    useApp.getState().upsertJob(b);
    for (let t = 0; t < 120 && !["done", "error"].includes(useApp.getState().jobs[a.id]?.status ?? ""); t++) await wait(500);
    const ja = useApp.getState().jobs[a.id];
    step(`A: status=${ja?.status} file=${ja?.filePath ?? ""} error=${ja?.error ?? ""}`);
    step(`B: status=${useApp.getState().jobs[b.id]?.status}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    step("done");
  }
}

/**
 * TDL_DEV_SCENARIO=lang: switches the app to Japanese, checks the interface
 * and the warning page the Rust side draws (TDL_DEV_ARG = a blocked site),
 * then puts the language setting back.
 */
export async function runLangScenario(safeUrl: string, badUrl: string) {
  const step = (s: string) => debugLog(`lang: ${s}`);
  const tab = () => useApp.getState().browser.tabs.find((t) => t.id === useApp.getState().browser.active);
  const before = useApp.getState().settings ?? (await api.getSettings());
  try {
    await wait(3000); // lists load
    await useApp.getState().saveSettings({ ...before, language: "ja" });
    await wait(500);
    const nav = [...document.querySelectorAll(".nav-label")].map((e) => e.textContent).join("|");
    step(`ui: html lang=${document.documentElement.lang} nav=${nav}`);
    await useApp.getState().openBrowser(safeUrl);
    await wait(2000);
    await api.browserNavigate(badUrl);
    for (let t = 0; t < 40 && !tab()?.title.includes("危険"); t++) await wait(250);
    step(`warning tab title: "${tab()?.title}"`);
    await api.browserHistory("back");
    await wait(1500);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await useApp.getState().saveSettings({ ...before });
    await wait(300);
    step(`restored: language=${useApp.getState().settings?.language} html lang=${document.documentElement.lang}`);
    step("done");
  }
}

/**
 * TDL_DEV_SCENARIO=thumbs: opens a local page (so its host is one the user
 * opened), then asks for thumbnails through Rust: an image on that host, a
 * page that isn't an image, and the same image on a host the user didn't open.
 */
export async function runThumbScenario(pageUrl: string) {
  const step = (s: string) => debugLog(`thumbs: ${s}`);
  const ask = (url: string) =>
    api.thumbnail(url).then(
      (d) => `ok ${d.slice(0, 23)}… (${d.length} chars)`,
      (e) => `refused: ${String(e)}`,
    );
  try {
    await useApp.getState().openBrowser(pageUrl);
    await wait(2000);
    const base = pageUrl.replace(/\/$/, "");
    step(`image on the opened host: ${await ask(`${base}/thumb.jpg`)}`);
    step(`a page, not an image: ${await ask(`${base}/index.html`)}`);
    step(`same image, host not opened: ${await ask(base.replace("127.0.0.1", "localhost") + "/thumb.jpg")}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    step("done");
  }
}

/**
 * TDL_DEV_SCENARIO=download TDL_DEV_DIR=<folder>: one plain download of
 * TDL_DEV_OPEN with yt-dlp, to the end. Puts the download folder back.
 */
export async function runDownloadScenario(fileUrl: string, dir: string) {
  const step = (s: string) => debugLog(`download: ${s}`);
  const before = useApp.getState().settings ?? (await api.getSettings());
  try {
    await api.saveSettings({ ...before, downloadDir: dir });
    const job = await api.startDownload({ url: fileUrl, title: "Plain download", quality: "best" });
    useApp.getState().upsertJob(job);
    for (let t = 0; t < 240 && !["done", "error"].includes(useApp.getState().jobs[job.id]?.status ?? ""); t++) await wait(500);
    const j = useApp.getState().jobs[job.id];
    step(`status=${j?.status} file=${j?.filePath ?? ""} bytes=${j?.downloadedBytes ?? ""} error=${j?.error ?? ""}`);
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    await api.saveSettings(before);
    step("done");
  }
}

/** The new-version notice (ADR-0018): the commands are allowed, and GitHub answers. */
export async function runUpdateScenario() {
  const step = (s: string) => debugLog(`update: ${s}`);
  try {
    const first = await api.appUpdateStatus();
    step(`status: current=${first.current} latest=${first.latest?.version ?? "none"} checked=${first.checkedAt != null}`);
    useApp.getState().setView("settings");
    await wait(800);
    const card = () => [...document.querySelectorAll("section.card")].find((c) => c.querySelector("h2")?.textContent === "App version");
    step(`card before: ${card()?.querySelector("[role=status]")?.textContent ?? "missing"}`);
    // What the background check (20 s after start-up) leaves in Settings.
    for (let t = 0; t < 60 && useApp.getState().appUpdate?.checkedAt == null; t++) await wait(500);
    await wait(300);
    step(`card after the background check: ${card()?.querySelector("[role=status]")?.textContent ?? "missing"}`);
    // "Check now", as a person would press it.
    const button = [...(card()?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.includes("Check now"));
    button?.click();
    await wait(200);
    step(`while checking: ${card()?.querySelector("[role=status]")?.textContent}`);
    for (let t = 0; t < 40 && button?.disabled; t++) await wait(250);
    step(`after Check now: ${card()?.querySelector("[role=status]")?.textContent} · ${card()?.querySelector(".muted.small")?.textContent}`);
    try {
      await api.openAppUpdate();
      step("open: opened (unexpected with no newer version)");
    } catch (e) {
      step(`open refused: ${String(e)}`);
    }
  } catch (e) {
    step(`FAILED: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    step("done");
  }
}
