import { useEffect, useMemo, useRef, useState } from "react";
import { Download, ListVideo, Music } from "lucide-react";
import { api, errorText, type Playlist, type ProbeResult, type Quality } from "../lib/api";
import { PRESETS, duration, presetLabel } from "../lib/format";
import { plural, t } from "../i18n";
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
            ? plural(n, "Added {n} video to downloads", "Added {n} videos to downloads")
            : t("Added {n} of {total} videos; the others have addresses that can't be downloaded", { n, total: picked.length }),
        action: { label: t("View"), run: () => setView("queue") },
      });
      onQueued?.();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  const count = playlist.truncated
    ? playlist.total
      ? t("First {n} of {total} videos", { n: entries.length, total: playlist.total })
      : t("First {n} videos", { n: entries.length })
    : plural(entries.length, "{n} video", "{n} videos");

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
              <ListVideo size={12} aria-hidden /> {t("Playlist · {count}", { count })}
            </span>
          </div>
        </div>
      </div>

      <div className="field">
        <span className="label" aria-hidden>{t("Quality")}</span>
        <Segmented
          label={t("Quality")}
          value={quality}
          onChange={setQuality}
          options={PRESETS.map((p) => ({
            value: p.value,
            label: (
              <>
                {p.value === "audio" ? <Music size={13} aria-hidden /> : null}
                {presetLabel(p.value)}
              </>
            ),
          }))}
        />
        <p className="muted small">{t("Each video gets the closest quality it has.")}</p>
      </div>

      <div className="field playlist-field">
        <div className="playlist-tools">
          <label className="switch">
            <input ref={allRef} type="checkbox" checked={all} onChange={() => setChosen(all ? new Set() : new Set(entries.map((e) => e.url)))} />
            {t("Choose all")}
          </label>
          <span className="muted small" aria-live="polite">
            {t("{n} of {total} chosen", { n: chosen.size, total: entries.length })}
            {chosenTime ? ` · ${duration(chosenTime)}` : ""}
          </span>
        </div>
        <ul className="playlist" aria-label={t("Videos in the playlist")}>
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
          {t("Save them in a folder named “{name}”", { name: result.title })}
        </label>
      </div>

      <div className="actions">
        <span className="muted small">{t("Saves to {dir}", { dir: settings?.downloadDir || t("your Downloads folder") })}</span>
        <button className="primary" onClick={download} disabled={busy || none}>
          <Download size={16} aria-hidden /> {plural(chosen.size, "Download {n} video", "Download {n} videos")}
        </button>
      </div>
    </div>
  );
}
