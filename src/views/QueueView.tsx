import { useEffect, useState } from "react";
import { CircleCheck, CircleX, Film, FolderOpen, ListVideo, LoaderCircle, Play, Radio, RotateCw, Square, Trash2, X } from "lucide-react";
import { api, errorText, type JobInfo } from "../lib/api";
import { bytes, duration, speed } from "../lib/format";
import { useApp } from "../store";

const ACTIVE = new Set(["queued", "downloading", "processing"]);

/** The current time, updated every second while `on`. */
function useNow(on: boolean): number {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!on) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [on]);
  return now;
}

/** "in 15 min", "in 2 h 5 min", "in 3 days". */
function untilText(ms: number): string {
  const min = Math.max(1, Math.round(ms / 60_000));
  if (min < 60) return `in ${min} min`;
  const h = Math.floor(min / 60);
  if (h < 48) return `in ${h} h${min % 60 ? ` ${min % 60} min` : ""}`;
  return `in ${Math.round(h / 24)} days`;
}

const recording = (j: JobInfo) => (j.live || !!j.player) && j.status === "downloading";

function statusLine(j: JobInfo, now: number): string {
  switch (j.status) {
    case "queued":
      if (j.startAt && j.startAt > now) {
        const at = new Date(j.startAt);
        const sameDay = at.toDateString() === new Date(now).toDateString();
        return `Starts ${sameDay ? "at" : "on"} ${at.toLocaleString(undefined, sameDay ? { hour: "2-digit", minute: "2-digit" } : { dateStyle: "medium", timeStyle: "short" })} (${untilText(j.startAt - now)})`;
      }
      return "Waiting for a free slot";
    case "downloading": {
      if (j.blob) {
        return ["From the page", j.totalBytes ? `${j.progress.toFixed(0)}%` : "", j.totalBytes ? `${bytes(j.downloadedBytes)} of ${bytes(j.totalBytes)}` : bytes(j.downloadedBytes)]
          .filter(Boolean)
          .join(" · ");
      }
      if (j.player) {
        const since = j.recordingSince ? Math.max(0, Math.floor((now - j.recordingSince) / 1000)) : 0;
        return ["Recording from the player · keep the video playing", duration(since), j.downloadedBytes ? bytes(j.downloadedBytes) : ""].filter(Boolean).join(" · ");
      }
      if (j.live) {
        const since = j.recordingSince ? Math.max(0, Math.floor((now - j.recordingSince) / 1000)) : 0;
        return ["Recording live", duration(since), j.downloadedBytes ? bytes(j.downloadedBytes) : ""].filter(Boolean).join(" · ");
      }
      const parts = [
        `${j.progress.toFixed(1)}%`,
        j.totalBytes ? `${bytes(j.downloadedBytes)} of ${bytes(j.totalBytes)}` : bytes(j.downloadedBytes),
        speed(j.speed),
        j.eta != null ? `${duration(j.eta)} left` : "",
        j.part > 1 ? "second stream (audio)" : "",
      ];
      return parts.filter(Boolean).join(" · ");
    }
    case "processing":
      return j.stage ?? "Processing";
    case "done":
      return j.filePath ?? "Done";
    case "cancelled":
      return "Cancelled";
    case "error":
      return j.error ?? "Failed";
  }
}

export function QueueView() {
  const jobs = useApp((s) => s.jobs);
  const notify = useApp((s) => s.notify);
  const list = Object.values(jobs).sort((a, b) => b.createdAt - a.createdAt);
  const active = list.filter((j) => ACTIVE.has(j.status)).length;
  const now = useNow(list.some(recording));

  async function act(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  function clearFinished() {
    void act(async () => {
      await api.clearFinished();
      useApp.setState({
        jobs: Object.fromEntries(list.filter((j) => ACTIVE.has(j.status)).map((j) => [j.id, j])),
      });
    });
  }

  return (
    <div className="view">
      <header className="view-head row-between">
        <div>
          <h1>Downloads</h1>
          <p className="muted">
            {active ? `${active} in progress` : "Nothing in progress"}
            {list.length > active ? ` · ${list.length - active} finished` : ""}
          </p>
        </div>
        {list.length > active && (
          <button onClick={clearFinished}>
            <Trash2 size={16} /> Clear finished
          </button>
        )}
      </header>

      {list.length === 0 ? (
        <div className="card empty">
          <ListVideo size={28} />
          <p>No downloads yet.</p>
          <p className="muted small">Videos you download show up here with their progress.</p>
        </div>
      ) : (
        <ul className="jobs">
          {list.map((j) => (
            <li key={j.id} className={`job ${j.status}`}>
              <div className="job-thumb">
                {j.thumbnail ? <img src={j.thumbnail} alt="" referrerPolicy="no-referrer" /> : <Film size={22} />}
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
                    aria-label={`Progress for ${j.title}`}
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
                    <summary>What yt-dlp said</summary>
                    <code>{j.errorDetail}</code>
                  </details>
                )}
              </div>
              <div className="job-actions">
                {recording(j) && (
                  <button className="small-btn" onClick={() => act(() => api.stopRecording(j.id))} title="Stop recording and save the file">
                    <Square size={13} aria-hidden /> Stop and save
                  </button>
                )}
                {ACTIVE.has(j.status) && (
                  <button
                    className="icon"
                    aria-label={recording(j) ? "Cancel and discard the recording" : "Cancel"}
                    title={recording(j) ? "Cancel and discard the recording" : "Cancel"}
                    onClick={() => act(() => api.cancelDownload(j.id))}
                  >
                    <X size={16} />
                  </button>
                )}
                {j.status === "done" && j.filePath && (
                  <>
                    <button className="icon" aria-label="Open" title="Open" onClick={() => act(() => api.openFile(j.id))}>
                      <Play size={16} />
                    </button>
                    <button className="icon" aria-label="Show in folder" title="Show in folder" onClick={() => act(() => api.revealFile(j.id))}>
                      <FolderOpen size={16} />
                    </button>
                  </>
                )}
                {(j.status === "error" || j.status === "cancelled") && !j.blob && !j.player && (
                  <button
                    className="icon"
                    aria-label="Retry"
                    title="Retry"
                    onClick={() =>
                      act(async () => {
                        const next = await api.retryDownload(j.id);
                        useApp.setState((s) => {
                          const jobs = { ...s.jobs, [next.id]: next };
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
                    aria-label="Remove from list"
                    title="Remove from list (the file stays)"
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
