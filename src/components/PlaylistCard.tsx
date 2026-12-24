import { useEffect, useMemo, useRef, useState } from "react";
import { Download, ListVideo, Music } from "lucide-react";
import { api, errorText, type Playlist, type ProbeResult, type Quality } from "../lib/api";
import { PRESETS, duration } from "../lib/format";
import { useApp } from "../store";
import { Segmented } from "./Segmented";

interface Props {
  result: ProbeResult;
  playlist: Playlist;
  onQueued?: () => void;
}

/** A playlist or channel: choose the videos and a quality, and queue them all. */
export function PlaylistCard({ result, playlist, onQueued }: Props) {
  const settings = useApp((s) => s.settings);
  const notify = useApp((s) => s.notify);
  const setView = useApp((s) => s.setView);
  const entries = playlist.entries;
  const [quality, setQuality] = useState<Quality>(settings?.defaultQuality ?? "best");
  const [chosen, setChosen] = useState<Set<string>>(() => new Set(entries.map((e) => e.url)));
  const [useFolder, setUseFolder] = useState(true);
  const [busy, setBusy] = useState(false);
  const allRef = useRef<HTMLInputElement>(null);

  const all = chosen.size === entries.length;
  const none = chosen.size === 0;
  useEffect(() => {
    if (allRef.current) allRef.current.indeterminate = !all && !none;
  }, [all, none]);

  const chosenTime = useMemo(
    () => entries.reduce((sum, e) => sum + (chosen.has(e.url) ? (e.duration ?? 0) : 0), 0),
    [entries, chosen],
  );

  function toggle(url: string) {
    setChosen((prev) => {
      const next = new Set(prev);
      if (next.has(url)) next.delete(url);
      else next.add(url);
      return next;
    });
  }

  async function download() {
    const picked = entries.filter((e) => chosen.has(e.url));
    setBusy(true);
    try {
      const added = await api.startDownloads(
        picked.map((e) => ({
          url: e.url,
          title: e.title,
          thumbnail: e.thumbnail,
          referer: result.referer,
          quality,
          subfolder: useFolder ? result.title : null,
        })),
      );
      const n = added.length;
      notify({
        kind: n === picked.length ? "info" : "warn",
        text:
          n === picked.length
            ? `Added ${n} video${n === 1 ? "" : "s"} to downloads`
            : `Added ${n} of ${picked.length} videos; the others have addresses that can't be downloaded`,
        action: { label: "View", run: () => setView("queue") },
      });
      onQueued?.();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  const count = playlist.truncated
    ? `First ${entries.length}${playlist.total ? ` of ${playlist.total}` : ""} videos`
    : `${entries.length} video${entries.length === 1 ? "" : "s"}`;

  return (
    <div className="probe-card">
      <div className="probe-head">
        <div className="thumb">
          {result.thumbnail ? (
            <img src={result.thumbnail} alt="" referrerPolicy="no-referrer" />
          ) : (
            <ListVideo size={32} aria-hidden />
          )}
        </div>
        <div className="probe-meta">
          <h2 title={result.title}>{result.title}</h2>
          <p className="muted">{[result.uploader, result.extractor].filter(Boolean).join(" · ")}</p>
          <div className="chips">
            <span className="chip">
              <ListVideo size={12} aria-hidden /> Playlist · {count}
            </span>
          </div>
        </div>
      </div>

      <div className="field">
        <span className="label" aria-hidden>Quality</span>
        <Segmented
          label="Quality"
          value={quality}
          onChange={setQuality}
          options={PRESETS.map((p) => ({
            value: p.value,
            label: (
              <>
                {p.value === "audio" ? <Music size={13} aria-hidden /> : null}
                {p.label}
              </>
            ),
          }))}
        />
        <p className="muted small">Each video gets the closest quality it has.</p>
      </div>

      <div className="field playlist-field">
        <div className="playlist-tools">
          <label className="switch">
            <input ref={allRef} type="checkbox" checked={all} onChange={() => setChosen(all ? new Set() : new Set(entries.map((e) => e.url)))} />
            Choose all
          </label>
          <span className="muted small" aria-live="polite">
            {chosen.size} of {entries.length} chosen{chosenTime ? ` · ${duration(chosenTime)}` : ""}
          </span>
        </div>
        <ul className="playlist" aria-label="Videos in the playlist">
          {entries.map((e, i) => (
            <li key={e.url}>
              <label>
                <input type="checkbox" checked={chosen.has(e.url)} onChange={() => toggle(e.url)} />
                <span className="pl-index muted">{i + 1}</span>
                <span className="pl-title" title={e.title}>{e.title}</span>
                <span className="pl-time muted">{e.duration ? duration(e.duration) : ""}</span>
              </label>
            </li>
          ))}
        </ul>
        <label className="switch">
          <input type="checkbox" checked={useFolder} onChange={(e) => setUseFolder(e.target.checked)} />
          Save them in a folder named “{result.title}”
        </label>
      </div>

      <div className="actions">
        <span className="muted small">Saves to {settings?.downloadDir || "your Downloads folder"}</span>
        <button className="primary" onClick={download} disabled={busy || none}>
          <Download size={16} aria-hidden /> Download {chosen.size} video{chosen.size === 1 ? "" : "s"}
        </button>
      </div>
    </div>
  );
}
