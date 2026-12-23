import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  ArrowLeft, ArrowRight, Download, Globe, LoaderCircle, MousePointerClick, RotateCw, ShieldCheck, Trash2,
  TriangleAlert, X,
} from "lucide-react";
import { api, errorText, type DetectedMedia } from "../lib/api";
import { KIND_LABEL, fileName, host, timeAgo } from "../lib/format";
import { useApp } from "../store";
import { ToolsSetup } from "../components/ToolsSetup";

export function BrowserView() {
  const browser = useApp((s) => s.browser);
  const detected = useApp((s) => s.detected);
  const blocker = useApp((s) => s.blocker);
  const drmPages = useApp((s) => s.drmPages);
  const settings = useApp((s) => s.settings);
  const openBrowser = useApp((s) => s.openBrowser);
  const notify = useApp((s) => s.notify);
  const [address, setAddress] = useState(browser.url);
  const [scope, setScope] = useState<"page" | "all">("page");

  useEffect(() => setAddress(browser.url), [browser.url]);

  const list = useMemo(() => {
    const items = scope === "page" && browser.url ? detected.filter((d) => d.pageUrl === browser.url) : detected;
    const order = { hls: 0, dash: 0, mss: 0, video: 1, audio: 2 } as const;
    return [...items].sort((a, b) => order[a.kind] - order[b.kind] || b.detectedAt - a.detectedAt);
  }, [detected, scope, browser.url]);

  async function go(e: FormEvent) {
    e.preventDefault();
    if (!address.trim()) return;
    if (browser.open) {
      try {
        await api.browserNavigate(address);
      } catch (err) {
        notify({ kind: "error", text: errorText(err) });
      }
    } else {
      await openBrowser(address);
    }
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
    useApp.setState({
      picked: {
        pageUrl: browser.url,
        pageTitle: browser.title,
        frameUrl: browser.url,
        directUrl: null,
        isBlob: false,
        width: null,
        height: null,
        duration: null,
        candidates: detected.filter((d) => d.pageUrl === browser.url),
      },
    });
  }

  const pageHost = host(browser.url);
  const adsAllowedHere = !!settings?.adAllowlist.some((d) => pageHost === d || pageHost.endsWith(`.${d}`));

  return (
    <div className="view">
      <header className="view-head">
        <h1>Browser</h1>
        <p className="muted">
          Browse to a video and click <b>Download this video</b> on it. The page opens in its own window; this panel
          controls it and lists the media it finds.
        </p>
      </header>

      <ToolsSetup />

      <form className="browser-bar" onSubmit={go}>
        <button type="button" className="icon" aria-label="Back" disabled={!browser.open} onClick={() => api.browserHistory("back")}>
          <ArrowLeft size={16} />
        </button>
        <button type="button" className="icon" aria-label="Forward" disabled={!browser.open} onClick={() => api.browserHistory("forward")}>
          <ArrowRight size={16} />
        </button>
        <button type="button" className="icon" aria-label="Reload" disabled={!browser.open} onClick={() => api.browserReload()}>
          {browser.loading ? <LoaderCircle size={16} className="spin" /> : <RotateCw size={16} />}
        </button>
        <label className="sr-only" htmlFor="address">Address or search</label>
        <input
          id="address"
          type="text"
          spellCheck={false}
          autoComplete="off"
          placeholder="Search or type an address"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
        />
        <button type="submit" className="primary">
          <Globe size={16} /> {browser.open ? "Go" : "Open browser"}
        </button>
        {browser.open && (
          <button type="button" className="icon" aria-label="Close browser" onClick={() => api.browserClose()}>
            <X size={16} />
          </button>
        )}
      </form>

      <div className="browser-status">
        <div className="page-info">
          {browser.open ? (
            <>
              <strong title={browser.title}>{browser.title || pageHost || "Loading…"}</strong>
              <span className="muted small" title={browser.url}>{browser.url}</span>
            </>
          ) : (
            <span className="muted">The browser is closed.</span>
          )}
        </div>
        <div className="shield" title="Blocked since the app started">
          <ShieldCheck size={16} className={blocker?.adsEnabled || blocker?.malwareEnabled ? "ok" : "muted"} />
          <span>{blocker?.blockedAds ?? 0} ads & trackers</span>
          <span className={blocker?.blockedMalware ? "bad" : ""}>{blocker?.blockedMalware ?? 0} threats</span>
          {browser.open && pageHost && settings && (
            <button
              className="link small"
              onClick={() => {
                const list = adsAllowedHere
                  ? settings.adAllowlist.filter((d) => !(pageHost === d || pageHost.endsWith(`.${d}`)))
                  : [...settings.adAllowlist, pageHost.replace(/^www\./, "")];
                void useApp.getState().saveSettings({ ...settings, adAllowlist: list }).then(() => api.browserReload());
              }}
            >
              {adsAllowedHere ? "Block ads on this site" : "Allow ads on this site"}
            </button>
          )}
        </div>
      </div>

      {browser.open && drmPages.includes(browser.url) && (
        <div className="notice warn">
          <TriangleAlert size={16} />
          This page uses DRM. Protected videos can't be downloaded; unprotected ones on the page still can.
        </div>
      )}

      <section className="card">
        <div className="card-head">
          <h2>Found media</h2>
          <div className="row">
            <div className="segmented small" role="radiogroup" aria-label="Show">
              <button role="radio" aria-checked={scope === "page"} className={scope === "page" ? "on" : ""} onClick={() => setScope("page")}>
                This page
              </button>
              <button role="radio" aria-checked={scope === "all"} className={scope === "all" ? "on" : ""} onClick={() => setScope("all")}>
                All pages
              </button>
            </div>
            {browser.open && (
              <button onClick={getFromPage}>
                <Download size={16} /> Get video from this page
              </button>
            )}
            <button className="icon" aria-label="Clear list" onClick={() => { void api.clearDetected(); useApp.setState({ detected: [] }); }}>
              <Trash2 size={16} />
            </button>
          </div>
        </div>

        {list.length === 0 ? (
          <div className="empty">
            <MousePointerClick size={28} />
            <p>{browser.open ? "Nothing found on this page yet." : "Open the browser to start."}</p>
            <p className="muted small">
              Streams appear here as the page loads them. Press play: many players only fetch the video when it
              starts.
            </p>
          </div>
        ) : (
          <ul className="media-list">
            {list.map((d) => (
              <li key={d.id}>
                <span className={`badge ${d.kind}`}>{KIND_LABEL[d.kind]}</span>
                <div className="media-text">
                  <span className="media-name" title={d.url}>{fileName(d.url)}</span>
                  <span className="muted small">
                    {host(d.url)} · {scope === "all" ? `${d.pageTitle || host(d.pageUrl)} · ` : ""}
                    {timeAgo(d.detectedAt)}
                  </span>
                </div>
                <button onClick={() => getMedia(d)}>
                  <Download size={15} /> Get
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
