import { useEffect, useState } from "react";
import { CircleCheck, CircleX, ClipboardCopy, Download, FolderOpen, LoaderCircle, RefreshCw, Trash2 } from "lucide-react";
import { api, errorText, type Settings, type ToolInfo } from "../lib/api";
import { timeAgo } from "../lib/format";
import { useApp } from "../store";
import { ToolProgressBar } from "./ToolProgressBar";
import { list, t, type Key } from "../i18n";
import { tr } from "../i18n/backend";

const INSTALL_HINT: Record<string, Key> = {
  "yt-dlp": "macOS: brew install yt-dlp · Windows: winget install yt-dlp.yt-dlp · Linux: pipx install yt-dlp",
  ffmpeg: "macOS: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: your package manager",
  deno: "macOS: brew install deno · Windows: winget install DenoLand.Deno · Linux: curl -fsSL https://deno.land/install.sh | sh",
  "N_m3u8DL-RE": "Download it from github.com/nilaoda/N_m3u8DL-RE/releases and put it on your PATH",
};

const SOURCE_LABEL: Record<"managed" | "system" | "custom", Key> = {
  managed: "Installed by the app",
  system: "Found on this computer",
  custom: "Your custom path",
};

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
          ? { kind: "info", text: t("Updates available: {names}", { names: list(found) }) }
          : { kind: "success", text: t("The app's tools are up to date") },
      );
      await refreshTools();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setChecking(false);
    }
  }

  async function remove(tool: ToolInfo) {
    try {
      await api.removeTool(tool.name);
      notify({ kind: "info", text: t("Removed the app's copy of {name}", { name: tool.name }) });
      await refreshTools();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  const anyManaged = tools.some((t) => t.managed);

  return (
    <section className="card settings">
      <div className="card-head">
        <h2>{t("Tools")}</h2>
        <div className="row">
          {anyManaged && (
            <button onClick={checkUpdates} disabled={checking}>
              {checking ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />} {t("Check for updates")}
            </button>
          )}
          <button className="icon" aria-label={t("Look for the tools again")} title={t("Look again")} onClick={() => refreshTools()}>
            <RefreshCw size={16} />
          </button>
        </div>
      </div>

      {tools.map((tool) => {
        const p = progress[tool.name];
        const busy = tool.installing || (!!p && p.stage !== "done" && p.stage !== "error");
        const age = tool.name === "yt-dlp" ? ytdlpAgeDays(tool.version) : null;
        return (
          <div className="setting" key={tool.name}>
            <span className="label-like">
              {tool.name}
              {!tool.required && <span className="muted small">{t(" (optional)")}</span>}
            </span>
            <div>
              <p className={tool.path ? "" : tool.required ? "bad" : "muted"}>
                {tool.path ? <CircleCheck size={14} className="ok" /> : <CircleX size={14} />}{" "}
                {tool.path ? `${tool.version ?? t("found")} · ${t(SOURCE_LABEL[tool.source ?? "system"])}` : t("Not found")}
              </p>
              <p className="muted small">{tr(tool.purpose)}</p>
              {tool.path && <p className="muted small code" title={tool.path}>{tool.path}</p>}
              {tool.updateAvailable && <p className="warn-text small">{t("A newer version is available.")}</p>}
              {tool.tooOld && (
                <p className="bad small">
                  {t(
                    "This version has a known security problem, so the app won't use it. Update it, or install the app's own copy, which keeps itself up to date.",
                  )}
                </p>
              )}
              {tool.source !== "managed" && !tool.tooOld && age != null && age > 60 && (
                <p className="warn-text small">
                  {t(
                    "This yt-dlp is {n} days old. Sites change often, so old versions stop working. Install the app's own copy, which updates itself.",
                    { n: age },
                  )}
                </p>
              )}
              {tool.managed && tool.checkedAt ? (
                <p className="muted small">{t("Last checked for updates {when}", { when: timeAgo(tool.checkedAt) })}</p>
              ) : null}

              {busy && p ? <ToolProgressBar p={p} /> : null}

              <div className="row">
                {tool.canManage && (
                  <button
                    onClick={() => void installTools([tool.name])}
                    disabled={busy}
                    className={tool.updateAvailable || !tool.path ? "primary" : ""}
                  >
                    {busy ? <LoaderCircle size={16} className="spin" /> : <Download size={16} />}
                    {tool.updateAvailable ? t("Update") : tool.managed ? t("Reinstall") : tool.path ? t("Install the app's own copy") : t("Install")}
                  </button>
                )}
                {tool.managed && !busy && (
                  <button className="ghost" onClick={() => remove(tool)}>
                    <Trash2 size={16} /> {t("Remove app copy")}
                  </button>
                )}
              </div>
              {!tool.path && !tool.canManage && <p className="muted small code">{t(INSTALL_HINT[tool.name])}</p>}
              {(tool.name === "yt-dlp" || tool.name === "ffmpeg") && (
                <input
                  type="text"
                  aria-label={t("Custom path to {name}", { name: tool.name })}
                  placeholder={t("Custom path (leave empty to find it automatically)")}
                  value={tool.name === "yt-dlp" ? draft.ytdlpPath : draft.ffmpegPath}
                  onChange={(e) => set(tool.name === "yt-dlp" ? "ytdlpPath" : "ffmpegPath", e.target.value)}
                />
              )}
            </div>
          </div>
        );
      })}

      <div className="setting">
        <label htmlFor="au">{t("Updates")}</label>
        <label className="switch">
          <input id="au" type="checkbox" checked={draft.autoUpdateTools} onChange={(e) => set("autoUpdateTools", e.target.checked)} />
          {t("Keep the app's own yt-dlp up to date (checked weekly)")}
        </label>
      </div>
    </section>
  );
}

export function DiagnosticsSettings() {
  const notify = useApp((s) => s.notify);
  const [crashes, setCrashes] = useState<{ count: number; latest: number | null } | null>(null);

  useEffect(() => {
    api.crashReports().then(setCrashes).catch(() => setCrashes(null));
  }, []);

  async function copy() {
    try {
      const { text } = await api.diagnostics();
      await navigator.clipboard.writeText(text);
      notify({ kind: "success", text: t("Diagnostics copied. They contain no web addresses or file names.") });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  return (
    <section className="card settings">
      <h2>{t("Help")}</h2>
      <div className="setting">
        <span className="label-like">{t("Reporting a problem")}</span>
        <div>
          <div className="row">
            <button onClick={copy}>
              <ClipboardCopy size={16} /> {t("Copy diagnostics")}
            </button>
            <button className="ghost" onClick={() => api.openLogs().catch((e) => notify({ kind: "error", text: errorText(e) }))}>
              <FolderOpen size={16} /> {t("Open log folder")}
            </button>
          </div>
          <p className="muted small">
            {t("Diagnostics list the app and tool versions, your settings and recent errors, with web addresses and file paths removed.")}
          </p>
        </div>
      </div>
      <div className="setting">
        <span className="label-like">{t("Crash reports")}</span>
        <div>
          <p className="small" role="status">
            {crashes === null
              ? t("Checking…")
              : crashes.count === 0
                ? t("None saved. The app hasn't crashed.")
                : crashes.latest
                  ? t("{n} saved on this computer, the latest {when}.", { n: crashes.count, when: timeAgo(crashes.latest) })
                  : t("{n} saved on this computer.", { n: crashes.count })}
          </p>
          <div className="row">
            <button className="ghost" onClick={() => api.openCrashFolder().catch((e) => notify({ kind: "error", text: errorText(e) }))}>
              <FolderOpen size={16} /> {t("Open crash folder")}
            </button>
          </div>
          <p className="muted small">
            {t(
              "If the app crashes it writes a report here, with web addresses and file paths removed. Reports are never sent anywhere. Attach one to a bug report if you like. Only the newest 20 are kept.",
            )}
          </p>
        </div>
      </div>
    </section>
  );
}
