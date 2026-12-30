import { useState, type ReactNode } from "react";
import { ExternalLink, LoaderCircle, RefreshCw } from "lucide-react";
import { api, errorText, type Settings } from "../lib/api";
import { timeAgo } from "../lib/format";
import { useApp } from "../store";
import { t } from "../i18n";
import { tr } from "../i18n/backend";

interface Props {
  draft: Settings;
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void;
}

/** The app's version, and new versions published on GitHub (a notice only, ADR-0018). */
export function AppUpdateSettings({ draft, set }: Props) {
  const status = useApp((s) => s.appUpdate);
  const setAppUpdate = useApp((s) => s.setAppUpdate);
  const notify = useApp((s) => s.notify);
  const [checking, setChecking] = useState(false);

  async function checkNow() {
    setChecking(true);
    try {
      setAppUpdate(await api.checkAppUpdate(), true);
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setChecking(false);
    }
  }

  function openRelease() {
    api.openAppUpdate().catch((e) => notify({ kind: "error", text: errorText(e) }));
  }

  const latest = status?.latest ?? null;
  let line: ReactNode;
  if (checking) line = t("Checking…");
  else if (latest) line = <span className="warn-text">{t("Version {version} is available.", { version: latest.version })}</span>;
  else if (status?.error) line = <span className="bad">{tr(status.error)}</span>;
  else if (status?.checkedAt) line = t("You have the latest version.");
  else line = t("Not checked yet.");

  return (
    <section className="card settings">
      <h2>{t("App version")}</h2>
      <div className="setting">
        <span className="label-like">{t("Version")}</span>
        <div>
          <p>{status?.current ?? "…"}</p>
          <p className="small" role="status">
            {line}
          </p>
          {status?.checkedAt && !checking ? <p className="muted small">{t("Last checked {when}", { when: timeAgo(status.checkedAt) })}</p> : null}
          <div className="row">
            {latest && (
              <button className="primary" onClick={openRelease}>
                <ExternalLink size={16} aria-hidden /> {t("Open the release page")}
              </button>
            )}
            <button className={latest ? "ghost" : ""} onClick={checkNow} disabled={checking}>
              {checking ? <LoaderCircle size={16} className="spin" aria-hidden /> : <RefreshCw size={16} aria-hidden />} {t("Check now")}
            </button>
          </div>
        </div>
      </div>
      <div className="setting">
        <label htmlFor="cu">{t("New versions")}</label>
        <div>
          <label className="switch">
            <input id="cu" type="checkbox" checked={draft.checkAppUpdates} onChange={(e) => set("checkAppUpdates", e.target.checked)} />
            {t("Tell me when a new version of The Downloader is out")}
          </label>
          <p className="muted small">
            {t("Checks GitHub once a day. The app only shows a link to the release page: it never downloads or installs an update by itself.")}
          </p>
        </div>
      </div>
    </section>
  );
}
