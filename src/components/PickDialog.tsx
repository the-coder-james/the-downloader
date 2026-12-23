import { useEffect, useMemo, useRef, useState } from "react";
import { Globe, LoaderCircle, TriangleAlert, X } from "lucide-react";
import { api, errorText, type ProbeResult } from "../lib/api";
import { KIND_LABEL, fileName, host } from "../lib/format";
import { useApp } from "../store";
import { ProbeCard } from "./ProbeCard";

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
  const [probes, setProbes] = useState<Record<string, ProbeEntry>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const userChose = useRef(false);
  const dialogRef = useRef<HTMLDivElement>(null);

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
        title: KIND_LABEL[c.kind],
        detail: `${fileName(c.url)} · ${host(c.url)}`,
        isPage: false,
      });
    }
    if (picked.directUrl) {
      add({
        key: "direct",
        url: picked.directUrl,
        referer: picked.frameUrl || picked.pageUrl || null,
        title: "The video's own file",
        detail: `${fileName(picked.directUrl)} · ${host(picked.directUrl)}`,
        isPage: false,
      });
    }
    if (picked.pageUrl) {
      add({
        key: "page",
        url: picked.pageUrl,
        referer: null,
        title: "The page (site support in yt-dlp)",
        detail: host(picked.pageUrl),
        isPage: true,
      });
    }
    if (picked.frameUrl && picked.frameUrl !== picked.pageUrl) {
      add({
        key: "frame",
        url: picked.frameUrl,
        referer: picked.pageUrl || null,
        title: "The embedded player",
        detail: host(picked.frameUrl),
        isPage: true,
      });
    }
    return list;
  }, [picked]);

  // Probe the page and the two most likely streams as soon as the dialog opens.
  useEffect(() => {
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
    setProbes((p) => ({ ...p, [s.key]: { loading: true } }));
    try {
      const result = await api.probe(s.url, s.referer);
      setProbes((p) => ({ ...p, [s.key]: { loading: false, result } }));
    } catch (e) {
      setProbes((p) => ({ ...p, [s.key]: { loading: false, error: errorText(e) } }));
    }
  }

  if (!picked) return null;
  const current = sources.find((s) => s.key === selected);
  const currentProbe = current ? probes[current.key] : undefined;
  const anyLoading =
    Object.values(probes).some((p) => p.loading) || (sources.length > 0 && Object.keys(probes).length === 0);
  const drm = drmPages.includes(picked.pageUrl);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="dialog" role="dialog" aria-modal="true" aria-labelledby="pick-title" tabIndex={-1} ref={dialogRef}>
        <header className="dialog-head">
          <div>
            <h2 id="pick-title">Download this video</h2>
            <p className="muted small">
              {picked.pageTitle || host(picked.pageUrl)}
              {picked.isBlob ? " · streamed through a blob: player" : ""}
              {picked.height ? ` · playing at ${picked.height}p` : ""}
            </p>
          </div>
          <button className="icon" onClick={close} aria-label="Close">
            <X size={18} />
          </button>
        </header>

        {drm && (
          <div className="notice warn">
            <TriangleAlert size={16} />
            This page uses DRM. If the video itself is protected, it cannot be downloaded.
          </div>
        )}

        <div className="pick-body">
          <aside className="pick-sources" aria-label="Sources">
            <p className="label">Where the video comes from</p>
            {sources.length === 0 && <p className="muted small">Nothing found yet. Play the video for a few seconds, then try again.</p>}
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
                        {p?.result && <span className="ok">{p.result.formats.length} formats</span>}
                        {p?.error && <span className="bad">Not usable</span>}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </aside>

          <section className="pick-main">
            {!current && anyLoading && (
              <div className="empty">
                <LoaderCircle className="spin" size={28} />
                <p>Asking yt-dlp what's there…</p>
              </div>
            )}
            {!current && !anyLoading && (
              <div className="empty">
                <TriangleAlert size={28} />
                <p>None of the sources could be read.</p>
                <p className="muted small">
                  Play the video for a few seconds so its stream loads, then click the button on the video again.
                  If you had to sign in, set cookies to "Built-in browser" in Settings.
                </p>
              </div>
            )}
            {current && currentProbe?.loading && (
              <div className="empty">
                <LoaderCircle className="spin" size={28} />
                <p>Reading {current.title.toLowerCase()}…</p>
              </div>
            )}
            {current && currentProbe?.error && (
              <div className="empty">
                <TriangleAlert size={28} />
                <p className="pre-line">{currentProbe.error}</p>
              </div>
            )}
            {current && currentProbe?.result && <ProbeCard result={currentProbe.result} onQueued={close} />}
          </section>
        </div>
      </div>
    </div>
  );
}
