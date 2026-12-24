import type { ToolProgress } from "../lib/api";
import { bytes } from "../lib/format";
import { t, type Key } from "../i18n";

const STAGE: Record<ToolProgress["stage"], Key> = {
  downloading: "Downloading",
  verifying: "Checking the download",
  extracting: "Unpacking",
  done: "Installed",
  error: "Failed",
};

/** One line of install progress for a tool. */
export function ToolProgressBar({ p }: { p: ToolProgress }) {
  const pct = p.stage === "downloading" && p.total ? (p.downloaded / p.total) * 100 : null;
  const part = p.parts > 1 ? t(" ({part} of {parts})", { part: p.part, parts: p.parts }) : "";
  return (
    <div className="tool-progress">
      <div
        className={`progress ${pct == null && p.stage !== "done" ? "indeterminate" : ""}`}
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct == null ? undefined : Math.round(pct)}
        aria-label={t("Installing {tool}", { tool: p.tool })}
      >
        <span style={{ width: `${pct ?? 100}%` }} />
      </div>
      <span className="muted small">
        {t(STAGE[p.stage])}
        {part}
        {p.stage === "downloading" && p.downloaded
          ? p.total
            ? t(" · {done} of {total}", { done: bytes(p.downloaded), total: bytes(p.total) })
            : ` · ${bytes(p.downloaded)}`
          : ""}
      </span>
    </div>
  );
}
