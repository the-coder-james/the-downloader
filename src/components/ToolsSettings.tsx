import { useState } from "react";
import { CircleCheck, CircleX, ClipboardCopy, Download, FolderOpen, LoaderCircle, RefreshCw, Trash2 } from "lucide-react";
import { api, errorText, type Settings, type ToolInfo } from "../lib/api";
import { timeAgo } from "../lib/format";
import { useApp } from "../store";
import { ToolProgressBar } from "./ToolProgressBar";

const INSTALL_HINT: Record<string, string> = {
  "yt-dlp": "macOS: brew install yt-dlp · Windows: winget install yt-dlp.yt-dlp · Linux: pipx install yt-dlp",
  ffmpeg: "macOS: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: your package manager",
  deno: "macOS: brew install deno · Windows: winget install DenoLand.Deno · Linux: curl -fsSL https://deno.land/install.sh | sh",
  "N_m3u8DL-RE": "Download it from github.com/nilaoda/N_m3u8DL-RE/releases and put it on your PATH",
};

const SOURCE_LABEL = { managed: "Installed by the app", system: "Found on this computer", custom: "Your custom path" };

/** yt-dlp versions are dates (2026.03.17). Sites change often, so old ones break. */
function ytdlpAgeDays(version: string | null): number | null {
  const m = version?.match(/^(\d{4})\.(\d{2})\.(\d{2})/);
  if (!m) return null;
  const built = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime();
  return Math.floor((Date.now() - built) / 86_400_000);
}

interface Props {
  draft: Settings;
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void;
}

export function ToolsSettings({ draft, set }: Props) {
  const tools = useApp((s) => s.tools);
  const progress = useApp((s) => s.toolProgress);
  const refreshTools = useApp((s) => s.refreshTools);
  const installTools = useApp((s) => s.installTools);
  const notify = useApp((s) => s.notify);
  const [checking, setChecking] = useState(false);

  async function checkUpdates() {
    setChecking(true);
    try {
      const found = await api.checkToolUpdates();
      notify(
        found.length
          ? { kind: "info", text: `Updates available: ${found.join(", ")}` }
          : { kind: "success", text: "The app's tools are up to date" },
      );
      await refreshTools();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setChecking(false);
    }
  }

  async function remove(t: ToolInfo) {
    try {
      await api.removeTool(t.name);
      notify({ kind: "info", text: `Removed the app's copy of ${t.name}` });
      await refreshTools();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  const anyManaged = tools.some((t) => t.managed);

  return (
    <section className="card settings">
      <div className="card-head">
        <h2>Tools</h2>
        <div className="row">
          {anyManaged && (
            <button onClick={checkUpdates} disabled={checking}>
              {checking ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />} Check for updates
            </button>
          )}
          <button className="icon" aria-label="Look for the tools again" title="Look again" onClick={() => refreshTools()}>
            <RefreshCw size={16} />
          </button>
        </div>
      </div>

      {tools.map((t) => {
        const p = progress[t.name];
        const busy = t.installing || (!!p && p.stage !== "done" && p.stage !== "error");
        const age = t.name === "yt-dlp" ? ytdlpAgeDays(t.version) : null;
        return (
          <div className="setting" key={t.name}>
            <span className="label-like">
              {t.name}
              {!t.required && <span className="muted small"> (optional)</span>}
            </span>
            <div>
              <p className={t.path ? "" : t.required ? "bad" : "muted"}>
                {t.path ? <CircleCheck size={14} className="ok" /> : <CircleX size={14} />}{" "}
                {t.path ? `${t.version ?? "found"} · ${SOURCE_LABEL[t.source ?? "system"]}` : "Not found"}
              </p>
              <p className="muted small">{t.purpose}</p>
              {t.path && <p className="muted small code" title={t.path}>{t.path}</p>}
              {t.updateAvailable && <p className="warn-text small">A newer version is available.</p>}
              {t.source !== "managed" && age != null && age > 60 && (
                <p className="warn-text small">
                  This yt-dlp is {age} days old. Sites change often, so old versions stop working. Install the app's own
                  copy, which updates itself.
                </p>
              )}
              {t.managed && t.checkedAt ? (
                <p className="muted small">Last checked for updates {timeAgo(t.checkedAt)}</p>
              ) : null}

              {busy && p ? <ToolProgressBar p={p} /> : null}

              <div className="row">
                {t.canManage && (
                  <button
                    onClick={() => void installTools([t.name])}
                    disabled={busy}
                    className={t.updateAvailable || !t.path ? "primary" : ""}
                  >
                    {busy ? <LoaderCircle size={16} className="spin" /> : <Download size={16} />}
                    {t.updateAvailable ? "Update" : t.managed ? "Reinstall" : t.path ? "Install the app's own copy" : "Install"}
                  </button>
                )}
                {t.managed && !busy && (
                  <button className="ghost" onClick={() => remove(t)}>
                    <Trash2 size={16} /> Remove app copy
                  </button>
                )}
              </div>
              {!t.path && !t.canManage && <p className="muted small code">{INSTALL_HINT[t.name]}</p>}
              {(t.name === "yt-dlp" || t.name === "ffmpeg") && (
                <input
                  type="text"
                  aria-label={`Custom path to ${t.name}`}
                  placeholder="Custom path (leave empty to find it automatically)"
                  value={t.name === "yt-dlp" ? draft.ytdlpPath : draft.ffmpegPath}
                  onChange={(e) => set(t.name === "yt-dlp" ? "ytdlpPath" : "ffmpegPath", e.target.value)}
                />
              )}
            </div>
          </div>
        );
      })}

      <div className="setting">
        <label htmlFor="au">Updates</label>
        <label className="switch">
          <input id="au" type="checkbox" checked={draft.autoUpdateTools} onChange={(e) => set("autoUpdateTools", e.target.checked)} />
          Keep the app's own yt-dlp up to date (checked weekly)
        </label>
      </div>
    </section>
  );
}

export function DiagnosticsSettings() {
  const notify = useApp((s) => s.notify);

  async function copy() {
    try {
      const { text } = await api.diagnostics();
      await navigator.clipboard.writeText(text);
      notify({ kind: "success", text: "Diagnostics copied. They contain no web addresses or file names." });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  return (
    <section className="card settings">
      <h2>Help</h2>
      <div className="setting">
        <span className="label-like">Reporting a problem</span>
        <div>
          <div className="row">
            <button onClick={copy}>
              <ClipboardCopy size={16} /> Copy diagnostics
            </button>
            <button className="ghost" onClick={() => api.openLogs().catch((e) => notify({ kind: "error", text: errorText(e) }))}>
              <FolderOpen size={16} /> Open log folder
            </button>
          </div>
          <p className="muted small">
            Diagnostics list the app and tool versions, your settings and recent errors, with web addresses and file
            paths removed.
          </p>
        </div>
      </div>
    </section>
  );
}
