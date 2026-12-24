import { useMemo, useState } from "react";
import { Captions, Download, Film, Music, Radio, TriangleAlert } from "lucide-react";
import { api, errorText, type FormatInfo, type ProbeResult, type Quality } from "../lib/api";
import { PRESETS, bytes, duration, formatLabel, languageName, parseTime } from "../lib/format";
import { useApp } from "../store";
import { Segmented } from "./Segmented";
import { PlaylistCard } from "./PlaylistCard";


interface Props {
  result: ProbeResult;
  onQueued?: () => void;
}

/** Shows what yt-dlp found at a URL and lets the user pick a quality or an exact format. */
export function ProbeCard({ result, onQueued }: Props) {
  if (result.playlist) return <PlaylistCard result={result} playlist={result.playlist} onQueued={onQueued} />;
  return <VideoCard result={result} onQueued={onQueued} />;
}

function VideoCard({ result, onQueued }: Props) {
  const settings = useApp((s) => s.settings);
  const notify = useApp((s) => s.notify);
  const setView = useApp((s) => s.setView);
  const [quality, setQuality] = useState<Quality>(settings?.defaultQuality ?? "best");
  const [formatId, setFormatId] = useState<string | null>(null);
  const [showFormats, setShowFormats] = useState(false);
  const [busy, setBusy] = useState(false);
  const [subs, setSubs] = useState<string[]>([]);
  const [audioLang, setAudioLang] = useState<string>("");
  const [fromStart, setFromStart] = useState(false);
  // ?more opens it (preview and accessibility checks).
  const [moreOpen, setMoreOpen] = useState(() => new URLSearchParams(location.search).has("more"));
  const [trimFrom, setTrimFrom] = useState("");
  const [trimTo, setTrimTo] = useState("");
  const [compat, setCompat] = useState<"" | "prefer-h264" | "convert-h264">("");
  const [startAt, setStartAt] = useState("");
  const from = parseTime(trimFrom);
  const to = parseTime(trimTo);
  const trimError =
    Number.isNaN(from) || Number.isNaN(to)
      ? "Use times like 1:30 or 1:02:03"
      : from != null && to != null && to <= from
        ? "The end must come after the start"
        : null;
  const startMs = startAt ? new Date(startAt).getTime() : null;
  const startError = startMs != null && (Number.isNaN(startMs) || startMs <= Date.now()) ? "Choose a time in the future" : null;

  const manualSubs = result.subtitles.filter((t) => !t.auto);
  const autoSubs = result.subtitles.filter((t) => t.auto);
  // Automatic captions picked from the list are shown as chips too.
  const shownSubs = [...manualSubs, ...autoSubs.filter((t) => subs.includes(t.lang))];
  const toggleSub = (lang: string) =>
    setSubs((list) => (list.includes(lang) ? list.filter((l) => l !== lang) : [...list, lang]));
  const subName = (t: { lang: string; name: string | null }) => t.name || languageName(t.lang);

  // Only offer presets the video can actually reach.
  const maxHeight = useMemo(
    () => Math.max(0, ...result.formats.map((f) => f.height ?? 0)),
    [result.formats],
  );
  const presets = PRESETS.filter(
    (p) => p.value === "best" || p.value === "audio" || maxHeight === 0 || Number(p.value) < maxHeight,
  );
  const selected: FormatInfo | undefined = result.formats.find((f) => f.id === formatId);

  async function download() {
    setBusy(true);
    try {
      await api.startDownload({
        url: result.sourceUrl,
        title: result.title,
        thumbnail: result.thumbnail,
        referer: result.referer,
        formatId: selected?.id ?? null,
        formatNeedsAudio: selected?.kind === "video",
        quality: selected ? undefined : quality,
        subtitles: subs,
        audioLanguage: audioLang || null,
        liveFromStart: result.liveFromStart && fromStart,
        trimStart: from,
        trimEnd: to,
        compat: compat || null,
        startAt: startMs,
      });
      notify({
        kind: "info",
        text: `Added to downloads: ${result.title}`,
        action: { label: "View", run: () => setView("queue") },
      });
      onQueued?.();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="probe-card">
      <div className="probe-head">
        <div className="thumb">
          {result.thumbnail ? (
            <img src={result.thumbnail} alt="" referrerPolicy="no-referrer" />
          ) : (
            <Film size={32} aria-hidden />
          )}
          {result.duration ? <span className="thumb-time">{duration(result.duration)}</span> : null}
        </div>
        <div className="probe-meta">
          <h2 title={result.title}>{result.title}</h2>
          <p className="muted">
            {[result.uploader, result.extractor === "Generic" ? "Direct stream" : result.extractor]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <div className="chips">
            {result.isLive && (
              <span className="chip warn">
                <Radio size={12} aria-hidden /> Live: records until you press "Stop and save" in Downloads
              </span>
            )}
            {result.drmRemoved && (
              <span className="chip warn">
                <TriangleAlert size={12} /> Some versions are DRM-protected and were left out
              </span>
            )}
          </div>
        </div>
      </div>

      {result.liveFromStart && (
        <div className="field">
          <label className="switch">
            <input type="checkbox" checked={fromStart} onChange={(e) => setFromStart(e.target.checked)} />
            Record from the beginning of the stream, not from now
          </label>
          <p className="muted small">Uses yt-dlp's experimental "live from start" mode, which can take a while to catch up.</p>
        </div>
      )}

      <div className="field">
        <span className="label" aria-hidden>Quality</span>
        <Segmented
          label="Quality"
          value={selected ? null : quality}
          onChange={(q) => {
            setQuality(q);
            setFormatId(null);
          }}
          options={presets.map((p) => ({
            value: p.value,
            label: (
              <>
                {p.value === "audio" ? <Music size={13} aria-hidden /> : null}
                {p.label}
              </>
            ),
          }))}
        />
      </div>

      {result.audioLanguages.length > 1 && (
        <div className="field">
          <label className="label" htmlFor="audio-lang">Audio language</label>
          <select
            id="audio-lang"
            className="inline"
            value={audioLang}
            onChange={(e) => setAudioLang(e.target.value)}
            disabled={selected?.kind === "av" || selected?.kind === "audio"}
          >
            <option value="">Site's default ({languageName(result.audioLanguages[0])})</option>
            {result.audioLanguages.map((l) => (
              <option key={l} value={l}>{languageName(l)}</option>
            ))}
          </select>
          {(selected?.kind === "av" || selected?.kind === "audio") && (
            <p className="muted small">The chosen format already has its own audio.</p>
          )}
        </div>
      )}

      {result.subtitles.length > 0 && (
        <div className="field">
          <span className="label" id="subs-label">Subtitles</span>
          <div className="chips sub-chips" role="group" aria-labelledby="subs-label">
            {shownSubs.map((t) => (
              <button
                key={t.lang}
                type="button"
                className={`chip toggle ${subs.includes(t.lang) ? "on" : ""}`}
                aria-pressed={subs.includes(t.lang)}
                title={t.auto ? "Automatic captions" : undefined}
                onClick={() => toggleSub(t.lang)}
              >
                <Captions size={12} aria-hidden /> {subName(t)}
                {t.auto ? <span className="muted"> (auto)</span> : null}
              </button>
            ))}
            {autoSubs.length > 0 && (
              <select
                aria-label="Add automatic captions"
                className="inline small"
                value=""
                onChange={(e) => {
                  if (e.target.value) toggleSub(e.target.value);
                }}
              >
                <option value="">{manualSubs.length ? "Automatic captions…" : "Add automatic captions…"}</option>
                {autoSubs
                  .filter((t) => !subs.includes(t.lang))
                  .map((t) => ({ t, name: subName(t) }))
                  .sort((a, b) => a.name.localeCompare(b.name))
                  .map(({ t, name }) => (
                    <option key={t.lang} value={t.lang}>{name}</option>
                  ))}
              </select>
            )}
          </div>
          {subs.length > 0 && (
            <p className="muted small">
              {quality === "audio" && !selected
                ? "Saved as .srt files next to the audio."
                : settings?.embedSubtitles === false
                  ? "Saved as .srt files next to the video (Settings → Downloads)."
                  : "Added inside the video file. You can save them as .srt files instead in Settings → Downloads."}
            </p>
          )}
        </div>
      )}

      {!result.isLive && (
        <div className="field">
          <button className="link" onClick={() => setMoreOpen((v) => !v)} aria-expanded={moreOpen}>
            {moreOpen ? "Fewer options" : "More options"}
          </button>
          {moreOpen && (
            <div className="more-options">
              <div className="opt-row" role="group" aria-labelledby="trim-label">
                <span id="trim-label" className="opt-label">Keep only</span>
                <label className="sr-only" htmlFor="trim-from">From</label>
                <input id="trim-from" type="text" inputMode="numeric" placeholder="from 0:00" value={trimFrom} onChange={(e) => setTrimFrom(e.target.value)} />
                <span className="muted" aria-hidden>–</span>
                <label className="sr-only" htmlFor="trim-to">To</label>
                <input id="trim-to" type="text" inputMode="numeric" placeholder={`to ${result.duration ? duration(result.duration) : "the end"}`} value={trimTo} onChange={(e) => setTrimTo(e.target.value)} />
              </div>
              {trimError && <p className="small bad">{trimError}</p>}
              <div className="opt-row">
                <label className="opt-label" htmlFor="compat">Plays on</label>
                <select id="compat" className="inline" value={compat} onChange={(e) => setCompat(e.target.value as typeof compat)}>
                  <option value="">Any player (best quality)</option>
                  <option value="prefer-h264">Most devices (prefer H.264, no converting)</option>
                  <option value="convert-h264">Old devices and TVs (convert to H.264 if needed, slower)</option>
                </select>
              </div>
              <div className="opt-row">
                <label className="opt-label" htmlFor="start-at">Start at</label>
                <input id="start-at" type="datetime-local" value={startAt} onChange={(e) => setStartAt(e.target.value)} />
                {startAt && <button className="link small" onClick={() => setStartAt("")}>Now instead</button>}
              </div>
              {startError && <p className="small bad">{startError}</p>}
              <p className="muted small">Trimming cuts at the nearest keyframes, so the part kept can start a moment early.</p>
            </div>
          )}
        </div>
      )}

      {result.formats.length > 1 && (
        <div className="field">
          <button className="link" onClick={() => setShowFormats((v) => !v)} aria-expanded={showFormats}>
            {showFormats ? "Hide" : "Choose an exact format"} ({result.formats.length})
          </button>
          {showFormats && (
            <ul className="format-list" aria-label="Formats">
              {result.formats.map((f) => {
                const l = formatLabel(f);
                return (
                  <li key={f.id}>
                    <button
                      type="button"
                      aria-pressed={formatId === f.id}
                      className={formatId === f.id ? "on" : ""}
                      onClick={() => setFormatId(formatId === f.id ? null : f.id)}
                    >
                      <span className="fmt-main">{l.main}</span>
                      <span className="fmt-detail">{l.detail}</span>
                      <span className="fmt-size">{bytes(f.filesize)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}

      <div className="actions">
        <span className="muted small">
          Saves to {settings?.downloadDir || "your Downloads folder"}
          {selected ? ` · format ${selected.id}` : ""}
          {subs.length ? ` · ${subs.length} subtitle${subs.length > 1 ? "s" : ""}` : ""}
        </span>
        <button className="primary" onClick={download} disabled={busy || !!trimError || !!startError}>
          <Download size={16} /> {startMs ? "Schedule" : "Download"}
        </button>
      </div>
    </div>
  );
}
