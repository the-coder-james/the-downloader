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
