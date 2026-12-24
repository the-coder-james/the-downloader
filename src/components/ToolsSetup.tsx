import { useState } from "react";
import { Download, Wrench } from "lucide-react";
import type { ToolName } from "../lib/api";
import { useApp } from "../store";
import { ToolProgressBar } from "./ToolProgressBar";
import { list, t } from "../i18n";
import { tx } from "../i18n/react";

/**
 * First-run card: shown while yt-dlp or ffmpeg is missing. Offers to download
 * the official builds (verified against their published checksums).
 */
export function ToolsSetup() {
  const tools = useApp((s) => s.tools);
  const progress = useApp((s) => s.toolProgress);
  const installTools = useApp((s) => s.installTools);
  const setView = useApp((s) => s.setView);
  const [withDeno, setWithDeno] = useState(true);
  const [busy, setBusy] = useState(false);
  const [queue, setQueue] = useState<ToolName[]>([]);

  if (tools.length === 0) return null;
  const missing = tools.filter((t) => t.required && !t.path);
  if (missing.length === 0 && !busy) return null;

  const deno = tools.find((t) => t.name === "deno");
  const manageable = missing.filter((t) => t.canManage);
  const wanted: ToolName[] = [
    ...manageable.map((t) => t.name),
    ...(withDeno && deno && !deno.path && deno.canManage ? (["deno"] as ToolName[]) : []),
  ];

  async function install() {
    setQueue(wanted);
    setBusy(true);
    await installTools(wanted);
    setBusy(false);
  }

  return (
    <section className="card setup" aria-labelledby="setup-title">
      <div className="setup-head">
        <Wrench size={22} aria-hidden />
        <div>
          <h2 id="setup-title">{t("One more step: get the download tools")}</h2>
          <p className="muted small">
            {t(
              missing.length === 1
                ? "The Downloader uses {tools} to fetch and join videos, and it isn't on this computer yet. The app can download the official builds for you and check each one against its published checksum. About 100–200 MB, depending on your system."
                : "The Downloader uses {tools} to fetch and join videos, and they aren't on this computer yet. The app can download the official builds for you and check each one against its published checksum. About 100–200 MB, depending on your system.",
              { tools: list(missing.map((x) => x.name)) },
            )}
          </p>
        </div>
      </div>

      {busy ? (
        <ul className="setup-list">
          {queue.map((name) => (
            <li key={name}>
              <strong>{name}</strong>
              {progress[name] ? (
                <ToolProgressBar p={progress[name]!} />
              ) : (
                <span className="muted small">
                  {tools.find((x) => x.name === name)?.path ? t("Installed") : t("Waiting")}
                </span>
              )}
            </li>
          ))}
        </ul>
      ) : manageable.length < missing.length ? (
        <p className="bad small">
          {tx(
            "There is no ready-made download for this system. Install {tools} yourself, then check again in {settings}.",
            { settings: <button className="link" onClick={() => setView("settings")}>{t("Settings")}</button> },
            { tools: list(missing.map((x) => x.name)) },
          )}
        </p>
      ) : (
        <div className="row-between">
          <label className="switch small">
            <input type="checkbox" checked={withDeno} onChange={(e) => setWithDeno(e.target.checked)} disabled={!deno || !!deno.path} />
            {t("Also get Deno (needed for YouTube)")}
          </label>
          <button className="primary" onClick={install} disabled={wanted.length === 0}>
            <Download size={16} /> {t("Download tools")}
          </button>
        </div>
      )}
    </section>
  );
}
