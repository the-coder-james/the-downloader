import { useEffect, useState, type FormEvent } from "react";
import { Globe, Link, LoaderCircle, MousePointerClick, Search, TriangleAlert } from "lucide-react";
import { ProbeCard } from "../components/ProbeCard";
import { ToolsSetup } from "../components/ToolsSetup";
import { OtherEngine, isStreamUrl } from "../components/OtherEngine";
import { useApp } from "../store";
import { t } from "../i18n";
import { tx } from "../i18n/react";

/** "master" from ".../master.m3u8", for a title. */
function fileNameOf(url: string): string {
  try {
    const last = new URL(url).pathname.split("/").filter(Boolean).pop() ?? "video";
    return decodeURIComponent(last).replace(/\.(m3u8|mpd)$/i, "") || "video";
  } catch {
    return "video";
  }
}

export function DownloadView() {
  const probe = useApp((s) => s.probe);
  const runProbe = useApp((s) => s.runProbe);
  const resetProbe = useApp((s) => s.resetProbe);
  const openBrowser = useApp((s) => s.openBrowser);
  const setView = useApp((s) => s.setView);
  const [input, setInput] = useState(probe.url);

  // A link can arrive from elsewhere (a copied link): show it.
  useEffect(() => {
    if (probe.url) setInput(probe.url);
  }, [probe.url]);

  function submit(e: FormEvent) {
    e.preventDefault();
    const url = input.trim();
    if (!url) return;
    const full = /^https?:\/\//i.test(url) ? url : `https://${url}`;
    setInput(full);
    void runProbe(full);
  }

  return (
    <div className="view">
      <header className="view-head">
        <h1>{t("Download from a link")}</h1>
        <p className="muted">
          {t("Paste the address of a page with a video, or of the stream itself (.m3u8, .mpd, .mp4).")}
        </p>
      </header>

      <ToolsSetup />

      <form className="url-form" onSubmit={submit}>
        <label className="sr-only" htmlFor="url">{t("Video or page address")}</label>
        <div className="input-icon">
          <Link size={16} aria-hidden />
          <input
            id="url"
            type="text"
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            placeholder="https://example.com/watch/123"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            autoFocus
          />
        </div>
        <button className="primary" type="submit" disabled={probe.loading || !input.trim()}>
          {probe.loading ? <LoaderCircle size={16} className="spin" /> : <Search size={16} />}
          {t("Find video")}
        </button>
      </form>

      {probe.loading && (
        <div className="card empty">
          <LoaderCircle className="spin" size={28} />
          <p>{t("Asking yt-dlp what's at this address…")}</p>
        </div>
      )}

      {probe.error && (
        <div className="card empty">
          <TriangleAlert size={28} />
          <p className="pre-line">{probe.error}</p>
          <p className="muted small">
            {tx(
              "Some sites only reveal the video while it plays. Open the page in the built-in browser, play the video, and click {b} on it.",
              { b: <b>{t("Download this video")}</b> },
            )}
          </p>
          <div className="row">
            <button onClick={() => { void openBrowser(probe.url); setView("browser"); }}>
              <Globe size={16} /> {t("Open in the browser")}
            </button>
            <button className="ghost" onClick={resetProbe}>{t("Clear")}</button>
          </div>
        </div>
      )}
      {probe.error && isStreamUrl(probe.url) && (
        <OtherEngine url={probe.url} referer={probe.referer} title={fileNameOf(probe.url)} onQueued={resetProbe} />
      )}

      {probe.result && <ProbeCard result={probe.result} onQueued={resetProbe} />}

      {!probe.loading && !probe.error && !probe.result && (
        <div className="how">
          <div className="how-item">
            <Link size={20} />
            <div>
              <h2 className="h3">{t("Paste a link")}</h2>
              <p className="muted small">{t("Works with the 1,800+ sites yt-dlp supports, and with direct stream links.")}</p>
            </div>
          </div>
          <div className="how-item">
            <MousePointerClick size={20} />
            <div>
              <h2 className="h3">{t("Or click the video")}</h2>
              <p className="muted small">
                {tx(
                  'For "blob:" videos and sites yt-dlp doesn\'t know, browse to the page in the {browser} and click the video. The app finds the stream behind it.',
                  { browser: <button className="link" onClick={() => setView("browser")}>{t("built-in browser")}</button> },
                )}
              </p>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
