import { useEffect, useState } from "react";
import { CircleCheck, CircleX, Film, FolderOpen, ListVideo, LoaderCircle, Play, Radio, RotateCw, Square, Trash2, X } from "lucide-react";
import { api, errorText, type JobInfo } from "../lib/api";
import { bytes, duration, speed } from "../lib/format";
import { useApp, withJob } from "../store";
import { Thumb } from "../components/Thumb";
import { locale, t } from "../i18n";
import { tr } from "../i18n/backend";

const ACTIVE = new Set(["queued", "downloading", "processing"]);

/** The current time, updated every `every` ms (never when 0). */
function useNow(every: number): number {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!every) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), every);
    return () => window.clearInterval(timer);
  }, [every]);
  return now;
}

/** "in 15 min", "in 2 h 5 min", "in 3 days". */
function untilText(ms: number): string {
  const min = Math.max(1, Math.round(ms / 60_000));
  if (min < 60) return t("in {n} min", { n: min });
  const h = Math.floor(min / 60);
  if (h < 48) return min % 60 ? t("in {h} h {m} min", { h, m: min % 60 }) : t("in {h} h", { h });
  return t("in {n} days", { n: Math.round(h / 24) });
}

const recording = (j: JobInfo) => (j.live || !!j.player) && j.status === "downloading";

function statusLine(j: JobInfo, now: number): string {
  switch (j.status) {
    case "queued":
      if (j.startAt && j.startAt > now) {
        const at = new Date(j.startAt);
        const sameDay = at.toDateString() === new Date(now).toDateString();
        const time = at.toLocaleString(locale(), sameDay ? { hour: "2-digit", minute: "2-digit" } : { dateStyle: "medium", timeStyle: "short" });
        return t(sameDay ? "Starts at {time} ({until})" : "Starts on {time} ({until})", { time, until: untilText(j.startAt - now) });
      }
      return t("Waiting for a free slot");
    case "downloading": {
      if (j.blob) {
        return [t("From the page"), j.totalBytes ? `${j.progress.toFixed(0)}%` : "", j.totalBytes ? t("{done} of {total}", { done: bytes(j.downloadedBytes), total: bytes(j.totalBytes) }) : bytes(j.downloadedBytes)]
          .filter(Boolean)
          .join(" · ");
      }
      if (j.player) {
        const since = j.recordingSince ? Math.max(0, Math.floor((now - j.recordingSince) / 1000)) : 0;
        return [t("Recording from the player · keep the video playing"), duration(since), j.downloadedBytes ? bytes(j.downloadedBytes) : ""].filter(Boolean).join(" · ");
      }
      if (j.live) {
        const since = j.recordingSince ? Math.max(0, Math.floor((now - j.recordingSince) / 1000)) : 0;
        return [t("Recording live"), duration(since), j.downloadedBytes ? bytes(j.downloadedBytes) : ""].filter(Boolean).join(" · ");
      }
      const parts = [
        `${j.progress.toFixed(1)}%`,
        j.totalBytes ? t("{done} of {total}", { done: bytes(j.downloadedBytes), total: bytes(j.totalBytes) }) : bytes(j.downloadedBytes),
        speed(j.speed),
        j.eta != null ? t("{time} left", { time: duration(j.eta) }) : "",
        j.part > 1 ? t("second stream (audio)") : "",
      ];
      return parts.filter(Boolean).join(" · ");
    }
    case "processing":
      return j.stage ? tr(j.stage) : t("Processing");
    case "done":
      return j.filePath ?? t("Done");
    case "cancelled":
      return t("Cancelled");
    case "error":
      return j.error ? tr(j.error) : t("Failed");
  }
}

export function QueueView() {
  const jobs = useApp((s) => s.jobs);
  const notify = useApp((s) => s.notify);
  const list = Object.values(jobs).sort((a, b) => b.createdAt - a.createdAt);
  const active = list.filter((j) => ACTIVE.has(j.status)).length;
  // Every second while recording (elapsed time); every 30 s while a download
  // waits for its start time, so "in 15 min" counts down.
  const scheduled = list.some((j) => j.status === "queued" && !!j.startAt);
  const now = useNow(list.some(recording) ? 1000 : scheduled ? 30_000 : 0);

  async function act(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  function clearFinished() {
    // The ones finished now are cleared (as Rust does); updates that arrive
    // meanwhile are kept, including a job that finishes during the call.
    const cleared = new Set(list.filter((j) => !ACTIVE.has(j.status)).map((j) => j.id));
    void act(async () => {
      await api.clearFinished();
      useApp.setState((s) => ({ jobs: Object.fromEntries(Object.entries(s.jobs).filter(([id]) => !cleared.has(id))) }));
    });
  }

  return (
    <div className="view">
      <header className="view-head row-between">
        <div>
          <h1>{t("Downloads")}</h1>
          <p className="muted">
            {active ? t("{n} in progress", { n: active }) : t("Nothing in progress")}
            {list.length > active ? t(" · {n} finished", { n: list.length - active }) : ""}
          </p>
        </div>
        {list.length > active && (
          <button onClick={clearFinished}>
            <Trash2 size={16} /> {t("Clear finished")}
          </button>
        )}
      </header>

      {list.length === 0 ? (
        <div className="card empty">
          <ListVideo size={28} />
          <p>{t("No downloads yet.")}</p>
          <p className="muted small">{t("Videos you download show up here with their progress.")}</p>
        </div>
      ) : (
        <ul className="jobs">
          {list.map((j) => (
            <li key={j.id} className={`job ${j.status}`}>
              <div className="job-thumb">
                <Thumb url={j.thumbnail} fallback={<Film size={22} />} />
              </div>
              <div className="job-body">
                <div className="job-title" title={j.title}>{j.title}</div>
                {ACTIVE.has(j.status) && (
                  <div
                    className={`progress ${j.status === "processing" || j.status === "queued" || recording(j) ? "indeterminate" : ""}`}
                    role="progressbar"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={recording(j) ? undefined : Math.round(j.progress)}
                    aria-label={t("Progress for {title}", { title: j.title })}
                  >
                    <span style={{ width: `${j.progress}%` }} />
                  </div>
                )}
                <div className={`job-status small ${j.status === "error" ? "bad wrap" : "muted"}`} title={statusLine(j, now)}>
                  {recording(j) && <Radio size={13} className="live-dot" aria-hidden />}
                  {j.status === "done" && <CircleCheck size={13} className="ok" />}
                  {j.status === "error" && <CircleX size={13} className="flex-none" />}
                  {j.status === "processing" && <LoaderCircle size={13} className="spin" />}
                  {statusLine(j, now)}
                </div>
                {j.status === "error" && j.errorDetail && (
                  <details className="error-detail small">
                    <summary>{t("What yt-dlp said")}</summary>
                    <code>{j.errorDetail}</code>
                  </details>
                )}
              </div>
              <div className="job-actions">
                {recording(j) && (
                  <button className="small-btn" onClick={() => act(() => api.stopRecording(j.id))} title={t("Stop recording and save the file")}>
                    <Square size={13} aria-hidden /> {t("Stop and save")}
                  </button>
                )}
                {ACTIVE.has(j.status) && (
                  <button
                    className="icon"
                    aria-label={recording(j) ? t("Cancel and discard the recording") : t("Cancel")}
                    title={recording(j) ? t("Cancel and discard the recording") : t("Cancel")}
                    onClick={() => act(() => api.cancelDownload(j.id))}
                  >
                    <X size={16} />
                  </button>
                )}
                {j.status === "done" && j.filePath && (
                  <>
                    <button className="icon" aria-label={t("Open")} title={t("Open")} onClick={() => act(() => api.openFile(j.id))}>
                      <Play size={16} />
                    </button>
                    <button className="icon" aria-label={t("Show in folder")} title={t("Show in folder")} onClick={() => act(() => api.revealFile(j.id))}>
                      <FolderOpen size={16} />
                    </button>
                  </>
                )}
                {(j.status === "error" || j.status === "cancelled") && !j.blob && !j.player && (
                  <button
                    className="icon"
                    aria-label={t("Retry")}
                    title={t("Retry")}
                    onClick={() =>
                      act(async () => {
                        const next = await api.retryDownload(j.id);
                        useApp.setState((s) => {
                          // The new job may already be there from its event: keep the newer one.
                          const jobs = { ...withJob(s.jobs, next) };
                          delete jobs[j.id];
                          return { jobs };
                        });
                      })
                    }
                  >
                    <RotateCw size={16} />
                  </button>
                )}
                {!ACTIVE.has(j.status) && (
                  <button
                    className="icon"
                    aria-label={t("Remove from list")}
                    title={t("Remove from list (the file stays)")}
                    onClick={() =>
                      act(async () => {
                        await api.removeJob(j.id);
                        useApp.setState((s) => {
                          const jobs = { ...s.jobs };
                          delete jobs[j.id];
                          return { jobs };
                        });
                      })
                    }
                  >
                    <Trash2 size={16} />
                  </button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
