import { useState } from "react";
import { Download, Wrench } from "lucide-react";
import type { ToolName } from "../lib/api";
import { useApp } from "../store";
import { ToolProgressBar } from "./ToolProgressBar";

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
          <h2 id="setup-title">One more step: get the download tools</h2>
          <p className="muted small">
            The Downloader uses {missing.map((t) => t.name).join(" and ")} to fetch and join videos, and{" "}
            {missing.length === 1 ? "it isn't" : "they aren't"} on this computer yet. The app can download the official
            builds for you and check each one against its published checksum. About 100–200 MB, depending on your system.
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
                  {tools.find((t) => t.name === name)?.path ? "Installed" : "Waiting"}
                </span>
              )}
            </li>
          ))}
        </ul>
      ) : manageable.length < missing.length ? (
        <p className="bad small">
          There is no ready-made download for this system. Install {missing.map((t) => t.name).join(" and ")}{" "}
          yourself, then check again in <button className="link" onClick={() => setView("settings")}>Settings</button>.
        </p>
      ) : (
        <div className="row-between">
          <label className="switch small">
            <input type="checkbox" checked={withDeno} onChange={(e) => setWithDeno(e.target.checked)} disabled={!deno || !!deno.path} />
            Also get Deno (needed for YouTube)
          </label>
          <button className="primary" onClick={install} disabled={wanted.length === 0}>
            <Download size={16} /> Download tools
          </button>
        </div>
      )}
    </section>
  );
}
