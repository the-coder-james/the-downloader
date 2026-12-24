import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode } from "react";
import {
  ArrowLeft, ArrowRight, Clock, Download, ExternalLink, Globe, LoaderCircle, Minus, MousePointerClick, Plus, RotateCw,
  ShieldCheck, Star, Trash2, TriangleAlert, X,
} from "lucide-react";
import { api, errorText, type DetectedMedia, type Tab } from "../lib/api";
import { fileName, host, kindLabel, timeAgo } from "../lib/format";
import { num, t } from "../i18n";
import { tx } from "../i18n/react";
import { activeTab, useApp } from "../store";
import { ToolsSetup } from "../components/ToolsSetup";
import { Segmented } from "../components/Segmented";
import { AddressInput } from "../components/AddressInput";
import { PlacesPanel } from "../components/PlacesPanel";

type Panel = "media" | "bookmarks" | "history";
const PANELS: Panel[] = ["media", "bookmarks", "history"];

/** The side panel to start with (?panel= lets the preview and tests open one). */
function initialPanel(): Panel {
  const p = new URLSearchParams(location.search).get("panel") as Panel | null;
  return p && PANELS.includes(p) ? p : "media";
}

/**
 * Keeps the native page (a child webview drawn above this HTML) on the slot,
 * and hides it whenever something must be on top: another view, the pick
 * dialog, or no tab.
 */
function usePageSlot(visible: boolean) {
  const slot = useRef<HTMLDivElement>(null);
  const last = useRef("");

  useEffect(() => {
    let frame = 0;
    const send = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const el = slot.current;
        const r = el?.getBoundingClientRect();
        const bounds = r && r.width > 0 && r.height > 0 ? { x: r.left, y: r.top, width: r.width, height: r.height } : null;
        const key = JSON.stringify([bounds, window.innerWidth, visible && !!bounds]);
        if (key === last.current) return;
        last.current = key;
        void api.browserSetLayout(bounds, window.innerWidth, visible && !!bounds).catch(() => {});
      });
    };
    send();
    const observer = new ResizeObserver(send);
    if (slot.current) observer.observe(slot.current);
    observer.observe(document.body);
    window.addEventListener("resize", send);
    // Layout above the slot can change (a notice appears): check again shortly.
    const timer = window.setInterval(send, 500);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener("resize", send);
      window.clearInterval(timer);
    };
  }, [visible]);

  // Leaving the Browser view hides the page.
  useEffect(
    () => () => {
      last.current = "";
      void api.browserSetLayout(null, null, false).catch(() => {});
    },
    [],
  );

  return slot;
}

function tabLabel(tab: Tab): string {
  return tab.title || (tab.url ? host(tab.url) : t("New tab"));
}

export function BrowserView() {
  const snap = useApp((s) => s.browser);
  const tab = useApp(activeTab);
  const detected = useApp((s) => s.detected);
  const blocker = useApp((s) => s.blocker);
  const drmPages = useApp((s) => s.drmPages);
  const settings = useApp((s) => s.settings);
  const picked = useApp((s) => s.picked);
  const openBrowser = useApp((s) => s.openBrowser);
  const notify = useApp((s) => s.notify);
  const places = useApp((s) => s.places);
  const toggleBookmark = useApp((s) => s.toggleBookmark);
  const [address, setAddress] = useState(tab?.url ?? "");
  const [scope, setScope] = useState<"page" | "all">("page");
  const [panel, setPanel] = useState<Panel>(initialPanel);
  // While address suggestions are open the page is hidden: it would cover them.
  const [suggesting, setSuggesting] = useState(false);
  const addressRef = useRef<HTMLInputElement>(null);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  const embedded = snap.mode === "embedded";
  const hasPage = snap.tabs.length > 0;
  const slot = usePageSlot(embedded && hasPage && !picked && !suggesting);

  useEffect(() => setAddress(tab?.url ?? ""), [tab?.id, tab?.url]);

  const pageUrl = tab?.url ?? "";
  const list = useMemo(() => {
    const items = scope === "all" ? detected : pageUrl ? detected.filter((d) => d.pageUrl === pageUrl) : [];
    const order = { hls: 0, dash: 0, mss: 0, video: 1, audio: 2 } as const;
    return [...items].sort((a, b) => order[a.kind] - order[b.kind] || b.detectedAt - a.detectedAt);
  }, [detected, scope, pageUrl]);

  const refreshBrowser = useApp((s) => s.refreshBrowser);

  // Events keep this current; re-read on entry and after every tab action too.
  useEffect(() => {
    void refreshBrowser();
  }, [refreshBrowser]);

  async function act(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
    await refreshBrowser();
  }

  function openPage(url: string) {
    void (hasPage ? act(() => api.browserNavigate(url)) : openBrowser(url));
  }

  function go(e: FormEvent) {
    e.preventDefault();
    if (!address.trim()) return;
    openPage(address);
  }

  const bookmarked = !!tab && places.bookmarks.some((b) => b.url === tab.url);
  function bookmarkPage() {
    if (tab?.url) void toggleBookmark(tab.url, tab.title);
  }

  function getMedia(d: DetectedMedia) {
    useApp.setState({
      picked: {
        pageUrl: d.pageUrl,
        pageTitle: d.pageTitle,
        frameUrl: d.frameUrl,
        directUrl: null,
        isBlob: false,
        width: null,
        height: null,
        duration: null,
        candidates: [d, ...list.filter((x) => x.id !== d.id && x.pageUrl === d.pageUrl)],
      },
    });
  }

  function getFromPage() {
    if (!tab) return;
    useApp.setState({
      picked: {
        pageUrl: tab.url,
        pageTitle: tab.title,
        frameUrl: tab.url,
        directUrl: null,
        isBlob: false,
        width: null,
        height: null,
        duration: null,
        candidates: detected.filter((d) => d.pageUrl === tab.url),
      },
    });
  }

  // Tabs: arrow keys move between them (WAI-ARIA tabs pattern).
  function onTabKey(e: KeyboardEvent, index: number) {
    const last = snap.tabs.length - 1;
    let next: number | null = null;
    if (e.key === "ArrowRight") next = index === last ? 0 : index + 1;
    if (e.key === "ArrowLeft") next = index === 0 ? last : index - 1;
    if (e.key === "Home") next = 0;
    if (e.key === "End") next = last;
    if (e.key === "Delete") {
      e.preventDefault();
      void act(() => api.browserCloseTab(snap.tabs[index].id));
      return;
    }
    if (next == null) return;
    e.preventDefault();
    const id = snap.tabs[next].id;
    void act(() => api.browserSelectTab(id));
    tabRefs.current[id]?.focus();
  }

  // Ctrl/Cmd+T new tab, +W close tab, +L address bar, +D bookmark (while the UI has focus).
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey || picked) return;
      const k = e.key.toLowerCase();
      if (k === "t" && embedded) {
        e.preventDefault();
        void act(() => api.browserNewTab());
      } else if (k === "w" && tab && embedded) {
        e.preventDefault();
        void act(() => api.browserCloseTab(tab.id));
      } else if (k === "l") {
        e.preventDefault();
        addressRef.current?.focus();
        addressRef.current?.select();
      } else if (k === "d" && tab) {
        e.preventDefault();
        bookmarkPage();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [embedded, tab?.id, tab?.url, tab?.title, picked, bookmarked]);

  const pageHost = host(pageUrl);
  const adsAllowedHere = !!settings?.adAllowlist.some((d) => pageHost === d || pageHost.endsWith(`.${d}`));
  const zoom = tab?.zoom ?? 1;

  return (
    <div className="browser-view">
      <h1 className="sr-only">{t("Browser")}</h1>
      <ToolsSetup />

      {embedded && hasPage && (
        <div className="tabbar">
          <div role="tablist" aria-label={t("Open pages")} className="tabs">
            {snap.tabs.map((pageTab, i) => (
              <div key={pageTab.id} className={`tab ${pageTab.id === snap.active ? "on" : ""}`}>
                <button
                  ref={(el) => {
                    tabRefs.current[pageTab.id] = el;
                  }}
                  role="tab"
                  aria-selected={pageTab.id === snap.active}
                  tabIndex={pageTab.id === snap.active ? 0 : -1}
                  className="tab-title"
                  title={pageTab.url}
                  aria-keyshortcuts="Delete"
                  onClick={() => act(() => api.browserSelectTab(pageTab.id))}
                  onKeyDown={(e) => onTabKey(e, i)}
                >
                  {pageTab.loading ? <LoaderCircle size={12} className="spin" aria-hidden /> : <Globe size={12} aria-hidden />}
                  <span>{tabLabel(pageTab)}</span>
                </button>
                {/* Mouse shortcut only; from the keyboard, Delete on the tab (or Ctrl/Cmd+W) closes it. */}
                <button
                  className="icon tab-close"
                  aria-hidden="true"
                  tabIndex={-1}
                  title={t("Close tab")}
                  onClick={() => act(() => api.browserCloseTab(pageTab.id))}
                >
                  <X size={12} aria-hidden />
                </button>
              </div>
            ))}
          </div>
          <button className="icon" aria-label={t("New tab")} title={t("New tab (Ctrl/Cmd+T)")} onClick={() => act(() => api.browserNewTab())}>
            <Plus size={16} aria-hidden />
          </button>
        </div>
      )}

      <form className="browser-bar" onSubmit={go}>
        <button type="button" className="icon" aria-label={t("Back")} disabled={!hasPage} onClick={() => act(() => api.browserHistory("back"))}>
          <ArrowLeft size={16} aria-hidden />
        </button>
        <button type="button" className="icon" aria-label={t("Forward")} disabled={!hasPage} onClick={() => act(() => api.browserHistory("forward"))}>
          <ArrowRight size={16} aria-hidden />
        </button>
        <button type="button" className="icon" aria-label={t("Reload")} disabled={!hasPage} onClick={() => act(() => api.browserReload())}>
          {tab?.loading ? <LoaderCircle size={16} className="spin" aria-hidden /> : <RotateCw size={16} aria-hidden />}
        </button>
        <AddressInput
          value={address}
          onChange={setAddress}
          onPick={openPage}
          onOpenChange={setSuggesting}
          inputRef={addressRef}
        />
        {hasPage && (
          <button
            type="button"
            className="icon"
            aria-pressed={bookmarked}
            aria-label={t("Bookmark this page")}
            aria-keyshortcuts="Control+D Meta+D"
            title={bookmarked ? t("Remove bookmark (Ctrl/Cmd+D)") : t("Bookmark this page (Ctrl/Cmd+D)")}
            onClick={bookmarkPage}
          >
            <Star size={16} aria-hidden className={bookmarked ? "star-on" : ""} />
          </button>
        )}
        <button type="submit" className="primary">
          <Globe size={16} aria-hidden /> {hasPage ? t("Go") : t("Open")}
        </button>
        {hasPage && (
          <>
            <div className="zoom" role="group" aria-label={t("Page zoom")}>
              <button type="button" className="icon" aria-label={t("Zoom out")} onClick={() => act(() => api.browserZoom("out"))}>
                <Minus size={14} aria-hidden />
              </button>
              <button type="button" className="zoom-level" aria-label={t("Zoom {pct}%, reset", { pct: Math.round(zoom * 100) })} onClick={() => act(() => api.browserZoom("reset"))}>
                {Math.round(zoom * 100)}%
              </button>
              <button type="button" className="icon" aria-label={t("Zoom in")} onClick={() => act(() => api.browserZoom("in"))}>
                <Plus size={14} aria-hidden />
              </button>
            </div>
            <button type="button" className="icon" aria-label={t("Open in your web browser")} title={t("Open in your web browser")} onClick={() => act(() => api.browserOpenExternal())}>
              <ExternalLink size={16} aria-hidden />
            </button>
          </>
        )}
      </form>

      {hasPage && drmPages.includes(pageUrl) && (
        <div className="notice warn">
          <TriangleAlert size={16} aria-hidden />
          {t("This page uses DRM. Protected videos can't be downloaded; unprotected ones on the page still can.")}
        </div>
      )}

      <div className="browser-body">
        <div className="page-slot" ref={slot}>
          {!hasPage ? (
            <div className="start">
              <Globe size={36} aria-hidden />
              <h2>{t("Browse to a video")}</h2>
              <p className="muted">
                {tx(
                  "Type an address or a search above. Play the video, then click {b} on it or press {keys}. Streams the page loads appear on the right.",
                  {
                    b: <b>{t("Download this video")}</b>,
                    keys: (
                      <>
                        <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>
                      </>
                    ),
                  },
                )}
              </p>
              <button className="primary" onClick={() => void openBrowser()}>
                <Globe size={16} aria-hidden /> {t("Open the home page")}
              </button>
              <QuickLinks onOpen={openPage} />
            </div>
          ) : !embedded ? (
            <div className="start">
              <Globe size={36} aria-hidden />
              <h2>{tab?.title || pageHost}</h2>
              <p className="muted">
                {t('The page is open in its own window. You can show pages here instead: Settings → Browser → "Show pages".')}
              </p>
            </div>
          ) : suggesting ? null : (
            <div className="start muted" aria-hidden>
              <LoaderCircle className="spin" size={24} />
            </div>
          )}
        </div>

        <aside className="browser-side" aria-label={t("Found media")}>
          <div className="shield small" title={t("Blocked since the app started")}>
            <ShieldCheck size={15} aria-hidden className={blocker?.adsEnabled || blocker?.malwareEnabled ? "ok" : "muted"} />
            <span>{t("{n} ads & trackers", { n: num(blocker?.blockedAds ?? 0) })}</span>
            <span className={blocker?.blockedMalware ? "bad" : ""}>{t("{n} threats", { n: num(blocker?.blockedMalware ?? 0) })}</span>
          </div>
          {hasPage && pageHost && settings && (
            <button
              className="link small"
              onClick={() => {
                const allow = adsAllowedHere
                  ? settings.adAllowlist.filter((d) => !(pageHost === d || pageHost.endsWith(`.${d}`)))
                  : [...settings.adAllowlist, pageHost.replace(/^www\./, "")];
                void useApp.getState().saveSettings({ ...settings, adAllowlist: allow }).then(() => api.browserReload());
              }}
            >
              {adsAllowedHere ? t("Block ads on {host}", { host: pageHost }) : t("Allow ads on {host}", { host: pageHost })}
            </button>
          )}

          {hasPage && (
            <button className="primary" onClick={getFromPage}>
              <Download size={16} aria-hidden /> {t("Get video from this page")}
            </button>
          )}

          <Segmented
            small
            label={t("Side panel")}
            value={panel}
            onChange={setPanel}
            options={[
              { value: "media", label: t("Media") },
              { value: "bookmarks", label: t("Bookmarks") },
              { value: "history", label: t("History") },
            ]}
          />

          {panel !== "media" ? (
            <PlacesPanel kind={panel} onOpen={openPage} />
          ) : (
          <>
          <div className="side-head">
            <h2>{t("Found media")}</h2>
            <button
              className="icon"
              aria-label={t("Clear found media")}
              onClick={() => act(async () => {
                await api.clearDetected();
                useApp.setState({ detected: [] });
              })}
            >
              <Trash2 size={15} aria-hidden />
            </button>
          </div>
          <Segmented
            small
            label={t("Show media from")}
            value={scope}
            onChange={setScope}
            options={[
              { value: "page", label: t("This page") },
              { value: "all", label: t("All pages") },
            ]}
          />

          {list.length === 0 ? (
            <div className="empty small">
              <MousePointerClick size={22} aria-hidden />
              <p>{hasPage ? t("Nothing found on this page yet.") : t("Open a page to start.")}</p>
              <p className="muted small">{t("Press play: many players only fetch the video when it starts.")}</p>
            </div>
          ) : (
            <ul className="media-list compact">
              {list.map((d) => (
                <li key={d.id}>
                  <div className="media-text">
                    <span className={`badge ${d.kind}`}>{kindLabel(d.kind)}</span>
                    <span className="media-name" title={d.url}>{fileName(d.url)}</span>
                    <span className="muted small">
                      {host(d.url)} · {scope === "all" ? `${d.pageTitle || host(d.pageUrl)} · ` : ""}
                      {timeAgo(d.detectedAt)}
                    </span>
                  </div>
                  <button onClick={() => getMedia(d)} aria-label={t("Get {kind} {name}", { kind: kindLabel(d.kind), name: fileName(d.url) })}>
                    <Download size={15} aria-hidden /> {t("Get")}
                  </button>
                </li>
              ))}
            </ul>
          )}
          </>
          )}
        </aside>
      </div>
    </div>
  );
}

/** Bookmarks and recent pages on the start screen. */
function QuickLinks({ onOpen }: { onOpen: (url: string) => void }) {
  const places = useApp((s) => s.places);
  const bookmarks = places.bookmarks.slice(0, 8);
  const recent = places.history.filter((v) => !bookmarks.some((b) => b.url === v.url)).slice(0, 6);
  if (!bookmarks.length && !recent.length) return null;
  const link = (url: string, title: string, icon: ReactNode) => (
    <li key={url}>
      <button className="quick" title={url} onClick={() => onOpen(url)}>
        {icon}
        <span>{title || host(url)}</span>
      </button>
    </li>
  );
  return (
    <div className="quick-links">
      {bookmarks.length > 0 && (
        <section aria-labelledby="ql-bookmarks">
          <h3 id="ql-bookmarks">{t("Bookmarks")}</h3>
          <ul>{bookmarks.map((b) => link(b.url, b.title, <Star size={14} aria-hidden className="star-on" />))}</ul>
        </section>
      )}
      {recent.length > 0 && (
        <section aria-labelledby="ql-recent">
          <h3 id="ql-recent">{t("Recently visited")}</h3>
          <ul>{recent.map((v) => link(v.url, v.title, <Clock size={14} aria-hidden />))}</ul>
        </section>
      )}
    </div>
  );
}
