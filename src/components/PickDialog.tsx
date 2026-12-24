import { useEffect, useMemo, useRef, useState } from "react";
import { Circle, FileDown, Globe, LoaderCircle, TriangleAlert, X } from "lucide-react";
import { api, errorText, type ProbeResult } from "../lib/api";
import { fileName, host, kindLabel } from "../lib/format";
import { lang, plural, t } from "../i18n";
import { tx, useLang } from "../i18n/react";
import { useApp } from "../store";
import { ProbeCard } from "./ProbeCard";
import { OtherEngine, isStreamUrl } from "./OtherEngine";

interface Source {
  key: string;
  url: string;
  referer: string | null;
  title: string;
  detail: string;
  isPage: boolean;
}

interface ProbeEntry {
  loading: boolean;
  result?: ProbeResult;
  error?: string;
}

/**
 * Opens when the user clicks "Download this video" in the browser (or "Get"
 * on a detected stream). Lists every place the video could come from, probes
 * the most likely ones in parallel and shows the first that works.
 */
export function PickDialog() {
  const picked = useApp((s) => s.picked);
  const close = useApp((s) => s.closePicked);
  const drmPages = useApp((s) => s.drmPages);
  const notify = useApp((s) => s.notify);
  const setView = useApp((s) => s.setView);
  const [savingBlob, setSavingBlob] = useState(false);
  const [startingRec, setStartingRec] = useState(false);
  const [probes, setProbes] = useState<Record<string, ProbeEntry>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const userChose = useRef(false);
  // Each pick gets a number; answers to an earlier pick's probes are dropped.
  const generation = useRef(0);
  const dialogRef = useRef<HTMLDivElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const language = useLang();

  // Remember where focus was, and give it back when the dialog closes.
  useEffect(() => {
    if (!picked) return;
    returnFocus.current = document.activeElement as HTMLElement | null;
    return () => {
      const el = returnFocus.current;
      if (el && el.isConnected) el.focus();
    };
  }, [picked]);

  /** Keeps Tab and Shift+Tab inside the dialog. */
  function trapTab(e: React.KeyboardEvent) {
    if (e.key !== "Tab" || !dialogRef.current) return;
    const focusable = Array.from(
      dialogRef.current.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select, textarea, summary, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => el.offsetParent !== null);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === dialogRef.current)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  const sources = useMemo<Source[]>(() => {
    if (!picked) return [];
    const list: Source[] = [];
    const seen = new Set<string>();
    const add = (s: Source) => {
      if (!seen.has(s.url)) {
        seen.add(s.url);
        list.push(s);
      }
    };
    for (const c of picked.candidates) {
      add({
        key: c.id,
        url: c.url,
        referer: c.frameUrl || picked.pageUrl || null,
        title: kindLabel(c.kind),
        detail: `${fileName(c.url)} · ${host(c.url)}`,
        isPage: false,
      });
    }
    if (picked.directUrl) {
      add({
        key: "direct",
        url: picked.directUrl,
        referer: picked.frameUrl || picked.pageUrl || null,
        title: t("The video's own file"),
        detail: `${fileName(picked.directUrl)} · ${host(picked.directUrl)}`,
        isPage: false,
      });
    }
    if (picked.pageUrl) {
      add({
        key: "page",
        url: picked.pageUrl,
        referer: null,
        title: t("The page (site support in yt-dlp)"),
        detail: host(picked.pageUrl),
        isPage: true,
      });
    }
    if (picked.frameUrl && picked.frameUrl !== picked.pageUrl) {
      add({
        key: "frame",
        url: picked.frameUrl,
        referer: picked.pageUrl || null,
        title: t("The embedded player"),
        detail: host(picked.frameUrl),
        isPage: true,
      });
    }
    return list;
    // The titles are text in the interface language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picked, language]);

  // Probe the page and the two most likely streams as soon as the dialog opens.
  useEffect(() => {
    generation.current++;
    setProbes({});
    setSelected(null);
    userChose.current = false;
    if (!picked) return;
    const first = [
      ...sources.filter((s) => !s.isPage).slice(0, 2),
      ...sources.filter((s) => s.isPage),
    ];
    first.forEach((s) => void probe(s));
    dialogRef.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picked]);

  // Choose what to show: a site extractor's answer beats a raw stream, which
  // beats the generic page answer.
  useEffect(() => {
    if (userChose.current) return;
    const ok = sources.filter((s) => probes[s.key]?.result);
    const score = (s: Source) => {
      const r = probes[s.key]!.result!;
      if (s.isPage && r.extractor !== "Generic") return 0;
      if (!s.isPage) return 1;
      return 2;
    };
    ok.sort((a, b) => score(a) - score(b));
    if (ok[0]) setSelected(ok[0].key);
  }, [probes, sources]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);

  async function probe(s: Source) {
    const gen = generation.current;
    setProbes((p) => ({ ...p, [s.key]: { loading: true } }));
    let entry: ProbeEntry;
    try {
      entry = { loading: false, result: await api.probe(s.url, s.referer) };
    } catch (e) {
      entry = { loading: false, error: errorText(e) };
    }
    if (gen === generation.current) setProbes((p) => ({ ...p, [s.key]: entry }));
  }

  if (!picked) return null;
  const current = sources.find((s) => s.key === selected);
  const currentProbe = current ? probes[current.key] : undefined;
  const anyLoading =
    Object.values(probes).some((p) => p.loading) || (sources.length > 0 && Object.keys(probes).length === 0);
  const drm = drmPages.includes(picked.pageUrl);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="pick-title"
        aria-describedby="pick-desc"
        tabIndex={-1}
        ref={dialogRef}
        onKeyDown={trapTab}
      >
        <header className="dialog-head">
          <div>
            <h2 id="pick-title">{t("Download this video")}</h2>
            <p className="muted small" id="pick-desc">
              {picked.pageTitle || host(picked.pageUrl)}
              {picked.isBlob ? t(" · streamed through a blob: player") : ""}
              {picked.height ? t(" · playing at {h}p", { h: String(picked.height) }) : ""}
            </p>
          </div>
          <button className="icon" onClick={close} aria-label={t("Close")}>
            <X size={18} />
          </button>
        </header>

        {drm && (
          <div className="notice warn">
            <TriangleAlert size={16} />
            {t("This page uses DRM. If the video itself is protected, it cannot be downloaded.")}
          </div>
        )}

        {picked.blobUrl && picked.tab && (
          <div className="blob-save">
            <FileDown size={20} aria-hidden />
            <div>
              <p><b>{t("The page holds this video as a single file.")}</b></p>
              <p className="muted small">
                {t(
                  "There is no stream address to give yt-dlp, but the page can hand the file over as it is. The app checks that it is a video or audio file before saving it.",
                )}
              </p>
            </div>
            <button
              className="primary"
              disabled={savingBlob}
              onClick={async () => {
                setSavingBlob(true);
                try {
                  const job = await api.blobSave(picked.tab!, picked.blobUrl!, picked.pageTitle, picked.pageUrl);
                  useApp.getState().upsertJob(job);
                  notify({ kind: "info", text: t("Saving from the page: {title}", { title: job.title }), action: { label: t("View"), run: () => setView("queue") } });
                  close();
                } catch (e) {
                  notify({ kind: "error", text: errorText(e) });
                } finally {
                  setSavingBlob(false);
                }
              }}
            >
              {savingBlob ? <LoaderCircle size={16} className="spin" aria-hidden /> : <FileDown size={16} aria-hidden />} {t("Save it from the page")}
            </button>
          </div>
        )}

        <div className="pick-body">
          <aside className="pick-sources" aria-label={t("Sources")}>
            <p className="label">{t("Where the video comes from")}</p>
            {sources.length === 0 && <p className="muted small">{t("Nothing found yet. Play the video for a few seconds, then try again.")}</p>}
            <ul>
              {sources.map((s) => {
                const p = probes[s.key];
                return (
                  <li key={s.key}>
                    <button
                      className={`source ${selected === s.key ? "on" : ""}`}
                      onClick={() => {
                        userChose.current = true;
                        setSelected(s.key);
                        if (!p) void probe(s);
                      }}
                    >
                      <span className="source-title">
                        {s.isPage ? <Globe size={13} /> : null}
                        {s.title}
                      </span>
                      <span className="source-detail" title={s.url}>{s.detail}</span>
                      <span className="source-state">
                        {p?.loading && <LoaderCircle size={13} className="spin" />}
                        {p?.result && <span className="ok">{plural(p.result.formats.length, "{n} format", "{n} formats")}</span>}
                        {p?.error && <span className="bad">{t("Not usable")}</span>}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </aside>

          <section className="pick-main" aria-live="polite" aria-busy={anyLoading}>
            {!current && anyLoading && (
              <div className="empty">
                <LoaderCircle className="spin" size={28} />
                <p>{t("Asking yt-dlp what's there…")}</p>
              </div>
            )}
            {!current && !anyLoading && (
              <div className="empty">
                <TriangleAlert size={28} />
                <p>{t("None of the sources could be read.")}</p>
                <p className="muted small">
                  {t(
                    'Play the video for a few seconds so its stream loads, then click the button on the video again. If you had to sign in, set cookies to "Built-in browser" in Settings.',
                  )}
                </p>
              </div>
            )}
            {current && currentProbe?.loading && (
              <div className="empty">
                <LoaderCircle className="spin" size={28} />
                <p>{t("Reading {what}…", { what: lang() === "en" ? current.title.toLowerCase() : current.title })}</p>
              </div>
            )}
            {current && currentProbe?.error && (
              <>
                <div className="empty">
                  <TriangleAlert size={28} />
                  <p className="pre-line">{currentProbe.error}</p>
                </div>
                {!current.isPage && isStreamUrl(current.url) && !drm && (
                  <OtherEngine url={current.url} referer={current.referer} title={picked.pageTitle || host(picked.pageUrl)} onQueued={close} />
                )}
              </>
            )}
            {current && currentProbe?.result && <ProbeCard result={currentProbe.result} onQueued={close} />}
          </section>
        </div>

        {picked.mseUrl && picked.tab && !drm && (
          <footer className="pick-record">
            <div>
              <p>{tx("{b} Record from the player instead.", { b: <b>{t("None of these work?")}</b> })}</p>
              <p className="muted small">
                {t(
                  'The app saves what the player loads while the video plays: play it from the start and let it run. It stops at the end, or when you press "Stop and save" in Downloads. Not possible for DRM-protected video.',
                )}
              </p>
            </div>
            <button
              disabled={startingRec}
              onClick={async () => {
                setStartingRec(true);
                try {
                  const job = await api.mseRecordStart(picked.tab!, picked.mseUrl!, picked.pageTitle, picked.pageUrl);
                  useApp.getState().upsertJob(job);
                  notify({ kind: "info", text: t("Recording from the player. Keep the video playing."), action: { label: t("View"), run: () => setView("queue") } });
                  close();
                } catch (e) {
                  notify({ kind: "error", text: errorText(e) });
                } finally {
                  setStartingRec(false);
                }
              }}
            >
              {startingRec ? <LoaderCircle size={16} className="spin" aria-hidden /> : <Circle size={14} className="rec-dot" aria-hidden />} {t("Record from the player")}
            </button>
          </footer>
        )}
      </div>
    </div>
  );
}
