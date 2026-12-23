import { useMemo, useState } from "react";
import { Download, Film, Music, Radio, TriangleAlert } from "lucide-react";
import { api, errorText, type FormatInfo, type ProbeResult, type Quality } from "../lib/api";
import { bytes, duration, formatLabel } from "../lib/format";
import { useApp } from "../store";

const PRESETS: { value: Quality; label: string }[] = [
  { value: "best", label: "Best" },
  { value: "1080", label: "1080p" },
  { value: "720", label: "720p" },
  { value: "480", label: "480p" },
  { value: "audio", label: "Audio only" },
];

interface Props {
  result: ProbeResult;
  onQueued?: () => void;
}

/** Shows what yt-dlp found at a URL and lets the user pick a quality or an exact format. */
export function ProbeCard({ result, onQueued }: Props) {
  const settings = useApp((s) => s.settings);
  const notify = useApp((s) => s.notify);
  const setView = useApp((s) => s.setView);
  const [quality, setQuality] = useState<Quality>(settings?.defaultQuality ?? "best");
  const [formatId, setFormatId] = useState<string | null>(null);
  const [showFormats, setShowFormats] = useState(false);
  const [busy, setBusy] = useState(false);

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
          <h3 title={result.title}>{result.title}</h3>
          <p className="muted">
            {[result.uploader, result.extractor === "Generic" ? "Direct stream" : result.extractor]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <div className="chips">
            {result.isLive && (
              <span className="chip warn">
                <Radio size={12} /> Live: records from now until you cancel
              </span>
            )}
            {result.playlistCount ? (
              <span className="chip">First of {result.playlistCount} videos on this page</span>
            ) : null}
            {result.drmRemoved && (
              <span className="chip warn">
                <TriangleAlert size={12} /> Some versions are DRM-protected and were left out
              </span>
            )}
          </div>
        </div>
      </div>

      <div className="field">
        <span className="label" id="quality-label">Quality</span>
        <div className="segmented" role="radiogroup" aria-labelledby="quality-label">
          {presets.map((p) => (
            <button
              key={p.value}
              role="radio"
              aria-checked={!selected && quality === p.value}
              className={!selected && quality === p.value ? "on" : ""}
              onClick={() => {
                setQuality(p.value);
                setFormatId(null);
              }}
            >
              {p.value === "audio" ? <Music size={13} /> : null}
              {p.label}
            </button>
          ))}
        </div>
      </div>

      {result.formats.length > 1 && (
        <div className="field">
          <button className="link" onClick={() => setShowFormats((v) => !v)} aria-expanded={showFormats}>
            {showFormats ? "Hide" : "Choose an exact format"} ({result.formats.length})
          </button>
          {showFormats && (
            <ul className="format-list" role="listbox" aria-label="Formats">
              {result.formats.map((f) => {
                const l = formatLabel(f);
                return (
                  <li key={f.id}>
                    <button
                      role="option"
                      aria-selected={formatId === f.id}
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
        </span>
        <button className="primary" onClick={download} disabled={busy}>
          <Download size={16} /> Download
        </button>
      </div>
    </div>
  );
}
