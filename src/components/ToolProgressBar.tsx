import type { ToolProgress } from "../lib/api";
import { bytes } from "../lib/format";

const STAGE: Record<ToolProgress["stage"], string> = {
  downloading: "Downloading",
  verifying: "Checking the download",
  extracting: "Unpacking",
  done: "Installed",
  error: "Failed",
};

/** One line of install progress for a tool. */
export function ToolProgressBar({ p }: { p: ToolProgress }) {
  const pct = p.stage === "downloading" && p.total ? (p.downloaded / p.total) * 100 : null;
  const part = p.parts > 1 ? ` (${p.part} of ${p.parts})` : "";
  return (
    <div className="tool-progress">
      <div
        className={`progress ${pct == null && p.stage !== "done" ? "indeterminate" : ""}`}
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct == null ? undefined : Math.round(pct)}
        aria-label={`Installing ${p.tool}`}
      >
        <span style={{ width: `${pct ?? 100}%` }} />
      </div>
      <span className="muted small">
        {STAGE[p.stage]}
        {part}
        {p.stage === "downloading" && p.downloaded
          ? ` · ${bytes(p.downloaded)}${p.total ? ` of ${bytes(p.total)}` : ""}`
          : ""}
      </span>
    </div>
  );
}
