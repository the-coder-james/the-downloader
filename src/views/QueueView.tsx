import { CircleCheck, CircleX, Film, FolderOpen, ListVideo, LoaderCircle, Play, RotateCw, Trash2, X } from "lucide-react";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errorText, type JobInfo, type Quality } from "../lib/api";
import { bytes, duration, speed } from "../lib/format";
import { useApp } from "../store";

const ACTIVE = new Set(["queued", "downloading", "processing"]);

function statusLine(j: JobInfo): string {
  switch (j.status) {
    case "queued":
      return "Waiting for a free slot";
    case "downloading": {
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
          <p className="muted">{active ? `${active} in progress` : "Nothing in progress"}</p>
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
                    className={`progress ${j.status === "processing" || j.status === "queued" ? "indeterminate" : ""}`}
                    role="progressbar"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(j.progress)}
                    aria-label={`Progress for ${j.title}`}
                  >
                    <span style={{ width: `${j.progress}%` }} />
                  </div>
                )}
                <div className={`job-status small ${j.status === "error" ? "bad" : "muted"}`} title={statusLine(j)}>
                  {j.status === "done" && <CircleCheck size={13} className="ok" />}
                  {j.status === "error" && <CircleX size={13} />}
                  {j.status === "processing" && <LoaderCircle size={13} className="spin" />}
                  {statusLine(j)}
                </div>
              </div>
              <div className="job-actions">
                {ACTIVE.has(j.status) && (
                  <button className="icon" aria-label="Cancel" title="Cancel" onClick={() => act(() => api.cancelDownload(j.id))}>
                    <X size={16} />
                  </button>
                )}
                {j.status === "done" && j.filePath && (
                  <>
                    <button className="icon" aria-label="Play" title="Open" onClick={() => act(() => openPath(j.filePath!))}>
                      <Play size={16} />
                    </button>
                    <button className="icon" aria-label="Show in folder" title="Show in folder" onClick={() => act(() => revealItemInDir(j.filePath!))}>
                      <FolderOpen size={16} />
                    </button>
                  </>
                )}
                {(j.status === "error" || j.status === "cancelled") && (
                  <button
                    className="icon"
                    aria-label="Retry"
                    title="Retry"
                    onClick={() =>
                      act(() =>
                        api.startDownload({ url: j.url, title: j.title, thumbnail: j.thumbnail, quality: j.quality as Quality }),
                      )
                    }
                  >
                    <RotateCw size={16} />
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
