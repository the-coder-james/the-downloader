import { useMemo, useState } from "react";
import { Captions, Download, Film, Music, Radio, TriangleAlert } from "lucide-react";
import { api, errorText, type FormatInfo, type ProbeResult, type Quality } from "../lib/api";
import { PRESETS, bytes, duration, formatLabel, languageName, parseTime, presetLabel } from "../lib/format";
import { lang, plural, t } from "../i18n";
import { useApp } from "../store";
import { Segmented } from "./Segmented";
import { PlaylistCard } from "./PlaylistCard";


/** Downloads can start at most this far ahead (jobs.rs MAX_SCHEDULE_MS). */
const MAX_SCHEDULE_MS = 30 * 24 * 3600 * 1000;

/** A time as a datetime-local value ("2026-12-24T18:30"), in local time. */
function localInputValue(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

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
  const [exactCut, setExactCut] = useState(false);
  const [startAt, setStartAt] = useState("");
  const from = parseTime(trimFrom);
  const to = parseTime(trimTo);
  const trimError =
    Number.isNaN(from) || Number.isNaN(to)
      ? t("Use times like 1:30 or 1:02:03")
      : from != null && to != null && to <= from
        ? t("The end must come after the start")
        : null;
  const startMs = startAt ? new Date(startAt).getTime() : null;
  const startError =
    startMs == null
      ? null
      : Number.isNaN(startMs) || startMs <= Date.now()
        ? t("Choose a time in the future")
        : startMs > Date.now() + MAX_SCHEDULE_MS
          ? t("Downloads can be scheduled at most 30 days ahead.")
          : null;

  const manualSubs = result.subtitles.filter((track) => !track.auto);
  const autoSubs = result.subtitles.filter((track) => track.auto);
  // Automatic captions picked from the list are shown as chips too.
  const shownSubs = [...manualSubs, ...autoSubs.filter((track) => subs.includes(track.lang))];
  const toggleSub = (lang: string) =>
    setSubs((list) => (list.includes(lang) ? list.filter((l) => l !== lang) : [...list, lang]));
  const subName = (track: { lang: string; name: string | null }) => track.name || languageName(track.lang);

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
        exactCut: (from != null || to != null) && exactCut,
        startAt: startMs,
      });
      notify({
        kind: "info",
        text: t("Added to downloads: {title}", { title: result.title }),
        action: { label: t("View"), run: () => setView("queue") },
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
            {[result.uploader, result.extractor === "Generic" ? t("Direct stream") : result.extractor]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <div className="chips">
            {result.isLive && (
              <span className="chip warn">
                <Radio size={12} aria-hidden /> {t('Live: records until you press "Stop and save" in Downloads')}
              </span>
            )}
            {result.drmRemoved && (
              <span className="chip warn">
                <TriangleAlert size={12} /> {t("Some versions are DRM-protected and were left out")}
              </span>
            )}
          </div>
        </div>
      </div>

      {result.liveFromStart && (
        <div className="field">
          <label className="switch">
            <input type="checkbox" checked={fromStart} onChange={(e) => setFromStart(e.target.checked)} />
            {t("Record from the beginning of the stream, not from now")}
          </label>
          <p className="muted small">{t('Uses yt-dlp\'s experimental "live from start" mode, which can take a while to catch up.')}</p>
        </div>
      )}

      <div className="field">
        <span className="label" aria-hidden>{t("Quality")}</span>
        <Segmented
          label={t("Quality")}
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
                {presetLabel(p.value)}
              </>
            ),
          }))}
        />
      </div>

      {result.audioLanguages.length > 1 && (
        <div className="field">
          <label className="label" htmlFor="audio-lang">{t("Audio language")}</label>
          <select
            id="audio-lang"
            className="inline"
            value={audioLang}
            onChange={(e) => setAudioLang(e.target.value)}
            disabled={selected?.kind === "av" || selected?.kind === "audio"}
          >
            <option value="">{t("Site's default ({name})", { name: languageName(result.audioLanguages[0]) })}</option>
            {result.audioLanguages.map((l) => (
              <option key={l} value={l}>{languageName(l)}</option>
            ))}
          </select>
          {(selected?.kind === "av" || selected?.kind === "audio") && (
            <p className="muted small">{t("The chosen format already has its own audio.")}</p>
          )}
        </div>
      )}

      {result.subtitles.length > 0 && (
        <div className="field">
          <span className="label" id="subs-label">{t("Subtitles")}</span>
          <div className="chips sub-chips" role="group" aria-labelledby="subs-label">
            {shownSubs.map((track) => (
              <button
                key={track.lang}
                type="button"
                className={`chip toggle ${subs.includes(track.lang) ? "on" : ""}`}
                aria-pressed={subs.includes(track.lang)}
                title={track.auto ? t("Automatic captions") : undefined}
                onClick={() => toggleSub(track.lang)}
              >
                <Captions size={12} aria-hidden /> {subName(track)}
                {track.auto ? <span className="muted">{t(" (auto)")}</span> : null}
              </button>
            ))}
            {autoSubs.length > 0 && (
              <select
                aria-label={t("Add automatic captions")}
                className="inline small"
                value=""
                onChange={(e) => {
                  if (e.target.value) toggleSub(e.target.value);
                }}
              >
                <option value="">{manualSubs.length ? t("Automatic captions…") : t("Add automatic captions…")}</option>
                {autoSubs
                  .filter((track) => !subs.includes(track.lang))
                  .map((track) => ({ track, name: subName(track) }))
                  .sort((a, b) => a.name.localeCompare(b.name, lang()))
                  .map(({ track, name }) => (
                    <option key={track.lang} value={track.lang}>{name}</option>
                  ))}
              </select>
            )}
          </div>
          {subs.length > 0 && (
            <p className="muted small">
              {quality === "audio" && !selected
                ? t("Saved as .srt files next to the audio.")
                : settings?.embedSubtitles === false
                  ? t("Saved as .srt files next to the video (Settings → Downloads).")
                  : t("Added inside the video file. You can save them as .srt files instead in Settings → Downloads.")}
            </p>
          )}
        </div>
      )}

      {!result.isLive && (
        <div className="field">
          <button className="link" onClick={() => setMoreOpen((v) => !v)} aria-expanded={moreOpen}>
            {moreOpen ? t("Fewer options") : t("More options")}
          </button>
          {moreOpen && (
            <div className="more-options">
              <div className="opt-row" role="group" aria-labelledby="trim-label">
                <span id="trim-label" className="opt-label">{t("Keep only")}</span>
                <label className="sr-only" htmlFor="trim-from">{t("From")}</label>
                <input id="trim-from" type="text" inputMode="numeric" placeholder={t("from 0:00")} value={trimFrom} onChange={(e) => setTrimFrom(e.target.value)} />
                <span className="muted" aria-hidden>–</span>
                <label className="sr-only" htmlFor="trim-to">{t("To")}</label>
                <input id="trim-to" type="text" inputMode="numeric" placeholder={t("to {time}", { time: result.duration ? duration(result.duration) : t("the end") })} value={trimTo} onChange={(e) => setTrimTo(e.target.value)} />
              </div>
              {trimError && <p className="small bad">{trimError}</p>}
              <div className="opt-row">
                <label className="opt-label" htmlFor="compat">{t("Plays on")}</label>
                <select id="compat" className="inline" value={compat} onChange={(e) => setCompat(e.target.value as typeof compat)}>
                  <option value="">{t("Any player (best quality)")}</option>
                  <option value="prefer-h264">{t("Most devices (prefer H.264, no converting)")}</option>
                  <option value="convert-h264">{t("Old devices and TVs (convert to H.264 if needed, slower)")}</option>
                </select>
              </div>
              <div className="opt-row">
                <label className="opt-label" htmlFor="start-at">{t("Start at")}</label>
                <input id="start-at" type="datetime-local" max={localInputValue(Date.now() + MAX_SCHEDULE_MS)} value={startAt} onChange={(e) => setStartAt(e.target.value)} />
                {startAt && <button className="link small" onClick={() => setStartAt("")}>{t("Now instead")}</button>}
              </div>
              {startError && <p className="small bad">{startError}</p>}
              {(trimFrom.trim() || trimTo.trim()) && (
                <>
                  <label className="switch small">
                    <input type="checkbox" checked={exactCut} onChange={(e) => setExactCut(e.target.checked)} />
                    {t("Cut exactly (slower: re-encodes around the cuts)")}
                  </label>
                  {!exactCut && (
                    <p className="warn-text small">
                      {t("Without it, the cut is made at the nearest keyframes, so the part kept can start a moment early.")}
                    </p>
                  )}
                </>
              )}
            </div>
          )}
        </div>
      )}

      {result.formats.length > 1 && (
        <div className="field">
          <button className="link" onClick={() => setShowFormats((v) => !v)} aria-expanded={showFormats}>
            {t(showFormats ? "Hide ({n})" : "Choose an exact format ({n})", { n: result.formats.length })}
          </button>
          {showFormats && (
            <ul className="format-list" aria-label={t("Formats")}>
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
          {t("Saves to {dir}", { dir: settings?.downloadDir || t("your Downloads folder") })}
          {selected ? t(" · format {id}", { id: selected.id }) : ""}
          {subs.length ? plural(subs.length, " · {n} subtitle", " · {n} subtitles") : ""}
        </span>
        <button className="primary" onClick={download} disabled={busy || !!trimError || !!startError}>
          <Download size={16} /> {startMs ? t("Schedule") : t("Download")}
        </button>
      </div>
    </div>
  );
}
