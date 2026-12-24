import { useState } from "react";
import { Download, LoaderCircle, Wrench } from "lucide-react";
import { api, errorText } from "../lib/api";
import { useApp } from "../store";
import { ToolProgressBar } from "./ToolProgressBar";
import { t } from "../i18n";
import { tx } from "../i18n/react";

/** True for an HLS, DASH or Smooth Streaming address. */
export function isStreamUrl(url: string): boolean {
  return /\.(m3u8|mpd)(?:[?#]|$)/i.test(url) || /\.isml?\/manifest/i.test(url);
}

interface Props {
  url: string;
  referer: string | null;
  title: string;
  onQueued?: () => void;
}

/**
 * Offers N_m3u8DL-RE (ADR-0011) for a stream address yt-dlp couldn't read:
 * installs it on request, then downloads with it.
 */
export function OtherEngine({ url, referer, title, onQueued }: Props) {
  const tool = useApp((s) => s.tools.find((t) => t.name === "N_m3u8DL-RE"));
  const progress = useApp((s) => s.toolProgress["N_m3u8DL-RE"]);
  const installTools = useApp((s) => s.installTools);
  const notify = useApp((s) => s.notify);
  const setView = useApp((s) => s.setView);
  const [busy, setBusy] = useState(false);

  if (!tool || (!tool.path && !tool.canManage)) return null;

  async function download() {
    setBusy(true);
    try {
      const job = await api.startDownload({ url, referer, title, quality: "best", engine: "nre" });
      useApp.setState((s) => ({ jobs: { ...s.jobs, [job.id]: job } }));
      notify({ kind: "info", text: t("Added to downloads: {title}", { title: job.title }), action: { label: t("View"), run: () => setView("queue") } });
      onQueued?.();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="other-engine">
      <Wrench size={18} aria-hidden />
      <div>
        <p>{tx("{b} N_m3u8DL-RE reads some HLS and DASH streams yt-dlp can't.", { b: <b>{t("Try the other engine.")}</b> })}</p>
        <p className="muted small">
          {t("It always takes the best quality. DRM-protected streams are refused.")}
          {!tool.path && t(" It is downloaded from its official releases and checked against its published checksum first.")}
        </p>
        {progress && <ToolProgressBar p={progress} />}
      </div>
      {tool.path ? (
        <button onClick={download} disabled={busy}>
          {busy ? <LoaderCircle size={16} className="spin" aria-hidden /> : <Download size={16} aria-hidden />} {t("Download with N_m3u8DL-RE")}
        </button>
      ) : (
        <button onClick={() => void installTools(["N_m3u8DL-RE"])} disabled={!!progress || tool.installing}>
          {progress || tool.installing ? <LoaderCircle size={16} className="spin" aria-hidden /> : <Download size={16} aria-hidden />} {t("Install N_m3u8DL-RE")}
        </button>
      )}
    </div>
  );
}
